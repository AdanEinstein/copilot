//! App Tauri: gravação, pipeline pós-reunião, notas e chat.
//!
//! Núcleo fino: orquestra as crates `audio`, `stt` e `store` e fala com o sidecar
//! do agente. Toda a lógica de agente e os prompts vivem no sidecar.

mod sidecar;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, anyhow, bail};
use audio::{Bus, Capture, RATE, Track};
use chrono::{DateTime, Datelike, Local};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sidecar::Sidecar;
use store::{Item, Kind, Line, Note, NoteMeta, Store};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, Wry};
use tauri_plugin_opener::OpenerExt;

const WEEKDAYS: [&str; 7] = ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    /// Pasta das notas (dentro do seu vault do Obsidian, se quiser).
    notes_dir: String,
    /// Extração pós-reunião e chat.
    model_quality: String,
    /// Ações ao vivo (Fase 2).
    model_live: String,
    stt_model: String,
    /// Nomes, projetos e siglas que a transcrição costuma errar.
    glossary: Vec<String>,
    audio_retention_days: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            notes_dir: String::new(),
            model_quality: "claude-opus-5-6".into(),
            model_live: "claude-haiku-5-5".into(),
            stt_model: stt::DEFAULT_MODEL.into(),
            glossary: vec![],
            audio_retention_days: 7,
        }
    }
}

/// `state`: idle | recording | paused | transcribing | extracting | error
#[derive(Clone, Default, Serialize)]
struct Status {
    state: &'static str,
    message: Option<String>,
    note: Option<String>,
}

struct Session {
    capture: Capture,
    dir: PathBuf,
    started: DateTime<Local>,
    writer: JoinHandle<Result<()>>,
}

struct State {
    data: PathBuf,
    config_file: PathBuf,
    models: PathBuf,
    cfg: Mutex<Config>,
    store: Mutex<Store>,
    session: Mutex<Option<Session>>,
    status: Mutex<Status>,
    sidecar: Arc<Sidecar>,
    toggle: MenuItem<Wry>,
}

type Cmd<T> = Result<T, String>;
fn text(e: anyhow::Error) -> String {
    format!("{e:#}")
}

fn set_status(app: &AppHandle, state: &'static str, message: Option<String>, note: Option<String>) {
    let st = app.state::<State>();
    let status = Status { state, message, note };
    *st.status.lock().unwrap() = status.clone();
    // Indicador visível enquanto grava: ícone e item da bandeja mudam.
    let recording = matches!(state, "recording" | "paused");
    let _ = st.toggle.set_text(if recording { "Parar e gerar nota" } else { "Gravar" });
    if let Some(tray) = app.tray_by_id("main") {
        let icon = if recording { tauri::image::Image::from_bytes(include_bytes!("../icons/rec.png")).ok() } else { app.default_window_icon().cloned() };
        let _ = tray.set_icon(icon);
        let _ = tray.set_tooltip(Some(if recording { "Copilot — gravando" } else { "Copilot" }));
    }
    let _ = app.emit("status", status);
}

// ---------- gravação ----------

fn start(app: &AppHandle) -> Result<()> {
    let st = app.state::<State>();
    let mut session = st.session.lock().unwrap();
    if session.is_some() {
        bail!("já existe uma gravação em andamento");
    }
    if matches!(st.status.lock().unwrap().state, "transcribing" | "extracting") {
        bail!("aguarde a nota da reunião anterior ficar pronta");
    }
    let started = Local::now();
    let dir = st.data.join("sessions").join(started.format("%Y%m%d-%H%M%S").to_string());
    std::fs::create_dir_all(&dir)?;

    let bus = Arc::new(Bus::default());
    let (wav_rx, level_rx, out) = (bus.subscribe(), bus.subscribe(), dir.clone());
    let writer = std::thread::spawn(move || audio::record_wav(wav_rx, &out));
    let meter = app.clone();
    std::thread::spawn(move || {
        let (mut peak, mut last) = ([0f32; 2], Instant::now());
        for chunk in level_rx {
            let rms = (chunk.samples.iter().map(|s| s * s).sum::<f32>() / chunk.samples.len().max(1) as f32).sqrt();
            peak[chunk.track as usize] = peak[chunk.track as usize].max(rms);
            if last.elapsed() > Duration::from_millis(150) {
                let _ = meter.emit("levels", peak);
                (peak, last) = ([0.0; 2], Instant::now());
            }
        }
    });
    let capture = match Capture::start(bus) {
        Ok(c) => c,
        Err(e) => {
            let _ = writer.join();
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e.context("não consegui abrir microfone e áudio do sistema"));
        }
    };
    *session = Some(Session { capture, dir, started, writer });
    drop(session);
    set_status(app, "recording", None, None);
    Ok(())
}

/// Para a captura e devolve a sessão com os WAV fechados.
fn finish(app: &AppHandle) -> Result<(PathBuf, DateTime<Local>)> {
    let Some(s) = app.state::<State>().session.lock().unwrap().take() else { bail!("nenhuma gravação em andamento") };
    s.capture.stop();
    s.writer.join().map_err(|_| anyhow!("o gravador de áudio falhou"))??;
    Ok((s.dir, s.started))
}

fn stop(app: &AppHandle) -> Result<()> {
    let (dir, started) = finish(app)?;
    let app = app.clone();
    std::thread::spawn(move || match process(&app, &dir, started) {
        Ok((path, warning)) => set_status(&app, "idle", warning, Some(path)),
        Err(e) => set_status(&app, "error", Some(format!("{e:#}. O áudio ficou em {}", dir.display())), None),
    });
    Ok(())
}

#[tauri::command(async)]
fn record_start(app: AppHandle) -> Cmd<()> {
    start(&app).map_err(text)
}

#[tauri::command(async)]
fn record_pause(app: AppHandle, paused: bool) -> Cmd<()> {
    match app.state::<State>().session.lock().unwrap().as_ref() {
        Some(s) => s.capture.set_paused(paused),
        None => return Err("nenhuma gravação em andamento".into()),
    }
    set_status(&app, if paused { "paused" } else { "recording" }, None, None);
    Ok(())
}

#[tauri::command(async)]
fn record_discard(app: AppHandle) -> Cmd<()> {
    let (dir, _) = finish(&app).map_err(text)?;
    std::fs::remove_dir_all(&dir).map_err(|e| format!("apagando {}: {e}", dir.display()))?;
    set_status(&app, "idle", Some("Gravação descartada.".into()), None);
    Ok(())
}

#[tauri::command(async)]
fn record_stop(app: AppHandle) -> Cmd<()> {
    stop(&app).map_err(text)
}

// ---------- pipeline pós-reunião ----------

#[cfg(all(target_os = "linux", target_env = "gnu"))]
unsafe extern "C" {
    fn malloc_trim(pad: usize) -> i32;
}

/// Transcreve, salva a nota só com a transcrição e depois tenta a extração.
/// Devolve o caminho da nota e, se a extração falhou, o aviso.
fn process(app: &AppHandle, dir: &Path, started: DateTime<Local>) -> Result<(String, Option<String>)> {
    let st = app.state::<State>();
    let cfg = st.cfg.lock().unwrap().clone();
    set_status(app, "transcribing", None, None);

    let (mut segments, mut secs) = (Vec::new(), 0f64);
    {
        // O modelo (~1 GB) só fica na memória durante a transcrição.
        let transcriber = stt::Transcriber::new(&st.models, &cfg.stt_model)?;
        for track in Track::ALL {
            let chunks: Vec<_> = audio::read_wav(&dir.join(track.file()), track)?.collect();
            secs = secs.max(chunks.iter().map(|c| c.samples.len()).sum::<usize>() as f64 / RATE as f64);
            transcriber.run(chunks, |s| segments.push(s))?;
        }
    }
    // A glibc segura a memória que o modelo liberou (medido: +180 MB em repouso
    // depois de uma reunião). Devolve ao sistema.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        malloc_trim(0);
    }
    let lines: Vec<Line> = stt::merge(segments)
        .into_iter()
        .enumerate()
        .map(|(i, s)| Line { id: i as u32 + 1, secs: s.start as u64, speaker: if s.track == Track::Mic { "Eu" } else { "Outros" }.into(), text: s.text })
        .collect();
    if lines.is_empty() {
        bail!("nenhuma fala detectada na gravação");
    }
    let mut note = Note {
        title: format!("Reunião de {}", started.format("%d-%m-%Y %Hh%M")),
        date: started.format("%Y-%m-%d").to_string(),
        start: started.format("%H:%M").to_string(),
        duration_min: (secs / 60.0).ceil() as u32,
        lines,
        ..Default::default()
    };
    // Salva antes de chamar o modelo: sem rede, a transcrição já está garantida.
    let raw = st.store.lock().unwrap().save(&note)?;

    set_status(app, "extracting", None, None);
    match extract(app, &cfg, &mut note).and_then(|()| replace(&st, &raw, &note)) {
        Ok(path) => Ok((path, None)),
        Err(e) => Ok((raw, Some(format!("Nota salva só com a transcrição; a extração falhou: {e:#}. Use \"Extrair de novo\".")))),
    }
}

/// Troca o arquivo `old` pela nota atualizada (o título pode ter mudado o nome).
fn replace(st: &State, old: &str, note: &Note) -> Result<String> {
    let store = st.store.lock().unwrap();
    std::fs::remove_file(store.dir().join(old))?;
    store.save(note)
}

#[derive(Deserialize)]
struct Extracted {
    title: String,
    summary: String,
    decisions: Vec<RawItem>,
    tasks: Vec<RawItem>,
    pending: Vec<RawItem>,
    questions: Vec<RawItem>,
}

#[derive(Deserialize)]
struct RawItem {
    text: String,
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    due: Option<String>,
    #[serde(default)]
    sources: Vec<u32>,
}

/// Pede ao agente resumo, decisões, tarefas, pendências e dúvidas, e descarta o
/// que não aponta para uma fala real da transcrição.
fn extract(app: &AppHandle, cfg: &Config, note: &mut Note) -> Result<()> {
    let weekday = chrono::NaiveDate::parse_from_str(&note.date, "%Y-%m-%d").map(|d| WEEKDAYS[d.weekday().num_days_from_monday() as usize]).unwrap_or("");
    let params = json!({ "lines": note.lines, "date": note.date, "weekday": weekday, "glossary": cfg.glossary, "model": cfg.model_quality });
    let reply = app.state::<State>().sidecar.call("extract", params)?;
    let ex: Extracted = serde_json::from_value(reply["note"].clone()).context("resposta da extração fora do formato")?;

    note.title = ex.title;
    note.summary = ex.summary;
    note.items = [(Kind::Decision, ex.decisions), (Kind::Task, ex.tasks), (Kind::Pending, ex.pending), (Kind::Question, ex.questions)]
        .into_iter()
        .flat_map(|(kind, items)| items.into_iter().map(move |i| Item { kind, text: i.text, owner: i.owner, due: i.due, done: false, sources: i.sources }))
        .collect();
    let rejected = note.reject_unsourced();
    if !rejected.is_empty() {
        eprintln!("extração: {} item(ns) descartado(s) por não apontarem para uma fala real", rejected.len());
    }
    Ok(())
}

// ---------- notas ----------

#[tauri::command(async)]
fn notes_list(app: AppHandle) -> Cmd<Vec<NoteMeta>> {
    let st = app.state::<State>();
    let store = st.store.lock().unwrap();
    store.sync().map_err(text)?; // pega o que foi editado fora do app
    store.list().map_err(text)
}

fn load_note(st: &State, path: &str) -> Result<Note> {
    // `read` valida que o caminho fica dentro da pasta de notas.
    let store = st.store.lock().unwrap();
    store.read(path, None, 0)?;
    let md = std::fs::read_to_string(store.dir().join(path))?;
    Note::parse(&md).ok_or_else(|| anyhow!("{path} não é uma nota de reunião"))
}

#[tauri::command(async)]
fn note_get(app: AppHandle, path: String) -> Cmd<Note> {
    load_note(&app.state::<State>(), &path).map_err(text)
}

#[tauri::command(async)]
fn note_reextract(app: AppHandle, path: String) -> Cmd<String> {
    let st = app.state::<State>();
    let cfg = st.cfg.lock().unwrap().clone();
    let mut note = load_note(&st, &path).map_err(text)?;
    extract(&app, &cfg, &mut note).and_then(|()| replace(&st, &path, &note)).map_err(text)
}

#[tauri::command(async)]
fn block_read(app: AppHandle, path: String, block: String) -> Cmd<String> {
    app.state::<State>().store.lock().unwrap().read(&path, Some(&block), 2).map_err(text)
}

/// Abre a nota no Obsidian (se a pasta estiver num vault) ou no app padrão do sistema.
#[tauri::command(async)]
fn note_open(app: AppHandle, path: String, obsidian: bool) -> Cmd<()> {
    let st = app.state::<State>();
    load_note(&st, &path).map_err(text)?;
    let abs = st.store.lock().unwrap().dir().join(&path).to_string_lossy().into_owned();
    if obsidian {
        let encoded: String = abs.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        app.opener().open_url(format!("obsidian://open?path={encoded}"), None::<&str>).map_err(|e| e.to_string())
    } else {
        app.opener().open_path(abs, None::<&str>).map_err(|e| e.to_string())
    }
}

// ---------- chat ----------

#[tauri::command(async)]
fn chat_send(app: AppHandle, text: String) -> Cmd<Value> {
    let st = app.state::<State>();
    let model = st.cfg.lock().unwrap().model_quality.clone();
    let now = Local::now();
    let today = format!("{} ({})", now.format("%Y-%m-%d"), WEEKDAYS[now.weekday().num_days_from_monday() as usize]);
    st.sidecar.call("chat.send", json!({ "thread": "main", "text": text, "model": model, "today": today })).map_err(self::text)
}

#[tauri::command(async)]
fn chat_interrupt(app: AppHandle) -> Cmd<()> {
    app.state::<State>().sidecar.call("chat.interrupt", json!({ "thread": "main" })).map(|_| ()).map_err(text)
}

/// O que o sidecar pede ao núcleo: as ferramentas do agente e os avisos de streaming.
fn on_sidecar(app: &AppHandle, method: &str, params: Value) -> Result<Value> {
    let st = app.state::<State>();
    Ok(match method {
        "chat.delta" => {
            app.emit("chat-delta", params)?;
            Value::Null
        }
        "store.search" => {
            let limit = params["limit"].as_u64().unwrap_or(10).min(50) as usize;
            json!(st.store.lock().unwrap().search(params["query"].as_str().unwrap_or_default(), limit)?)
        }
        "store.read" => {
            let context = params["context"].as_u64().unwrap_or(3).min(20) as usize;
            json!(st.store.lock().unwrap().read(params["path"].as_str().context("falta `path`")?, params["block"].as_str(), context)?)
        }
        "store.items" => json!(st.store.lock().unwrap().items(&serde_json::from_value(params)?)?),
        other => bail!("método desconhecido: {other}"),
    })
}

// ---------- configuração ----------

#[tauri::command(async)]
fn status(app: AppHandle) -> Status {
    app.state::<State>().status.lock().unwrap().clone()
}

#[tauri::command(async)]
fn config_get(app: AppHandle) -> Config {
    app.state::<State>().cfg.lock().unwrap().clone()
}

#[tauri::command(async)]
fn config_set(app: AppHandle, config: Config) -> Cmd<()> {
    let st = app.state::<State>();
    if config.notes_dir.trim().is_empty() {
        return Err("a pasta das notas não pode ficar vazia".into());
    }
    // Abre a pasta nova antes de gravar: caminho inválido não vira configuração.
    let store = Store::open(Path::new(&config.notes_dir), &st.data.join("index.sqlite")).map_err(text)?;
    std::fs::write(&st.config_file, serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    *st.store.lock().unwrap() = store;
    *st.cfg.lock().unwrap() = config;
    Ok(())
}

// ---------- inicialização ----------

fn show_window(app: &AppHandle) {
    match app.get_webview_window("main") {
        Some(w) => {
            let _ = w.show();
            let _ = w.set_focus();
        }
        // Fechar a janela destrói a webview (menos RAM em repouso); aqui ela é recriada.
        None => {
            if let Some(cfg) = app.config().app.windows.first() {
                let _ = tauri::WebviewWindowBuilder::from_config(app, cfg).and_then(|b| b.build());
            }
        }
    }
}

/// Apaga o áudio bruto das sessões mais antigas que o prazo de retenção.
fn purge_old_audio(sessions: &Path, days: u64) {
    let Ok(entries) = std::fs::read_dir(sessions) else { return };
    let limit = Duration::from_secs(days * 86_400);
    for entry in entries.flatten() {
        let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
        if age.is_some_and(|a| a > limit) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn setup(app: &AppHandle) -> Result<()> {
    let data = app.path().app_data_dir()?;
    let config_file = app.path().app_config_dir()?.join("config.json");
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(config_file.parent().unwrap())?;

    let mut cfg: Config = std::fs::read_to_string(&config_file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    // Variáveis de ambiente só para desenvolvimento e teste.
    if let Ok(dir) = std::env::var("COPILOT_NOTES_DIR") {
        cfg.notes_dir = dir;
    }
    if cfg.notes_dir.is_empty() {
        cfg.notes_dir = app.path().document_dir()?.join("Copilot").to_string_lossy().into_owned();
    }
    let models = std::env::var("COPILOT_MODELS_DIR").map(PathBuf::from).unwrap_or_else(|_| data.join("models"));
    let store = Store::open(Path::new(&cfg.notes_dir), &data.join("index.sqlite"))?;
    purge_old_audio(&data.join("sessions"), cfg.audio_retention_days);

    let toggle = MenuItem::with_id(app, "toggle", "Gravar", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Abrir janela", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::with_id("main").menu(&Menu::with_items(app, &[&toggle, &open, &quit])?).tooltip("Copilot");
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, event| match event.id.as_ref() {
        "toggle" => {
            let recording = app.state::<State>().session.lock().unwrap().is_some();
            if let Err(e) = if recording { stop(app) } else { start(app) } {
                set_status(app, "error", Some(format!("{e:#}")), None);
            }
        }
        "open" => show_window(app),
        "quit" => app.exit(0),
        _ => {}
    })
    .build(app)?;

    let handle = app.clone();
    let sidecar = Sidecar::new(Arc::new(move |method, params| on_sidecar(&handle, method, params)));
    app.manage(State {
        data,
        config_file,
        models,
        cfg: Mutex::new(cfg),
        store: Mutex::new(store),
        session: Mutex::new(None),
        status: Mutex::new(Status { state: "idle", ..Default::default() }),
        sidecar,
        toggle,
    });

    // `--hidden`: inicia só na bandeja (para iniciar junto com o sistema).
    if !std::env::args().any(|a| a == "--hidden") {
        show_window(app);
    }
    if let Ok(secs) = std::env::var("COPILOT_SELFTEST") {
        let app = app.clone();
        std::thread::spawn(move || selftest(&app, secs.parse().unwrap_or(20)));
    }
    Ok(())
}

#[tauri::command]
fn selftest_ui(text: String) {
    println!("SELFTEST ui ({} caracteres): {}", text.chars().count(), text.chars().take(400).collect::<String>().replace('\n', " | "));
}

/// Verificação de ponta a ponta pelo caminho real (sem cliques): grava `secs`
/// segundos, espera a nota e, se `COPILOT_SELFTEST_ASK` existir, pergunta ao chat.
/// Uso: COPILOT_SELFTEST=30 COPILOT_SELFTEST_ASK="o que foi dito?" copilot
fn selftest(app: &AppHandle, secs: u64) {
    let run = || -> Result<()> {
        start(app)?;
        println!("SELFTEST gravando {secs} s");
        std::thread::sleep(Duration::from_secs(secs));
        let began = Instant::now();
        stop(app)?;
        let status = loop {
            std::thread::sleep(Duration::from_millis(300));
            let s = app.state::<State>().status.lock().unwrap().clone();
            if matches!(s.state, "idle" | "error") {
                break s;
            }
        };
        println!("SELFTEST pipeline {:.1} s · estado {} · nota {:?} · aviso {:?}", began.elapsed().as_secs_f64(), status.state, status.note, status.message);
        let path = status.note.context("o pipeline não gerou nota")?;
        println!("SELFTEST nota:\n{}", std::fs::read_to_string(app.state::<State>().store.lock().unwrap().dir().join(&path))?);
        // Com janela aberta, confere que a UI real carregou e leu a nota pelo IPC real.
        if let Some(window) = app.get_webview_window("main") {
            window.eval("window.__TAURI_INTERNALS__.invoke('selftest_ui', { text: document.body.innerText })")?;
            std::thread::sleep(Duration::from_secs(2));
        }
        if let Ok(question) = std::env::var("COPILOT_SELFTEST_ASK") {
            let reply = chat_send(app.clone(), question.clone()).map_err(|e| anyhow!(e))?;
            println!("SELFTEST chat: {question}\n{}\n(primeiro token {} ms · total {} ms)", reply["text"].as_str().unwrap_or(""), reply["ttft_ms"], reply["duration_ms"]);
        }
        Ok(())
    };
    match run() {
        Ok(()) => println!("SELFTEST ok"),
        Err(e) => println!("SELFTEST FALHOU: {e:#}"),
    }
    // Fecha a janela e espera, para dar tempo de medir a memória só com a bandeja.
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.close();
        println!("SELFTEST janela fechada");
        std::thread::sleep(Duration::from_secs(8));
    }
    app.exit(0);
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| Ok(setup(app.handle())?))
        .invoke_handler(tauri::generate_handler![
            status,
            record_start,
            record_pause,
            record_discard,
            record_stop,
            notes_list,
            note_get,
            note_reextract,
            note_open,
            block_read,
            chat_send,
            chat_interrupt,
            config_get,
            config_set,
            selftest_ui
        ])
        .build(tauri::generate_context!())
        .expect("falha ao iniciar o app")
        .run(|app, event| match event {
            // Fechar a janela não encerra o app: ele continua na bandeja.
            RunEvent::ExitRequested { api, code, .. } if code.is_none() => api.prevent_exit(),
            RunEvent::Exit => app.state::<State>().sidecar.kill(),
            _ => {}
        });
}
