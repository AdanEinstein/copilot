//! App Tauri: gravação, pipeline pós-reunião, notas e chat.
//!
//! Núcleo fino: orquestra as crates `audio`, `stt` e `store` e fala com o sidecar
//! do agente. Toda a lógica de agente e os prompts vivem no sidecar.

mod assist;
mod screen;
mod sidecar;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, anyhow, bail};
use audio::{Bus, Capture, RATE, Track};
use chrono::{DateTime, Datelike, Local};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sidecar::Sidecar;
use store::{Action, Item, Kind, Line, Note, NoteMeta, Screen, Store};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Listener, Manager, RunEvent, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::UpdaterExt;

const WEEKDAYS: [&str; 7] = ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];

/// Servidor MCP ligado ao copiloto. Segredos aparecem só pelo nome com que foram
/// guardados no cofre do sistema; o valor nunca fica neste arquivo.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Connector {
    name: String,
    /// "claude-code" (reaproveita o servidor já configurado no Claude Code), "stdio" ou "http".
    kind: String,
    command: String,
    args: Vec<String>,
    url: String,
    /// Variável de ambiente → nome do segredo.
    env: HashMap<String, String>,
    /// Cabeçalho HTTP → nome do segredo.
    headers: HashMap<String, String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    /// Pasta das notas (dentro do seu vault do Obsidian, se quiser).
    notes_dir: String,
    /// Lista de reuniões da mais antiga para a mais nova.
    oldest_first: bool,
    /// Extração pós-reunião e chat.
    model_quality: String,
    /// Ações ao vivo (Fase 2).
    model_live: String,
    stt_model: String,
    /// Nomes, projetos e siglas que a transcrição costuma errar.
    glossary: Vec<String>,
    audio_retention_days: u64,
    /// Transcreve durante a reunião (necessário para as ações ao vivo). Mantém o
    /// modelo de transcrição (~1 GB) e o agente na memória enquanto grava.
    live_transcription: bool,
    hotkey_record: String,
    hotkey_suggest: String,
    hotkey_explain: String,
    /// Esconde o painel do compartilhamento de tela (funciona no Windows).
    panel_hidden_from_share: bool,
    /// Durante a gravação, captura a tela de tempos em tempos e guarda uma descrição
    /// em texto do que mudou. Desligado por padrão: só liga por escolha sua.
    screen_context: bool,
    screen_interval_secs: u64,
    connectors: Vec<Connector>,
    /// Usa também os conectores da conta Claude (Gmail, Agenda, Drive...).
    claude_connectors: bool,
    /// Ferramentas de conector que o usuário mandou parar de confirmar.
    trusted_tools: Vec<String>,
    /// A conversa guiada do primeiro uso já aconteceu.
    onboarded: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            notes_dir: String::new(),
            oldest_first: false,
            model_quality: "claude-opus-5-6".into(),
            model_live: "claude-haiku-5-5".into(),
            stt_model: stt::DEFAULT_MODEL.into(),
            glossary: vec![],
            audio_retention_days: 7,
            live_transcription: true,
            // Ctrl+Alt+letra é AltGr+letra no teclado ABNT2; por isso teclas de função.
            hotkey_record: "Ctrl+Shift+F7".into(),
            hotkey_suggest: "Ctrl+Shift+F8".into(),
            hotkey_explain: "Ctrl+Shift+F9".into(),
            panel_hidden_from_share: true,
            screen_context: false,
            screen_interval_secs: 30,
            connectors: vec![],
            claude_connectors: false,
            trusted_tools: vec![],
            onboarded: false,
        }
    }
}

/// `state`: idle | recording | paused | transcribing | extracting | discarding | error
/// Só apresentação: quem impede trabalho simultâneo é `State::session` e `State::busy`.
#[derive(Clone, Default, Serialize)]
struct Status {
    state: &'static str,
    message: Option<String>,
    note: Option<String>,
    /// Segundos gravados, sem contar pausas; 0 fora da gravação.
    elapsed_secs: u64,
}

/// Transcrição durante a reunião: mais um assinante do barramento de áudio.
struct Live {
    segments: Arc<Mutex<Vec<stt::Segment>>>,
    worker: JoinHandle<Result<()>>,
    /// Gravação descartada: o trabalhador larga o áudio que falta e não mostra mais nenhuma fala.
    discarded: Arc<AtomicBool>,
}

struct Session {
    capture: Capture,
    dir: PathBuf,
    started: DateTime<Local>,
    writer: JoinHandle<Result<()>>,
    live: Option<Live>,
    /// Sugestões e explicações pedidas durante a reunião; vão para a nota.
    actions: Arc<Mutex<Vec<Action>>>,
    /// Descrições do que apareceu na tela (se o contexto de tela estiver ligado).
    screens: Arc<Mutex<Vec<Screen>>>,
    began: Instant,
    /// Milissegundos desde `began` em que o áudio do sistema teve som pela última vez.
    heard: Arc<AtomicU64>,
    paused: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}

/// O que sobra de uma sessão depois de parar a captura.
struct Recording {
    dir: PathBuf,
    started: DateTime<Local>,
    /// Falas já transcritas ao vivo; `None` se estava desligado ou falhou.
    segments: Option<Vec<stt::Segment>>,
    actions: Vec<Action>,
    screens: Vec<Screen>,
    /// Problema da gravação que não impede a nota, mas o usuário precisa saber.
    warning: Option<String>,
}

/// Janela de transcrição enviada às ações ao vivo, em segundos.
const LIVE_WINDOW: f64 = 180.0;

fn speaker(track: Track) -> &'static str {
    if track == Track::Mic { "Eu" } else { "Outros" }
}

/// Pergunta em aberto para o usuário: o que mostrar e por onde responder.
type Ask = (Value, mpsc::Sender<Value>);

pub(crate) struct State {
    data: PathBuf,
    config_file: PathBuf,
    history_file: PathBuf,
    models: PathBuf,
    cfg: Mutex<Config>,
    store: Mutex<Store>,
    asks: Mutex<HashMap<u64, Ask>>,
    next_ask: AtomicU64,
    /// Não trave na thread principal: quem segura isto pode estar esperando por ela
    /// (bandeja, atalhos).
    session: Mutex<Option<Session>>,
    /// Pipeline, importação ou descarte em curso. Tome com `swap(true)` segurando
    /// `session` e solte em todo caminho de saída (veja `conclude`).
    busy: AtomicBool,
    /// Posição atual no WAV do microfone, em segundos (o relógio para nas pausas).
    recorded_secs: AtomicU64,
    status: Mutex<Status>,
    sidecar: Arc<Sidecar>,
    toggle: MenuItem<Wry>,
}

type Cmd<T> = Result<T, String>;
fn text(e: anyhow::Error) -> String {
    format!("{e:#}")
}

static LOG: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Registra no terminal e em `copilot.log`: o app instalado não tem terminal para olhar.
/// Nunca passe texto de transcrição nem de nota.
fn log(msg: &str) {
    use std::io::Write;
    eprintln!("{msg}");
    if let Some(mut file) = LOG.get().and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok()) {
        let _ = writeln!(file, "{} {msg}", Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

/// Arquivo de registro, para o agente escrever nele também.
pub(crate) fn log_path() -> Option<PathBuf> {
    LOG.get().cloned()
}

fn elapsed(st: &State, state: &str) -> u64 {
    if matches!(state, "recording" | "paused") { st.recorded_secs.load(Relaxed) } else { 0 }
}

fn set_status(app: &AppHandle, state: &'static str, message: Option<String>, note: Option<String>) {
    let st = app.state::<State>();
    let status = Status { state, message, note, elapsed_secs: elapsed(&st, state) };
    *st.status.lock().unwrap() = status.clone();
    // Indicador visível enquanto grava: ícone e item da bandeja mudam.
    let recording = matches!(state, "recording" | "paused");
    let _ = st.toggle.set_text(if recording { "Parar e gerar nota" } else { "Gravar" });
    if let Some(tray) = app.tray_by_id("main") {
        let icon = if recording { tauri::image::Image::from_bytes(include_bytes!("../icons/rec.png")).ok() } else { app.default_window_icon().cloned() };
        let _ = tray.set_icon(icon);
        let _ = tray.set_tooltip(Some(match state {
            "recording" => "Copilot — gravando",
            "paused" => "Copilot — pausado",
            _ => "Copilot",
        }));
    }
    let _ = app.emit("status", status);
}

/// Adianta o download do modelo de transcrição para a abertura do app e a troca de modelo nos ajustes,
/// em vez da primeira gravação. Se falhar (sem rede), a gravação tenta de novo e avisa como antes.
fn warm_model(app: &AppHandle) {
    let st = app.state::<State>();
    let (models, model) = (st.models.clone(), st.cfg.lock().unwrap().stt_model.clone());
    if stt::is_ready(&models, &model) {
        return;
    }
    // Não cobre os problemas da abertura nem um erro à vista.
    if st.status.lock().unwrap().message.is_none() {
        notice(app, "Baixando o modelo de transcrição (~640 MB) em segundo plano. Já dá para gravar; as falas aparecem quando o download terminar.".into());
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let done = match stt::prepare(&models, &model) {
            Ok(()) => "Modelo de transcrição pronto.".to_string(),
            Err(e) => {
                log(&format!("download do modelo de transcrição: {e:#}"));
                format!("Não consegui baixar o modelo de transcrição: {e:#}. A próxima gravação tenta de novo.")
            }
        };
        // Só troca um aviso de download: não cobre um erro nem o status de outra fase.
        let ours = app.state::<State>().status.lock().unwrap().message.as_deref().is_some_and(|m| m.starts_with("Baixando o modelo"));
        if ours {
            notice(&app, done);
        }
    });
}

/// Mostra um aviso sem trocar o estado: quem avisa não sabe se a gravação já mudou de fase.
fn notice(app: &AppHandle, message: String) {
    let st = app.state::<State>();
    let status = {
        let mut status = st.status.lock().unwrap();
        (status.message, status.note, status.elapsed_secs) = (Some(message), None, elapsed(&st, status.state));
        status.clone()
    };
    let _ = app.emit("status", status);
}

/// Solta `busy` e mostra o estado final. Segura `session` para uma gravação que comece
/// neste instante não ter o "recording" dela coberto por este status.
fn conclude(app: &AppHandle, state: &'static str, message: Option<String>, note: Option<String>) {
    let st = app.state::<State>();
    let _session = st.session.lock().unwrap();
    st.busy.store(false, Relaxed);
    set_status(app, state, message, note);
}

/// Fim de um pipeline: nota pronta (com ou sem aviso) ou erro.
fn conclude_note(app: &AppHandle, outcome: Result<(String, Option<String>)>) {
    let body = match outcome {
        Ok((path, warning)) => {
            conclude(app, "idle", warning, Some(path));
            "Nota pronta.".to_owned()
        }
        Err(e) => {
            conclude(app, "error", Some(format!("{e:#}")), None);
            format!("A nota falhou: {e:#}")
        }
    };
    notify_if_closed(app, &body);
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Com a janela aberta o status já mostra; só na bandeja, ninguém ficaria sabendo.
fn notify_if_closed(app: &AppHandle, body: &str) {
    if app.get_webview_window("main").is_none() {
        notify(app, "Copilot", body);
    }
}

// ---------- gravação ----------

fn start(app: &AppHandle) -> Result<()> {
    let st = app.state::<State>();
    let mut session = st.session.lock().unwrap();
    if session.is_some() {
        bail!("já existe uma gravação em andamento");
    }
    if st.busy.load(Relaxed) {
        bail!("aguarde a nota da reunião anterior ficar pronta");
    }
    let started = Local::now();
    let dir = st.data.join("sessions").join(started.format("%Y%m%d-%H%M%S").to_string());
    std::fs::create_dir_all(&dir)?;

    let cfg = st.cfg.lock().unwrap().clone();
    let bus = Arc::new(Bus::default());
    let live = cfg.live_transcription.then(|| {
        let (rx, segments, models, emitter) = (bus.subscribe(), Arc::new(Mutex::new(Vec::new())), st.models.clone(), app.clone());
        let (out, model) = (segments.clone(), cfg.stt_model.clone());
        let discarded = Arc::new(AtomicBool::new(false));
        let gone = discarded.clone();
        let worker = std::thread::spawn(move || {
            // O `Transcriber` morre dentro do `and_then`: só depois disso há memória a devolver.
            let done = stt::Transcriber::new(&models, &model).and_then(|t| {
                // Descartada: o fluxo acaba no bloco seguinte, e a fala em curso (o `flush` do VAD) não aparece.
                t.run(rx.into_iter().take_while(|_| !gone.load(Relaxed)), |s| {
                    if gone.load(Relaxed) {
                        return;
                    }
                    let last = {
                        let mut segments = out.lock().unwrap();
                        segments.push(s);
                        last_heard(&segments)
                    };
                    let _ = emitter.emit("live-heard", last);
                })
            });
            release_memory();
            done
        });
        Live { segments, worker, discarded }
    });
    let (wav_rx, level_rx, out) = (bus.subscribe(), bus.subscribe(), dir.clone());
    let writer_dead = Arc::new(AtomicBool::new(false));
    let dead = writer_dead.clone();
    let writer = std::thread::spawn(move || audio::record_wav(wav_rx, &out).inspect_err(|_| dead.store(true, Relaxed)));
    let (meter, began, heard) = (app.clone(), Instant::now(), Arc::new(AtomicU64::new(0)));
    let loud = heard.clone();
    st.recorded_secs.store(0, Relaxed);
    std::thread::spawn(move || {
        let st = meter.state::<State>();
        let (mut peak, mut last) = ([0f32; 2], Instant::now());
        for chunk in level_rx {
            if chunk.track == Track::Mic {
                st.recorded_secs.store((chunk.start + chunk.samples.len() as u64) / RATE as u64, Relaxed);
            }
            let rms = (chunk.samples.iter().map(|s| s * s).sum::<f32>() / chunk.samples.len().max(1) as f32).sqrt();
            if chunk.track == Track::System && rms > 0.01 {
                loud.store(began.elapsed().as_millis() as u64, Relaxed);
            }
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
    if live.is_some() {
        // Mantém o agente vivo e já iniciado durante a reunião: o primeiro token
        // de uma ação ao vivo não paga a subida do processo.
        st.sidecar.keep_alive.store(true, Relaxed);
        let (sidecar, model) = (st.sidecar.clone(), cfg.model_live.clone());
        std::thread::spawn(move || {
            if let Err(e) = sidecar.call("live.warm", json!({ "model": model })) {
                log(&format!("pré-aquecimento do agente falhou: {e:#}"));
            }
        });
    }
    let has_live = live.is_some();
    let (screens, paused, stopped) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    // Só erros do dispositivo: bloco descartado por pico de carga não é "desconectado".
    let (watched, errors, over) = (app.clone(), capture.stream_errors.clone(), stopped.clone());
    std::thread::spawn(move || watch_audio(&watched, has_live, &errors, &writer_dead, &over));
    // A variável é só do autoteste: no app instalado, ver a tela depende só da configuração.
    let watch = cfg.screen_context || (cfg!(debug_assertions) && std::env::var("COPILOT_SCREEN_CONTEXT").is_ok());
    if watch && live.is_some() {
        let (app, dir, model, interval) = (app.clone(), dir.clone(), cfg.model_live.clone(), cfg.screen_interval_secs.max(5));
        let (screens, paused, stopped) = (screens.clone(), paused.clone(), stopped.clone());
        std::thread::spawn(move || watch_screen(&app, &dir, interval, &model, &stopped, &paused, &screens));
    }
    *session = Some(Session { capture, dir, started, writer, live, actions: Arc::default(), screens, began, heard, paused, stopped });
    // Ainda com `session`: um "parar" logo em seguida não pode ter o status dele coberto por este.
    set_status(app, "recording", None, None);
    if has_live && !stt::is_ready(&st.models, &cfg.stt_model) {
        notice(app, "Baixando o modelo de transcrição (~640 MB). A gravação continua; as falas aparecem quando o download terminar.".into());
    }
    drop(session);
    if has_live {
        show_panel(app);
        register_hotkeys(app, &cfg); // liga os atalhos das ações ao vivo
    }
    Ok(())
}

/// Vigia da gravação: avisa uma vez, durante a reunião, se o disco ou a captura falhar.
fn watch_audio(app: &AppHandle, live: bool, errors: &AtomicU64, writer_dead: &AtomicBool, stopped: &AtomicBool) {
    let disk = if live {
        "O áudio parou de ser gravado em disco (disco cheio?). A transcrição ao vivo continua: pare a reunião para salvar a nota."
    } else {
        "O áudio parou de ser gravado em disco (disco cheio?). A transcrição ao vivo está desligada: o que for dito daqui em diante não será guardado."
    };
    // Notifica com ou sem janela: durante a reunião ninguém está olhando para o app.
    let warn = |message: &str| {
        notice(app, message.into());
        notify(app, "Copilot — gravação", message);
    };
    let (mut disk_warned, mut capture_warned) = (false, false);
    loop {
        std::thread::sleep(Duration::from_secs(2));
        if stopped.load(Relaxed) {
            return;
        }
        if !disk_warned && writer_dead.load(Relaxed) {
            disk_warned = true;
            warn(disk);
        }
        if !capture_warned && errors.load(Relaxed) > 0 {
            capture_warned = true;
            warn("Problema na captura de áudio (dispositivo desconectado?). Confira o microfone e a saída de som.");
        }
    }
}

/// Contexto de tela: a cada intervalo captura a tela inteira e, só quando ela mudou,
/// pede ao agente uma descrição curta. A nota guarda o texto; a imagem fica na pasta
/// da sessão e some com o áudio bruto.
fn watch_screen(app: &AppHandle, dir: &Path, interval: u64, model: &str, stopped: &AtomicBool, paused: &AtomicBool, screens: &Mutex<Vec<Screen>>) {
    // Só para o autoteste (build de debug): quadros prontos no lugar da captura real.
    let mut frames: Vec<PathBuf> = match std::env::var("COPILOT_SELFTEST_SCREEN_DIR") {
        Ok(d) if cfg!(debug_assertions) => std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default(),
        _ => vec![],
    };
    frames.sort();
    let (mut last, mut n) = (None::<Vec<u8>>, 0usize);
    while !stopped.load(Relaxed) {
        if !paused.load(Relaxed) {
            let shot = dir.join(format!("tela-{n:04}.png"));
            let captured = match frames.get(n % frames.len().max(1)) {
                Some(frame) => std::fs::copy(frame, &shot).map(|_| ()).map_err(anyhow::Error::from),
                None => screen::capture_full(&shot),
            };
            n += 1;
            let print = match captured.and_then(|()| screen::fingerprint(&shot)) {
                Ok(print) => print,
                Err(e) => {
                    // Sem insistir: cada tentativa negada pode abrir outro pedido de permissão.
                    if !stopped.load(Relaxed) {
                        notice(app, format!("Contexto de tela desligado nesta reunião: {e:#}"));
                    }
                    return;
                }
            };
            if last.as_ref().is_none_or(|before| screen::changed(before, &print)) {
                last = Some(print);
                let secs = app.state::<State>().recorded_secs.load(Relaxed); // mesmo relógio das falas
                match app.state::<State>().sidecar.call("screen.describe", json!({ "image": shot, "model": model })) {
                    Ok(reply) => {
                        let text = reply["text"].as_str().unwrap_or_default().trim().to_owned();
                        if !text.is_empty() && !text.to_lowercase().starts_with("nada") {
                            let _ = app.emit("live-screen", json!({ "secs": secs, "text": text }));
                            screens.lock().unwrap().push(Screen { secs, text });
                        }
                    }
                    Err(e) => log(&format!("descrição da tela falhou: {e:#}")),
                }
            } else {
                let _ = std::fs::remove_file(&shot); // tela igual: nada a guardar
            }
        }
        for _ in 0..interval {
            if stopped.load(Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

/// Para a captura e devolve a gravação com os WAV fechados. Com `discard`, não espera a transcrição ao vivo.
fn finish(app: &AppHandle, discard: bool) -> Result<Recording> {
    let st = app.state::<State>();
    let Some(s) = st.session.lock().unwrap().take() else { bail!("nenhuma gravação em andamento") };
    s.capture.stop();
    s.stopped.store(true, Relaxed);
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.close();
    }
    // Clone antes: `register_hotkeys` trava `session`, e `start` trava `session` e depois `cfg`.
    let cfg = st.cfg.lock().unwrap().clone();
    register_hotkeys(app, &cfg); // desliga os das ações ao vivo
    st.sidecar.keep_alive.store(false, Relaxed);
    if st.sidecar.running() {
        let _ = st.sidecar.call("live.stop", json!({}));
    }
    let writer_error = match s.writer.join() {
        Ok(Ok(())) => None,
        Ok(Err(e)) => Some(format!("{e:#}")),
        Err(_) => Some("o gravador de áudio falhou".into()),
    };
    // Descarte: ninguém vai ler as falas. O trabalhador pode estar baixando o modelo (minutos, no primeiro uso):
    // fica marcado, termina sozinho e ninguém espera por ele.
    // ponytail: ele ainda termina o download e carrega o modelo antes de sair; cancelar no meio pede o `curl` em mãos.
    if let (true, Some(l)) = (discard, &s.live) {
        l.discarded.store(true, Relaxed);
    }
    // O barramento fechou: a transcrição ao vivo termina as falas pendentes e encerra.
    let segments = s.live.filter(|_| !discard).and_then(|l| match l.worker.join() {
        Ok(Ok(())) => Some(std::mem::take(&mut *l.segments.lock().unwrap())),
        Ok(Err(e)) => {
            log(&format!("transcrição ao vivo falhou, refazendo do áudio gravado: {e:#}"));
            None
        }
        Err(_) => None,
    });
    let actions = std::mem::take(&mut *s.actions.lock().unwrap());
    let screens = std::mem::take(&mut *s.screens.lock().unwrap());
    let warning = match writer_error {
        Some(e) if segments.is_none() => bail!("o áudio não foi gravado por inteiro: {e}; o que sobrou está em {}", s.dir.display()),
        Some(e) => Some(format!("O áudio em disco ficou incompleto ({e}); a nota veio da transcrição ao vivo.")),
        None => None,
    };
    Ok(Recording { dir: s.dir, started: s.started, segments, actions, screens, warning })
}

fn stop(app: &AppHandle) -> Result<()> {
    let st = app.state::<State>();
    {
        let session = st.session.lock().unwrap();
        if session.is_none() {
            bail!("nenhuma gravação em andamento");
        }
        if st.busy.swap(true, Relaxed) {
            bail!("a gravação já está sendo finalizada");
        }
    }
    set_status(app, "transcribing", None, None);
    let app = app.clone();
    std::thread::spawn(move || {
        let outcome = finish(&app, false).and_then(|rec| {
            let dir = rec.dir.clone();
            process(&app, rec).map_err(|e| e.context(format!("o áudio ficou em {}", dir.display())))
        });
        conclude_note(&app, outcome);
    });
    Ok(())
}

#[tauri::command(async)]
fn record_start(app: AppHandle) -> Cmd<()> {
    start(&app).map_err(text)
}

#[tauri::command(async)]
fn record_pause(app: AppHandle, paused: bool) -> Cmd<()> {
    let st = app.state::<State>();
    let session = st.session.lock().unwrap();
    let Some(s) = session.as_ref() else { return Err("nenhuma gravação em andamento".into()) };
    if st.busy.load(Relaxed) {
        return Err("a gravação já está sendo finalizada".into());
    }
    s.capture.set_paused(paused);
    s.paused.store(paused, Relaxed);
    set_status(&app, if paused { "paused" } else { "recording" }, None, None);
    Ok(())
}

#[tauri::command(async)]
fn record_discard(app: AppHandle) -> Cmd<()> {
    let st = app.state::<State>();
    let dir = {
        let session = st.session.lock().unwrap();
        let Some(s) = session.as_ref() else { return Err("nenhuma gravação em andamento".into()) };
        if st.busy.swap(true, Relaxed) {
            return Err("a gravação já está sendo finalizada".into());
        }
        s.dir.clone()
    };
    set_status(&app, "discarding", None, None);
    let _ = finish(&app, true); // falha do gravador não importa: o áudio vai embora de qualquer jeito
    let removed = std::fs::remove_dir_all(&dir).map_err(|e| format!("apagando {}: {e}", dir.display()));
    conclude(&app, "idle", removed.is_ok().then(|| "Gravação descartada.".into()), None);
    removed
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

/// A glibc segura a memória que o modelo liberou (medido: +180 MB em repouso
/// depois de uma reunião). Devolve ao sistema.
fn release_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        malloc_trim(0);
    }
}

/// Marca, na pasta da sessão, que a nota existe (guarda o caminho dela). Sem o marcador o
/// áudio nunca é apagado sozinho e a sessão aparece em `sessions_pending`.
const NOTE_MARKER: &str = "nota.txt";

/// Duração pelo tamanho do maior WAV (16 kHz, 16 bits, mono; 44 bytes de cabeçalho),
/// arredondada para cima: 0 quer dizer que não há áudio.
fn wav_minutes(dir: &Path) -> u32 {
    let bytes = Track::ALL.iter().filter_map(|t| std::fs::metadata(dir.join(t.file())).ok()).map(|m| m.len().saturating_sub(44)).max().unwrap_or(0);
    (bytes as f64 / (RATE as f64 * 2.0) / 60.0).ceil() as u32
}

/// Transcreve, salva a nota só com a transcrição e depois tenta a extração.
/// Devolve o caminho da nota e, se a gravação ou a extração falhou, o aviso.
fn process(app: &AppHandle, rec: Recording) -> Result<(String, Option<String>)> {
    let st = app.state::<State>();
    let cfg = st.cfg.lock().unwrap().clone();
    let (dir, started) = (&rec.dir, rec.started);
    let download = rec.segments.is_none() && !stt::is_ready(&st.models, &cfg.stt_model);
    set_status(app, "transcribing", download.then(|| "Baixando o modelo de transcrição (~640 MB)…".into()), None);

    let duration_min = wav_minutes(dir);
    let segments = match rec.segments {
        // Com a transcrição ao vivo ligada o trabalho já foi feito durante a reunião.
        Some(segments) => segments,
        None => {
            // O modelo (~1 GB) só fica na memória durante a transcrição.
            let transcriber = stt::Transcriber::new(&st.models, &cfg.stt_model)?;
            let mut segments = Vec::new();
            for track in Track::ALL.into_iter().filter(|t| dir.join(t.file()).exists()) {
                transcriber.run(audio::read_wav(&dir.join(track.file()), track)?, |s| segments.push(s))?;
            }
            segments
        }
    };
    release_memory();
    let lines: Vec<Line> = stt::merge(segments)
        .into_iter()
        .enumerate()
        .map(|(i, s)| Line { id: i as u32 + 1, secs: s.start as u64, speaker: speaker(s.track).into(), text: s.text })
        .collect();
    if lines.is_empty() {
        bail!("nenhuma fala detectada na gravação");
    }
    // Recortes de tela saem da pasta da sessão e vão para junto das notas.
    let mut actions = rec.actions;
    for (n, action) in actions.iter_mut().enumerate() {
        if let Some(shot) = action.image.take() {
            let rel = format!("Reuniões/anexos/{}-{}.png", started.format("%Y%m%d-%H%M%S"), n + 1);
            let dest = st.store.lock().unwrap().dir().join(&rel);
            std::fs::create_dir_all(dest.parent().unwrap())?;
            std::fs::copy(&shot, &dest).with_context(|| format!("copiando o recorte {shot}"))?;
            action.image = Some(rel);
        }
    }
    let mut note = Note {
        title: format!("Reunião de {}", started.format("%d-%m-%Y %Hh%M")),
        date: started.format("%Y-%m-%d").to_string(),
        start: started.format("%H:%M").to_string(),
        duration_min,
        actions,
        screens: rec.screens,
        lines,
        ..Default::default()
    };
    // Salva antes de chamar o modelo: sem rede, a transcrição já está garantida.
    let raw = st.store.lock().unwrap().save(&note)?;
    let _ = std::fs::write(dir.join(NOTE_MARKER), &raw);

    set_status(app, "extracting", None, None);
    match extract(app, &cfg, &mut note).and_then(|()| replace(&st, &raw, &note)) {
        Ok(path) => Ok((path, rec.warning)),
        Err(e) => {
            let failed = format!("Nota salva só com a transcrição; a extração falhou: {e:#}. Use \"Extrair de novo\".");
            Ok((raw, Some(rec.warning.into_iter().chain([failed]).collect::<Vec<_>>().join(" "))))
        }
    }
}

/// Troca o arquivo `old` pela nota atualizada (o título pode ter mudado o nome).
fn replace(st: &State, old: &str, note: &Note) -> Result<String> {
    st.store.lock().unwrap().replace(old, note)
}

/// Mantém concluído, na lista refeita, o item que já estava: mesmo tipo e mesmo texto ou
/// mesmas falas de origem (o modelo costuma reescrever o texto).
fn inherit_done(old: &[Item], new: &mut [Item]) {
    let key = |i: &Item| i.text.trim().to_lowercase();
    for item in new {
        item.done |= old.iter().any(|o| o.done && o.kind == item.kind && (key(o) == key(item) || (!o.sources.is_empty() && o.sources == item.sources)));
    }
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
    let params = json!({ "lines": note.lines, "screens": note.screens, "date": note.date, "weekday": weekday, "glossary": cfg.glossary, "model": cfg.model_quality });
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
        log(&format!("extração: {} item(ns) descartado(s) por não apontarem para uma fala real", rejected.len()));
    }
    Ok(())
}

/// Transcreve uma gravação feita fora do app (qualquer formato que o ffmpeg leia) e
/// gera a nota pelo mesmo pipeline. Sem trilhas separadas: tudo entra como "Outros".
#[tauri::command(async)]
fn import_audio(app: AppHandle, path: String) -> Cmd<()> {
    let st = app.state::<State>();
    {
        let session = st.session.lock().unwrap();
        if session.is_some() || st.busy.swap(true, Relaxed) {
            return Err("termine a gravação ou a nota em andamento antes de importar".into());
        }
    }
    set_status(&app, "transcribing", Some("Convertendo o arquivo…".into()), None);
    let started = Local::now();
    let dir = st.data.join("sessions").join(format!("{}-importado", started.format("%Y%m%d-%H%M%S")));
    if let Err(e) = convert(&path, &dir) {
        // O original continua com o usuário: a pasta pela metade não serve para nada.
        let _ = std::fs::remove_dir_all(&dir);
        conclude(&app, "idle", None, None);
        return Err(text(e));
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let rec = Recording { dir, started, segments: None, actions: vec![], screens: vec![], warning: None };
        conclude_note(&app, process(&app, rec));
    });
    Ok(())
}

/// Abre o seletor de arquivo do sistema para a importação. `None` se o usuário cancelar.
#[tauri::command(async)]
fn import_pick(app: AppHandle) -> Cmd<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    // ponytail: lista fixa do que costuma chegar; o ffmpeg lê mais formatos que estes.
    let mut dialog = app.dialog().file().add_filter("Áudio ou vídeo", &["wav", "mp3", "m4a", "aac", "ogg", "opus", "flac", "mp4", "mkv", "mov", "webm"]);
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    // Espera a escolha: só pode rodar fora da thread principal, como todo comando `async` daqui.
    let picked = dialog.blocking_pick_file().map(|file| file.into_path().map(|p| p.to_string_lossy().into_owned()));
    picked.transpose().map_err(|e| e.to_string())
}

/// Converte `path` para o WAV da trilha do sistema em `dir`.
fn convert(path: &str, dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    // ponytail: o ffmpeg do sistema faz a conversão; sem ele, só o que já gravamos aqui.
    let mut ffmpeg = std::process::Command::new("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        ffmpeg.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: sem janela de console piscando
    }
    let converted = ffmpeg
        .args(["-loglevel", "error", "-y", "-i", path, "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"])
        .arg(dir.join(Track::System.file()))
        .status();
    match converted {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => bail!("o ffmpeg não conseguiu ler {path}"),
        Err(_) => bail!("para importar gravações é preciso ter o ffmpeg instalado"),
    }
}

// ---------- sessões sem nota ----------

#[derive(Serialize)]
struct PendingSession {
    name: String,
    /// `AAAA-MM-DD HH:MM`
    started: String,
    minutes: u32,
}

/// Início da gravação, pelos 15 primeiros caracteres do nome da pasta.
fn session_started(name: &str) -> Option<DateTime<Local>> {
    chrono::NaiveDateTime::parse_from_str(name.get(..15)?, "%Y%m%d-%H%M%S").ok()?.and_local_timezone(Local).earliest()
}

/// O nome vem da interface e vira caminho a ler ou apagar: tem que ser uma pasta de `sessions`.
/// "." passaria pela checagem de ".." e apagaria todas; ":" troca de unidade no Windows.
fn valid_session_name(name: &str) -> bool {
    !name.is_empty() && name != "." && !name.contains("..") && !name.contains(['/', '\\', ':'])
}

/// Gravações com áudio em disco que não viraram nota, da mais nova para a mais antiga.
#[tauri::command(async)]
fn sessions_pending(app: AppHandle) -> Vec<PendingSession> {
    let st = app.state::<State>();
    let active = {
        let session = st.session.lock().unwrap();
        // A sessão em processamento também está sem marcador: não é pendência ainda.
        if st.busy.load(Relaxed) {
            return vec![];
        }
        session.as_ref().map(|s| s.dir.clone())
    };
    let Ok(entries) = std::fs::read_dir(st.data.join("sessions")) else { return vec![] };
    let mut pending: Vec<PendingSession> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|dir| dir.is_dir() && Some(dir) != active.as_ref() && !dir.join(NOTE_MARKER).exists())
        .filter_map(|dir| {
            let (name, minutes) = (dir.file_name()?.to_str()?.to_owned(), wav_minutes(&dir));
            let started = session_started(&name).map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
            (minutes > 0).then_some(PendingSession { name, started, minutes })
        })
        .collect();
    pending.sort_by(|a, b| b.name.cmp(&a.name));
    pending
}

/// Refaz a nota a partir do áudio que ficou em disco.
#[tauri::command(async)]
fn session_reprocess(app: AppHandle, name: String) -> Cmd<()> {
    let st = app.state::<State>();
    let dir = st.data.join("sessions").join(&name);
    if !valid_session_name(&name) || !dir.is_dir() {
        return Err(format!("sessão não encontrada: {name}"));
    }
    {
        let session = st.session.lock().unwrap();
        if session.is_some() || st.busy.swap(true, Relaxed) {
            return Err("termine a gravação ou a nota em andamento antes de refazer esta".into());
        }
    }
    set_status(&app, "transcribing", None, None);
    let app = app.clone();
    std::thread::spawn(move || {
        let started = session_started(&name).unwrap_or_else(Local::now);
        let rec = Recording { dir, started, segments: None, actions: vec![], screens: vec![], warning: None };
        conclude_note(&app, process(&app, rec));
    });
    Ok(())
}

#[tauri::command(async)]
fn session_delete(app: AppHandle, name: String) -> Cmd<()> {
    if !valid_session_name(&name) {
        return Err(format!("sessão não encontrada: {name}"));
    }
    let st = app.state::<State>();
    let dir = st.data.join("sessions").join(&name);
    // Segura `session` até o fim: nada começa a usar a pasta enquanto ela é apagada.
    let session = st.session.lock().unwrap();
    if st.busy.load(Relaxed) || session.as_ref().is_some_and(|s| s.dir == dir) {
        return Err("esta gravação pode estar em uso; espere terminar para apagar".into());
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("apagando {}: {e}", dir.display()))
}

// ---------- notas ----------

#[tauri::command(async)]
fn notes_list(app: AppHandle) -> Cmd<Vec<NoteMeta>> {
    let st = app.state::<State>();
    let oldest_first = st.cfg.lock().unwrap().oldest_first;
    let store = st.store.lock().unwrap();
    store.sync().map_err(text)?; // pega o que foi editado fora do app
    let mut notes = store.list().map_err(text)?;
    if oldest_first {
        notes.reverse();
    }
    Ok(notes)
}

/// Texto para colar num agente fora do app: caminho e essencial de cada nota de `paths`.
#[tauri::command(async)]
fn notes_context(app: AppHandle, paths: Vec<String>) -> Cmd<String> {
    app.state::<State>().store.lock().unwrap().context(&paths).map_err(text)
}

/// Muda a nota de pasta. `folder` é relativa a `Reuniões/`, e a que não existir é criada. Devolve o caminho novo.
#[tauri::command(async)]
fn note_move(app: AppHandle, path: String, folder: String) -> Cmd<String> {
    let st = app.state::<State>();
    // O pipeline guarda o caminho da nota que está gerando: mudá-la no meio deixaria duas.
    if st.busy.load(Relaxed) {
        return Err("espere a nota em andamento ficar pronta para mudar de pasta".into());
    }
    st.store.lock().unwrap().move_to(&path, &folder).map_err(text)
}

/// Pastas de reuniões, inclusive as vazias, relativas a `Reuniões/`.
#[tauri::command(async)]
fn folders_list(app: AppHandle) -> Vec<String> {
    app.state::<State>().store.lock().unwrap().folders()
}

#[tauri::command(async)]
fn folder_create(app: AppHandle, folder: String) -> Cmd<String> {
    app.state::<State>().store.lock().unwrap().folder_create(&folder).map_err(text)
}

/// Troca o nome da pasta; `name` é só o nome, sem o caminho. Devolve o caminho novo.
#[tauri::command(async)]
fn folder_rename(app: AppHandle, folder: String, name: String) -> Cmd<String> {
    let st = app.state::<State>();
    // Mesmo motivo de `note_move`: a nota em andamento pode estar nesta pasta.
    if st.busy.load(Relaxed) {
        return Err("espere a nota em andamento ficar pronta para renomear a pasta".into());
    }
    st.store.lock().unwrap().folder_rename(&folder, &name).map_err(text)
}

/// Só apaga pasta vazia.
#[tauri::command(async)]
fn folder_delete(app: AppHandle, folder: String) -> Cmd<()> {
    app.state::<State>().store.lock().unwrap().folder_delete(&folder).map_err(text)
}

/// Resultado da busca na lista de notas. `block` só existe quando o trecho é uma fala.
#[derive(Debug, PartialEq, Serialize)]
struct SearchHit {
    path: String,
    block: Option<u32>,
    date: String,
    title: String,
    text: String,
}

fn search_hit(hit: store::Hit) -> SearchHit {
    // Item também guarda um bloco (a fala de origem), mas o trecho achado não é a fala.
    let block = if hit.kind == "speech" { hit.block.strip_prefix('s').and_then(|id| id.parse().ok()) } else { None };
    SearchHit { path: hit.path, block, date: hit.date, title: hit.title, text: hit.text }
}

/// Busca nas notas. Sem `sync`: roda a cada tecla; o que mudou fora do app entra na próxima `notes_list`.
#[tauri::command(async)]
fn notes_search(app: AppHandle, query: String) -> Cmd<Vec<SearchHit>> {
    let hits = app.state::<State>().store.lock().unwrap().search(&query, 20).map_err(text)?;
    Ok(hits.into_iter().map(search_hit).collect())
}

/// Marca ou desmarca uma tarefa ou pendência na própria nota. `index` é a posição em `items` de `note_get`.
#[tauri::command(async)]
fn item_set_done(app: AppHandle, path: String, index: usize, done: bool) -> Cmd<Note> {
    app.state::<State>().store.lock().unwrap().set_done(&path, index, done).map_err(text)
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
    let old = note.items.clone();
    extract(&app, &cfg, &mut note).map_err(text)?;
    inherit_done(&old, &mut note.items);
    backup(&st, &path).and_then(|()| replace(&st, &path, &note)).map_err(text)
}

/// Copia a nota como está em disco para `data/backups` antes de ela ser refeita.
fn backup(st: &State, path: &str) -> Result<()> {
    let dir = st.data.join("backups");
    std::fs::create_dir_all(&dir)?;
    let current = st.store.lock().unwrap().dir().join(path);
    let name = current.file_name().context("nota sem nome de arquivo")?.to_string_lossy().into_owned();
    std::fs::copy(&current, dir.join(format!("{}-{name}", Local::now().format("%Y%m%d-%H%M%S")))).context("copiando a nota antes de refazer")?;
    Ok(())
}

#[tauri::command(async)]
fn block_read(app: AppHandle, path: String, block: String) -> Cmd<String> {
    app.state::<State>().store.lock().unwrap().read(&path, Some(&block), 2).map_err(text)
}

/// O atualizador, ou `None` quando não há o que atualizar: só um app instalado por pacote (instalador do
/// Windows, `.app`, AppImage, `.deb`) sabe se trocar; um binário aberto de `target/` não.
/// Em desenvolvimento, `COPILOT_UPDATE_URL` aponta para um manifesto de teste e libera a atualização.
fn updater(app: &AppHandle) -> Option<tauri_plugin_updater::Updater> {
    let builder = app.updater_builder();
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("COPILOT_UPDATE_URL") {
        return builder.endpoints(vec![url.parse().ok()?]).ok()?.build().ok();
    }
    tauri::utils::platform::bundle_type()?;
    builder.build().ok()
}

/// Versão mais nova publicada, se for maior que a deste app. Sem rede ou sem manifesto, fica quieto.
/// O manifesto (`latest.json`) só entra na release depois de todos os instaladores: até lá não há aviso.
#[tauri::command]
async fn update_check(app: AppHandle) -> Option<String> {
    Some(updater(&app)?.check().await.ok()??.version)
}

/// Baixa a versão nova, confere a assinatura, instala e reabre o app.
/// No `.deb` o sistema pede a senha de administrador; no Windows quem reabre é o instalador.
// ponytail: sem barra de progresso; o download (dezenas de MB) cabe num "Baixando…".
#[tauri::command]
async fn update_install(app: AppHandle) -> Cmd<()> {
    {
        let st = app.state::<State>();
        if st.session.lock().unwrap().is_some() || st.busy.load(Relaxed) {
            return Err("Há uma gravação ou nota em andamento. Termine antes de atualizar.".into());
        }
    }
    let manual = "Baixe o instalador em github.com/AdanEinstein/copilot/releases/latest.";
    let Some(updater) = updater(&app) else { return Err(format!("Este app não se atualiza sozinho. {manual}")) };
    let update = updater.check().await.map_err(|e| format!("Não consegui consultar a versão nova: {e}. {manual}"))?;
    let Some(update) = update else { return Err("Você já está na versão mais recente.".into()) };
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| format!("Não consegui instalar a versão {}: {e}. {manual}", update.version))?;
    app.restart()
}

/// A nota está dentro de um vault do Obsidian? A marca é a pasta `.obsidian` na raiz do vault.
// ponytail: vault copiado de outra máquina tem a pasta sem estar registrado no Obsidian; aí o erro ainda é o dele.
fn in_obsidian_vault(note: &Path) -> bool {
    note.ancestors().skip(1).any(|dir| dir.join(".obsidian").is_dir())
}

/// Abre a nota no Obsidian (se a pasta estiver num vault) ou no app padrão do sistema.
#[tauri::command(async)]
fn note_open(app: AppHandle, path: String, obsidian: bool) -> Cmd<()> {
    let st = app.state::<State>();
    load_note(&st, &path).map_err(text)?;
    let dir = st.store.lock().unwrap().dir().to_path_buf();
    let abs = dir.join(&path).to_string_lossy().into_owned();
    if obsidian {
        // Fora de um vault o Obsidian só mostra "Vault not found", sem dizer o que fazer.
        if !in_obsidian_vault(Path::new(&abs)) {
            return Err(format!("A pasta das notas não está num vault do Obsidian. No Obsidian, escolha \"Abrir pasta como cofre\" (Open folder as vault) e aponte para {}; ou mude a pasta das notas, em Ajustes, para dentro do seu vault.", dir.display()));
        }
        let encoded: String = abs.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        app.opener().open_url(format!("obsidian://open?path={encoded}"), None::<&str>).map_err(|e| e.to_string())
    } else {
        app.opener().open_path(abs, None::<&str>).map_err(|e| e.to_string())
    }
}

// ---------- ações ao vivo ----------

fn spoken(s: &stt::Segment) -> Value {
    json!({ "secs": s.start as u64, "speaker": speaker(s.track), "text": s.text })
}

/// As últimas falas para o painel, sem eco e em ordem, como vão para a nota. Vai a lista inteira, e não só
/// a fala nova: a que acabou de fechar pode ter começado antes de outra ou revelar que a anterior era eco.
fn last_heard(segments: &[stt::Segment]) -> Vec<Value> {
    // O eco fica a segundos da fala que o causou: 20 trechos bastam, e a reunião longa não pesa.
    let merged = stt::merge(segments[segments.len().saturating_sub(20)..].to_vec());
    merged[merged.len().saturating_sub(3)..].iter().map(spoken).collect()
}

/// Últimos `LIVE_WINDOW` segundos de fala (já sem eco) e o instante atual da reunião.
fn live_window(st: &State) -> Result<(Vec<Value>, u64)> {
    let session = st.session.lock().unwrap();
    let live = session.as_ref().context("as ações ao vivo só funcionam durante uma gravação")?.live.as_ref();
    let segments = live.context("a transcrição ao vivo está desligada nos Ajustes")?.segments.lock().unwrap().clone();
    let merged = stt::merge(segments);
    // O "agora" é o fim da última fala: o relógio das falas para durante as pausas.
    let now = merged.last().map_or(0.0, |s| s.end);
    let lines = merged.iter().filter(|s| s.end > now - LIVE_WINDOW).map(spoken).collect();
    Ok((lines, now as u64))
}

/// Se alguém acabou de falar, a pergunta pode ainda estar fechando na transcrição
/// (0,8 s de silêncio + decodificação). Espera essa fala virar texto, por até 3 s,
/// em vez de responder sem ela.
fn wait_for_speech(st: &State) {
    let Some((segments, heard, began)) = st.session.lock().unwrap().as_ref().and_then(|s| Some((s.live.as_ref()?.segments.clone(), s.heard.clone(), s.began))) else { return };
    if (began.elapsed().as_millis() as u64).saturating_sub(heard.load(Relaxed)) > 1500 {
        return; // silêncio há mais de 1,5 s: a última fala já foi transcrita
    }
    let (before, until) = (segments.lock().unwrap().len(), Instant::now() + Duration::from_secs(3));
    while Instant::now() < until && segments.lock().unwrap().len() == before {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Sugerir resposta (`image: None`) ou explicar um recorte de tela. A resposta chega
/// em streaming pelo evento `live-delta` e fica registrada para a nota da reunião.
fn live_action(app: &AppHandle, image: Option<PathBuf>) -> Result<Value> {
    let st = app.state::<State>();
    let cfg = st.cfg.lock().unwrap().clone();
    if image.is_none() {
        wait_for_speech(&st);
    }
    let (window, now) = live_window(&st)?;
    let on_screen: Vec<String> = st.session.lock().unwrap().as_ref().map(|s| s.screens.lock().unwrap().iter().rev().take(2).rev().map(|x| x.text.clone()).collect()).unwrap_or_default();
    let kind = if image.is_some() { "Explicar tela" } else { "Sugerir resposta" };
    let _ = app.emit("live-start", json!({ "kind": kind }));
    let reply = match &image {
        None => {
            if window.is_empty() {
                bail!("ainda não há fala transcrita nesta reunião");
            }
            // A pergunta está nas últimas falas dos outros: é com elas que a memória é consultada.
            let asked: Vec<&str> = window.iter().rev().filter(|l| l["speaker"] == "Outros").take(2).filter_map(|l| l["text"].as_str()).collect();
            let hits = st.store.lock().unwrap().search(&asked.join(" "), 8)?;
            st.sidecar.call("live.suggest", json!({ "window": window, "hits": hits, "screen": on_screen, "glossary": cfg.glossary, "model": cfg.model_live }))?
        }
        Some(path) => st.sidecar.call("live.explain", json!({ "image": path, "window": window, "glossary": cfg.glossary, "model": cfg.model_live }))?,
    };
    if let Some(session) = st.session.lock().unwrap().as_ref() {
        let image = image.map(|p| p.to_string_lossy().into_owned());
        session.actions.lock().unwrap().push(Action { secs: now, kind: kind.into(), text: reply["text"].as_str().unwrap_or_default().into(), image });
    }
    Ok(reply)
}

/// Roda uma ação ao vivo avisando o painel do começo, do fim e de erro.
fn live_run(app: &AppHandle, action: impl FnOnce() -> Result<Value>) -> Cmd<Value> {
    show_panel(app);
    let out = action().map_err(text);
    let _ = app.emit("live-done", json!({ "error": out.as_ref().err() }));
    out
}

#[tauri::command(async)]
fn live_suggest(app: AppHandle) -> Cmd<Value> {
    live_run(&app, || live_action(&app, None))
}

#[tauri::command(async)]
fn live_explain(app: AppHandle) -> Cmd<Value> {
    live_run(&app, || {
        let dir = app.state::<State>().session.lock().unwrap().as_ref().map(|s| s.dir.clone()).context("as ações ao vivo só funcionam durante uma gravação")?;
        let shot = dir.join(format!("recorte-{}.png", Local::now().format("%H%M%S")));
        screen::capture_region(&shot)?;
        live_action(&app, Some(shot))
    })
}

/// Pergunta de acompanhamento sobre a última ação; entra no mesmo registro da nota.
#[tauri::command(async)]
fn live_followup(app: AppHandle, text: String) -> Cmd<Value> {
    live_run(&app, || {
        let st = app.state::<State>();
        let _ = app.emit("live-start", json!({ "kind": "Acompanhamento", "question": text }));
        let reply = st.sidecar.call("live.followup", json!({ "text": text }))?;
        if let Some(session) = st.session.lock().unwrap().as_ref() {
            if let Some(last) = session.actions.lock().unwrap().last_mut() {
                last.text += &format!("\n\nPergunta: {text}\n{}", reply["text"].as_str().unwrap_or_default());
            }
        }
        Ok(reply)
    })
}

// ---------- chat ----------

#[tauri::command(async)]
fn chat_send(app: AppHandle, text: String, kind: Option<String>) -> Cmd<Value> {
    let st = app.state::<State>();
    let model = st.cfg.lock().unwrap().model_quality.clone();
    let now = Local::now();
    let today = format!("{} ({})", now.format("%Y-%m-%d"), WEEKDAYS[now.weekday().num_days_from_monday() as usize]);
    let reply = st.sidecar.call("chat.send", json!({ "thread": "main", "text": text, "kind": kind, "model": model, "today": today })).map_err(self::text)?;
    if kind.as_deref() == Some("onboarding") {
        // Flag interna: a conversa guiada só é oferecida uma vez. Só depois da resposta, e
        // relendo a configuração, que o agente pode ter mudado durante a conversa.
        let mut cfg = st.cfg.lock().unwrap().clone();
        cfg.onboarded = true;
        if let Err(e) = apply_config(&app, cfg) {
            log(&format!("não consegui registrar o fim da conversa guiada: {e:#}"));
        }
    }
    Ok(reply)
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
        "live.delta" => {
            app.emit("live-delta", params)?;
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
        other => assist::handle(app, other, params)?,
    })
}

// ---------- configuração ----------

#[tauri::command(async)]
fn status(app: AppHandle) -> Status {
    let st = app.state::<State>();
    let status = st.status.lock().unwrap().clone();
    Status { elapsed_secs: elapsed(&st, status.state), ..status }
}

#[tauri::command(async)]
fn config_get(app: AppHandle) -> Config {
    app.state::<State>().cfg.lock().unwrap().clone()
}

/// Valida, grava e passa a usar a configuração. Devolve avisos que não impedem o uso.
pub(crate) fn apply_config(app: &AppHandle, mut config: Config) -> Result<Vec<String>> {
    let st = app.state::<State>();
    if config.notes_dir.trim().is_empty() {
        bail!("a pasta das notas não pode ficar vazia");
    }
    if let Some(rest) = config.notes_dir.strip_prefix("~/") {
        config.notes_dir = app.path().home_dir()?.join(rest).to_string_lossy().into_owned();
    }
    if !Path::new(&config.notes_dir).is_absolute() {
        bail!("use o caminho completo da pasta das notas");
    }
    // Nome errado apareceria só na hora de transcrever, com a reunião já acabada.
    stt::check_model(&config.stt_model)?;
    // Abre a pasta nova antes de gravar: caminho inválido não vira configuração.
    let store = Store::open(Path::new(&config.notes_dir), &st.data.join("index.sqlite"))?;
    // Grava ao lado e renomeia: uma queda no meio não deixa a configuração pela metade.
    let mut tmp = st.config_file.clone().into_os_string();
    tmp.push(".tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&config)?)?;
    std::fs::rename(&tmp, &st.config_file)?;
    *st.store.lock().unwrap() = store;
    *st.cfg.lock().unwrap() = config.clone();
    warm_model(app); // modelo trocado: baixa agora, não na próxima gravação
    // Conectores podem ter mudado: o agente recarrega na conversa em andamento.
    if st.sidecar.running() {
        let sidecar = st.sidecar.clone();
        std::thread::spawn(move || {
            let _ = sidecar.call("chat.refresh", json!({}));
        });
    }
    Ok(register_hotkeys(app, &config))
}

/// Devolve os avisos; erro só quando os ajustes não foram salvos.
#[tauri::command(async)]
fn config_set(app: AppHandle, config: Config) -> Cmd<Vec<String>> {
    apply_config(&app, config).map_err(text)
}

/// Perguntas do agente ainda sem resposta (confirmações e campos seguros).
#[tauri::command(async)]
fn asks_pending(app: AppHandle) -> Vec<Value> {
    assist::pending(&app)
}

#[tauri::command(async)]
fn ask_reply(app: AppHandle, id: u64, value: Value) -> Cmd<()> {
    if assist::reply(&app, id, value) { Ok(()) } else { Err("A pergunta do copiloto expirou. Peça de novo no chat.".into()) }
}

// ---------- inicialização ----------

pub(crate) fn show_window(app: &AppHandle) {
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

/// Painel pequeno das ações ao vivo: sempre no topo, sem roubar o foco ao aparecer
/// e, onde o sistema permite, fora do compartilhamento de tela.
fn show_panel(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.show();
        return;
    }
    let hidden = app.state::<State>().cfg.lock().unwrap().panel_hidden_from_share;
    let built = tauri::WebviewWindowBuilder::new(app, "panel", tauri::WebviewUrl::App("index.html#panel".into()))
        .title("Copilot — ao vivo")
        .inner_size(440.0, 340.0)
        .always_on_top(true)
        .focused(false)
        .skip_taskbar(true)
        .content_protected(hidden)
        .build();
    if let Err(e) = built {
        log(&format!("não consegui abrir o painel: {e}"));
    }
}

/// Abre a nota citada na janela principal.
#[tauri::command(async)]
fn focus_note(app: AppHandle, path: String, block: Option<u32>) {
    show_window(&app);
    let _ = app.emit("open-note", json!({ "path": path, "block": block }));
}

/// Ações disparadas por atalho global ou pela bandeja. Sempre em outra thread:
/// criar janela ou esperar o agente dentro do laço de eventos trava o app.
fn act(app: &AppHandle, what: &'static str) {
    let app = app.clone();
    std::thread::spawn(move || {
        let failed = match what {
            "record" if app.state::<State>().session.lock().unwrap().is_some() => stop(&app).map_err(text).err(),
            "record" => start(&app).map_err(text).err(),
            "suggest" => live_suggest(app.clone()).err(),
            "explain" => live_explain(app.clone()).err(),
            _ => None,
        };
        // Erro de ação ao vivo já foi para o painel; o de gravação vai para o status.
        if let (Some(e), "record") = (failed, what) {
            // Com uma gravação aberta, o que falhou foi parar, não começar.
            let recording = app.state::<State>().session.lock().unwrap().is_some();
            notify_if_closed(&app, &if recording { e.clone() } else { format!("Gravação não começou: {e}") });
            notice(&app, e);
        }
    });
}

/// Sai pela bandeja, a não ser que isso perca uma gravação ou nota em andamento.
/// Em outra thread porque trava `session` (veja `State`).
fn try_quit(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let st = app.state::<State>();
        let in_use = {
            let session = st.session.lock().unwrap();
            session.is_some() || st.busy.load(Relaxed)
        };
        if in_use {
            show_window(&app);
            notice(&app, "Há uma gravação ou nota em andamento. Pare ou descarte antes de sair.".into());
        } else {
            app.exit(0);
        }
    });
}

/// (Re)registra os atalhos globais. Devolve os problemas, em texto, para mostrar ao usuário.
/// Os atalhos das ações ao vivo só existem enquanto grava: fora da reunião eles não
/// roubam teclas de outros programas (Ctrl+Shift+F8/F9 são usados por IDEs).
fn register_hotkeys(app: &AppHandle, cfg: &Config) -> Vec<String> {
    let recording = app.state::<State>().session.lock().unwrap().is_some();
    // O plugin só enxerga X11; num Wayland ele registraria atalhos que nunca disparam.
    if cfg!(target_os = "linux") && std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s == "wayland") {
        return vec!["atalhos globais não funcionam no Wayland; use a bandeja ou os botões do painel".into()];
    }
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    let mut problems = Vec::new();
    for (keys, what) in [(&cfg.hotkey_record, "record"), (&cfg.hotkey_suggest, "suggest"), (&cfg.hotkey_explain, "explain")] {
        if keys.trim().is_empty() || (what != "record" && !recording) {
            continue;
        }
        let bound = shortcuts.on_shortcut(keys.as_str(), move |app, _, event| {
            if event.state == ShortcutState::Pressed {
                act(app, what);
            }
        });
        if let Err(e) = bound {
            problems.push(format!("atalho {keys} não registrado ({e})"));
        }
    }
    problems
}

/// Uma vez só: dá o marcador às sessões gravadas antes de ele existir; sem isto todas virariam
/// pendentes e nunca seriam apagadas. Efeito aceito: uma sessão antiga que tinha falhado passa a
/// contar como tendo nota e é apagada depois do prazo de retenção, contado a partir de agora.
fn mark_legacy_sessions(sessions: &Path) -> std::io::Result<()> {
    let done = sessions.join(".migrado");
    if done.exists() {
        return Ok(());
    }
    // Instalação nova também ganha o `.migrado`: senão a primeira gravação que falhasse seria
    // tomada por antiga na abertura seguinte.
    std::fs::create_dir_all(sessions)?;
    for dir in std::fs::read_dir(sessions)?.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        if !dir.join(NOTE_MARKER).exists() {
            std::fs::write(dir.join(NOTE_MARKER), "")?;
        }
    }
    std::fs::write(done, "")
}

/// Apaga o áudio bruto das sessões cuja nota foi gerada há mais que o prazo de retenção.
/// Sessão sem nota fica, porque o áudio é tudo o que resta dela. `skip` é a sessão ativa.
fn purge_old_audio(sessions: &Path, days: u64, skip: Option<&Path>) {
    let Ok(entries) = std::fs::read_dir(sessions) else { return };
    let limit = Duration::from_secs(days * 86_400);
    for entry in entries.flatten().filter(|e| Some(e.path().as_path()) != skip) {
        let age = std::fs::metadata(entry.path().join(NOTE_MARKER)).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
        if age.is_some_and(|a| a > limit) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// No Wayland a janela não carrega ícone: o GNOME procura uma entrada `.desktop` cujo
/// `StartupWMClass` seja o id que o app anuncia (`copilot`) e, sem ela, mostra a engrenagem genérica.
/// O pacote instalado traz a sua. Um binário aberto direto de `target/` não tem nenhuma, então
/// este grava a entrada e o ícone na pasta do usuário. Vale a partir da abertura seguinte.
/// O de release vira um lançador comum ("Copilot" no menu de aplicativos); o de desenvolvimento
/// fica fora do menu e só liga a janela ao ícone.
// ponytail: o lançador aponta para onde o binário estava quando rodou; se ele mudar de pasta, a entrada se corrige na abertura seguinte.
#[cfg(target_os = "linux")]
fn desktop_entry() {
    let Ok(exe) = std::env::current_exe() else { return };
    // Pacote (.deb, .rpm) e AppImage cuidam disso sozinhos; a pasta montada do AppImage nem existe depois.
    // Com o pacote instalado, a entrada dele já liga a janela ao ícone: outra aqui duplicaria o "Copilot" no menu.
    if exe.starts_with("/usr") || std::env::var_os("APPIMAGE").is_some() || Path::new("/usr/share/applications/Copilot.desktop").exists() {
        return;
    }
    let Some(share) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))) else { return };
    let icon = share.join("icons/hicolor/256x256/apps/copilot.png");
    let (name, title, hidden) = if cfg!(debug_assertions) { ("copilot-dev.desktop", "Copilot (desenvolvimento)", "NoDisplay=true\n") } else { ("copilot.desktop", "Copilot", "") };
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={title}\nComment=Copiloto de reuniões\nExec=\"{}\"\nIcon={}\nStartupWMClass=copilot\nTerminal=false\nCategories=Office;\n{hidden}",
        exe.display(),
        icon.display()
    );
    let put = |file: &Path, bytes: &[u8]| {
        if std::fs::read(file).is_ok_and(|current| current == bytes) {
            return;
        }
        if let Err(e) = std::fs::create_dir_all(file.parent().unwrap()).and_then(|()| std::fs::write(file, bytes)) {
            log(&format!("não consegui gravar {}: {e}", file.display()));
        }
    };
    put(&icon, include_bytes!("../icons/128x128@2x.png"));
    put(&share.join("applications").join(name), entry.as_bytes());
}

fn setup(app: &AppHandle) -> Result<()> {
    let mut data = app.path().app_data_dir()?;
    // COPILOT_CONFIG_FILE: só para testes, para não mexer na configuração de verdade.
    // Com variáveis de desenvolvimento o arquivo é outro: elas entram em `cfg`, e qualquer
    // ajuste salvo as gravaria por cima da configuração do app instalado.
    let dev = ["COPILOT_NOTES_DIR", "COPILOT_GLOSSARY"].iter().any(|v| std::env::var(v).is_ok());
    let default_file = app.path().app_config_dir()?.join(if dev { "config.dev.json" } else { "config.json" });
    let config_file = std::env::var("COPILOT_CONFIG_FILE").map(PathBuf::from).unwrap_or(default_file);
    let history_file = config_file.with_extension("history.json");
    let models = std::env::var("COPILOT_MODELS_DIR").map(PathBuf::from).unwrap_or_else(|_| data.join("models"));
    // Índice, sessões, backups e registro à parte dos do app instalado. Só os modelos são os
    // mesmos, para não baixar 640 MB de novo.
    if dev {
        data = data.join("dev");
    }
    std::fs::create_dir_all(&data)?;
    let log_file = LOG.get_or_init(|| data.join("copilot.log"));
    if std::fs::metadata(log_file).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::write(log_file, "");
    }
    std::fs::create_dir_all(config_file.parent().unwrap())?;

    let mut opening: Vec<String> = vec![]; // problemas da abertura, mostrados no status inicial
    let loaded = match std::fs::read(&config_file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.to_string()),
    };
    // Sem a configuração não se sabe o prazo de retenção escolhido: nada de apagar áudio.
    let may_purge = loaded.is_ok();
    let mut cfg = loaded.unwrap_or_else(|e| {
        log(&format!("configuração ilegível em {}: {e}", config_file.display()));
        let kept = config_file.with_file_name("config.invalid.json");
        opening.push(match std::fs::copy(&config_file, &kept) {
            Ok(_) => format!("A configuração estava ilegível e foi guardada em {}. Usando os padrões.", kept.display()),
            Err(e) => format!("A configuração em {} está ilegível e não consegui guardar uma cópia ({e}). Usando os padrões.", config_file.display()),
        });
        Config::default()
    });
    // Variáveis de ambiente só para desenvolvimento e teste.
    if let Ok(dir) = std::env::var("COPILOT_NOTES_DIR") {
        cfg.notes_dir = dir;
    }
    if let Ok(terms) = std::env::var("COPILOT_GLOSSARY") {
        cfg.glossary = terms.split(',').map(|t| t.trim().to_string()).collect();
    }
    if cfg.notes_dir.is_empty() {
        cfg.notes_dir = app.path().document_dir()?.join("Copilot").to_string_lossy().into_owned();
    }
    let store = match Store::open(Path::new(&cfg.notes_dir), &data.join("index.sqlite")) {
        Ok(store) => store,
        // Disco externo desligado, pasta sem permissão: o app abre mesmo assim. Índice à
        // parte, para não esvaziar o da pasta de verdade.
        Err(e) => {
            let reserve = data.join("notas");
            opening.push(format!("Não consegui abrir a pasta de notas {}: {e:#}. Usando {} até você corrigir em Ajustes.", cfg.notes_dir, reserve.display()));
            Store::open(&reserve, &data.join("index-reserva.sqlite"))?
        }
    };
    if let Err(e) = mark_legacy_sessions(&data.join("sessions")) {
        log(&format!("não consegui marcar as sessões antigas: {e}"));
    }
    if may_purge {
        purge_old_audio(&data.join("sessions"), cfg.audio_retention_days, None);
    }

    #[cfg(target_os = "linux")]
    desktop_entry();

    let toggle = MenuItem::with_id(app, "toggle", "Gravar", true, None::<&str>)?;
    let suggest = MenuItem::with_id(app, "suggest", "Sugerir resposta", true, None::<&str>)?;
    let explain = MenuItem::with_id(app, "explain", "Explicar área da tela", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Abrir janela", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::with_id("main").menu(&Menu::with_items(app, &[&toggle, &suggest, &explain, &open, &quit])?).tooltip("Copilot");
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, event| match event.id.as_ref() {
        "toggle" => act(app, "record"),
        "suggest" => act(app, "suggest"),
        "explain" => act(app, "explain"),
        "open" => show_window(app),
        "quit" => try_quit(app),
        _ => {}
    })
    .build(app)?;

    let handle = app.clone();
    let sidecar = Sidecar::new(Arc::new(move |method, params| on_sidecar(&handle, method, params)));
    app.manage(State {
        data,
        config_file,
        history_file,
        models,
        asks: Mutex::default(),
        next_ask: AtomicU64::new(1),
        cfg: Mutex::new(cfg),
        store: Mutex::new(store),
        session: Mutex::new(None),
        busy: AtomicBool::new(false),
        recorded_secs: AtomicU64::new(0),
        status: Mutex::new(Status { state: "idle", message: (!opening.is_empty()).then(|| opening.join(" ")), ..Default::default() }),
        sidecar,
        toggle,
    });

    if !(cfg!(target_os = "linux") && std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s == "wayland")) {
        app.plugin(tauri_plugin_global_shortcut::Builder::new().build())?;
    }
    let hotkeys = app.state::<State>().cfg.lock().unwrap().clone();
    for problem in register_hotkeys(app, &hotkeys) {
        log(&problem);
    }
    warm_model(app);

    // Lembrete de prazos: ao abrir e depois a cada hora, no máximo um aviso por dia.
    // A limpeza do áudio vai junto: o app pode passar semanas aberto na bandeja.
    let reminders = app.clone();
    std::thread::spawn(move || {
        let mut notified = String::new();
        loop {
            let today = Local::now().format("%Y-%m-%d").to_string();
            if today != notified && assist::remind(&reminders, &today).is_ok() {
                notified = today;
            }
            std::thread::sleep(Duration::from_secs(3600));
            let st = reminders.state::<State>();
            if may_purge && !st.busy.load(Relaxed) {
                let days = st.cfg.lock().unwrap().audio_retention_days;
                let active = st.session.lock().unwrap().as_ref().map(|s| s.dir.clone());
                purge_old_audio(&st.data.join("sessions"), days, active.as_deref());
            }
        }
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
        // COPILOT_SELFTEST_CHAT="pergunta||pergunta": conversa com o agente sem gravar.
        // Mensagens "kind:briefing" e "kind:onboarding" usam os pedidos prontos.
        if let Ok(script) = std::env::var("COPILOT_SELFTEST_CHAT") {
            for message in script.split("||") {
                let kind = message.strip_prefix("kind:").map(str::to_owned);
                let reply = chat_send(app.clone(), message.to_owned(), kind).map_err(|e| anyhow!(e))?;
                println!("SELFTEST chat: {message}\n{}\n", reply["text"].as_str().unwrap_or(""));
            }
            let st = app.state::<State>();
            println!("SELFTEST config: {}", serde_json::to_string(&*st.cfg.lock().unwrap())?);
            println!("SELFTEST lembretes: {} item(ns) vencendo até hoje", assist::due_count(app, &Local::now().format("%Y-%m-%d").to_string())?);
            // Ida e volta no cofre do sistema, apagando o segredo de teste no fim.
            let stored = assist::handle(app, "secret.request", json!({ "name": "copilot-selftest", "label": "Segredo de teste" }))?;
            println!("SELFTEST cofre: {stored} · apagado: {}", assist::forget_secret("copilot-selftest").is_ok());
            return Ok(());
        }
        // COPILOT_SELFTEST_IMPORT=<áudio>: importa uma gravação pronta e mostra a nota.
        if let Ok(file) = std::env::var("COPILOT_SELFTEST_IMPORT") {
            let began = Instant::now();
            import_audio(app.clone(), file).map_err(|e| anyhow!(e))?;
            let status = loop {
                std::thread::sleep(Duration::from_millis(300));
                let s = app.state::<State>().status.lock().unwrap().clone();
                if matches!(s.state, "idle" | "error") {
                    break s;
                }
            };
            let path = status.note.with_context(|| format!("a importação não gerou nota: {:?}", status.message))?;
            println!("SELFTEST importação {:.1} s · {path}\n{}", began.elapsed().as_secs_f64(), std::fs::read_to_string(app.state::<State>().store.lock().unwrap().dir().join(&path))?);
            return Ok(());
        }
        // COPILOT_SELFTEST_REEXTRACT=<nota>: só refaz a extração de uma nota existente.
        if let Ok(path) = std::env::var("COPILOT_SELFTEST_REEXTRACT") {
            let renamed = note_reextract(app.clone(), path.clone()).map_err(|e| anyhow!(e))?;
            let note = load_note(&app.state::<State>(), &renamed)?;
            println!("SELFTEST reextração: {path} → {renamed} · resumo com {} caracteres · {} itens", note.summary.chars().count(), note.items.len());
            return Ok(());
        }
        start(app)?;
        println!("SELFTEST gravando {secs} s");
        let dir = app.state::<State>().session.lock().unwrap().as_ref().map(|s| s.dir.clone()).context("sem sessão")?;
        // COPILOT_SELFTEST_PAUSE=n: pausa n segundos no meio. A pausa não pode entrar no WAV.
        let pause: u64 = std::env::var("COPILOT_SELFTEST_PAUSE").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
        std::thread::sleep(Duration::from_secs(secs / 2));
        if pause > 0 {
            record_pause(app.clone(), true).map_err(|e| anyhow!(e))?;
            std::thread::sleep(Duration::from_secs(pause));
            record_pause(app.clone(), false).map_err(|e| anyhow!(e))?;
        }
        std::thread::sleep(Duration::from_secs(secs - secs / 2));
        // COPILOT_SELFTEST_SUGGEST=1 e COPILOT_SELFTEST_IMAGE=<png>: ações ao vivo, medindo
        // o tempo entre o pedido (o que o atalho dispara) e o primeiro token no painel.
        let timed = |name: &str, action: &dyn Fn() -> Cmd<Value>| -> Result<()> {
            let first = Arc::new(Mutex::new(None));
            let (seen, asked) = (first.clone(), Instant::now());
            let listener = app.listen_any("live-delta", move |_| {
                seen.lock().unwrap().get_or_insert_with(Instant::now);
            });
            let reply = action().map_err(|e| anyhow!(e));
            app.unlisten(listener);
            let ttft = first.lock().unwrap().map(|t: Instant| t.duration_since(asked).as_millis());
            let reply = reply?;
            println!("SELFTEST {name} · pedido → primeiro token {ttft:?} ms · total {} ms\n{}\n", asked.elapsed().as_millis(), reply["text"].as_str().unwrap_or(""));
            Ok(())
        };
        if std::env::var("COPILOT_SELFTEST_SUGGEST").is_ok() {
            timed("sugerir resposta", &|| live_suggest(app.clone()))?;
        }
        if let Ok(image) = std::env::var("COPILOT_SELFTEST_IMAGE") {
            timed("explicar tela", &|| live_run(app, || live_action(app, Some(PathBuf::from(&image)))))?;
            timed("acompanhamento", &|| live_followup(app.clone(), "O que eu deveria perguntar sobre isso?".into()))?;
        }
        // COPILOT_SELFTEST_DISCARD=1: descarta em vez de gerar a nota.
        if std::env::var("COPILOT_SELFTEST_DISCARD").is_ok() {
            record_discard(app.clone()).map_err(|e| anyhow!(e))?;
            let status = app.state::<State>().status.lock().unwrap().clone();
            println!("SELFTEST descarte: pasta existe = {} · estado {} · {:?}", dir.exists(), status.state, status.message);
            if dir.exists() {
                bail!("o áudio descartado continua em disco");
            }
            return Ok(());
        }
        let began = Instant::now();
        stop(app)?;
        for track in Track::ALL {
            let samples: usize = audio::read_wav(&dir.join(track.file()), track)?.map(|c| c.samples.len()).sum();
            println!("SELFTEST {} {:.2} s (gravação pedida: {secs} s, pausa: {pause} s)", track.file(), samples as f64 / RATE as f64);
        }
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
            let reply = chat_send(app.clone(), question.clone(), None).map_err(|e| anyhow!(e))?;
            println!("SELFTEST chat: {question}\n{}\n(primeiro token {} ms · total {} ms)", reply["text"].as_str().unwrap_or(""), reply["ttft_ms"], reply["duration_ms"]);
        }
        Ok(())
    };
    let outcome = run();
    match &outcome {
        Ok(()) => println!("SELFTEST ok"),
        Err(e) => println!("SELFTEST FALHOU: {e:#}"),
    }
    // Fecha a janela e espera, para dar tempo de medir a memória só com a bandeja.
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.close();
        println!("SELFTEST janela fechada");
        std::thread::sleep(Duration::from_secs(8));
    }
    match outcome {
        Ok(()) => app.exit(0),
        Err(_) => app.exit(1),
    }
}

pub fn run() {
    tauri::Builder::default()
        // Primeiro plugin: abrir o app de novo mostra o que já está na bandeja e encerra este.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_window(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Só o seletor de arquivo, chamado daqui: a interface não recebe permissão de `dialog:*`.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| Ok(setup(app.handle())?))
        .invoke_handler(tauri::generate_handler![
            status,
            record_start,
            record_pause,
            record_discard,
            record_stop,
            notes_list,
            notes_context,
            notes_search,
            item_set_done,
            note_get,
            note_move,
            folders_list,
            folder_create,
            folder_rename,
            folder_delete,
            note_reextract,
            note_open,
            update_check,
            update_install,
            block_read,
            chat_send,
            chat_interrupt,
            config_get,
            config_set,
            live_suggest,
            live_explain,
            live_followup,
            focus_note,
            asks_pending,
            ask_reply,
            import_audio,
            import_pick,
            sessions_pending,
            session_reprocess,
            session_delete,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsidian_vault_is_marked_by_its_folder() {
        let root = std::env::temp_dir().join(format!("copilot-vault-{}", std::process::id()));
        let note = root.join("Reuniões/x.md");
        std::fs::create_dir_all(note.parent().unwrap()).unwrap();
        assert!(!in_obsidian_vault(&note), "pasta comum");
        std::fs::create_dir_all(root.join(".obsidian")).unwrap();
        assert!(in_obsidian_vault(&note), "a marca fica na raiz, acima da pasta das notas");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn purge_keeps_sessions_without_note() {
        let root = std::env::temp_dir().join(format!("copilot-purge-{}", std::process::id()));
        let (noted, pending) = (root.join("20261225-100000"), root.join("20261225-110000"));
        for dir in [&noted, &pending] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("mic.wav"), "x").unwrap();
        }
        std::fs::write(noted.join(NOTE_MARKER), "Reuniões/x.md").unwrap();
        std::thread::sleep(Duration::from_millis(10));

        purge_old_audio(&root, 1, None);
        assert!(noted.exists(), "ainda dentro do prazo");
        purge_old_audio(&root, 0, Some(&noted));
        assert!(noted.exists() && pending.exists(), "a sessão ativa não pode ser apagada");
        purge_old_audio(&root, 0, None);
        assert!(!noted.exists(), "prazo vencido e nota pronta");
        assert!(pending.exists(), "sem nota, o áudio é tudo o que resta");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_sessions_are_marked_once() {
        let root = std::env::temp_dir().join(format!("copilot-legacy-{}", std::process::id()));
        let (a, b, new) = (root.join("20261201-100000"), root.join("20261202-100000"), root.join("20261225-100000"));
        for dir in [&a, &b] {
            std::fs::create_dir_all(dir).unwrap();
        }
        mark_legacy_sessions(&root).unwrap();
        assert!(a.join(NOTE_MARKER).exists() && b.join(NOTE_MARKER).exists());

        std::fs::create_dir_all(&new).unwrap();
        mark_legacy_sessions(&root).unwrap();
        assert!(!new.join(NOTE_MARKER).exists(), "sessão nova sem nota é pendente de verdade");
        std::fs::remove_dir_all(&root).unwrap();

        // Instalação nova: a primeira gravação não é tomada por antiga.
        mark_legacy_sessions(&root).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        mark_legacy_sessions(&root).unwrap();
        assert!(!new.join(NOTE_MARKER).exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inherit_done_matches_text_or_sources() {
        let item = |kind, text: &str, done, sources: &[u32]| Item { kind, text: text.into(), owner: None, due: None, done, sources: sources.to_vec() };
        let inherits = |old: Item, new: Item| {
            let mut new = [new];
            inherit_done(&[old], &mut new);
            new[0].done
        };
        let old = item(Kind::Task, "Enviar proposta", true, &[3, 4]);
        assert!(inherits(old.clone(), item(Kind::Task, " enviar PROPOSTA ", false, &[9])), "mesmo texto");
        assert!(inherits(old.clone(), item(Kind::Task, "Mandar a proposta", false, &[3, 4])), "mesmas falas");
        assert!(!inherits(old.clone(), item(Kind::Pending, "Enviar proposta", false, &[3, 4])), "outro tipo");
        assert!(!inherits(old, item(Kind::Task, "Marcar reunião", false, &[5])), "outro item");
        assert!(!inherits(item(Kind::Task, "Enviar proposta", false, &[3]), item(Kind::Task, "Enviar proposta", false, &[3])), "antigo em aberto");
        assert!(!inherits(item(Kind::Task, "a", true, &[]), item(Kind::Task, "b", false, &[])), "listas vazias não são a mesma origem");
    }

    #[test]
    fn panel_shows_speech_like_the_note() {
        let seg = |track, start: f64, end: f64, text: &str| stt::Segment { track, start, end, text: text.into() };
        let shown = |segments: &[stt::Segment]| -> Vec<String> { last_heard(segments).iter().map(|l| format!("{}: {}", l["speaker"].as_str().unwrap(), l["text"].as_str().unwrap())).collect() };
        // Na ordem em que fecham: o eco chega antes da fala que o causou, e uma fala curta antes da longa que começou primeiro.
        let mut segments = vec![seg(Track::Mic, 10.2, 13.0, "a gente move o deploy"), seg(Track::Mic, 15.0, 16.0, "fechado"), seg(Track::System, 10.0, 17.0, "A gente move o deploy pra quinta, combinado?")];
        assert_eq!(shown(&segments), ["Outros: A gente move o deploy pra quinta, combinado?", "Eu: fechado"]);
        segments.extend([seg(Track::System, 20.0, 21.0, "Ótimo."), seg(Track::Mic, 22.0, 23.0, "até mais")]);
        assert_eq!(shown(&segments), ["Eu: fechado", "Outros: Ótimo.", "Eu: até mais"], "só as três últimas");
        assert!(shown(&[]).is_empty());
    }

    #[test]
    fn search_hit_block_only_for_speech() {
        let hit = |block: &str, kind: &str| store::Hit { path: "Reuniões/x.md".into(), block: block.into(), kind: kind.into(), date: "2026-12-25".into(), title: "t".into(), text: "trecho".into() };
        assert_eq!(search_hit(hit("s31", "speech")).block, Some(31));
        assert_eq!(search_hit(hit("s35", "task")).block, None, "item aponta para a fala de origem, mas não é a fala");
        assert_eq!(search_hit(hit("", "summary")).block, None);
        let shape = json!(search_hit(hit("s31", "speech")));
        assert_eq!(shape, json!({ "path": "Reuniões/x.md", "block": 31, "date": "2026-12-25", "title": "t", "text": "trecho" }));
    }

    #[test]
    fn session_names() {
        let started = session_started("20261225-143000-importado").unwrap();
        assert_eq!(started.format("%Y-%m-%d %H:%M").to_string(), "2026-12-25 14:30");
        assert!(session_started("20261225-143000").is_some());
        assert!(session_started("x").is_none());
        assert!(valid_session_name("20261225-143000-importado"));
        for bad in ["../x", "a/b", "a\\b", "", ".", "..", "C:"] {
            assert!(!valid_session_name(bad), "aceitou {bad:?}");
        }
    }
}
