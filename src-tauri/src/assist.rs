//! O que o agente pede ao núcleo para configurar o app conversando.
//!
//! Regras desta fronteira:
//! - toda mudança de configuração é mostrada ao usuário e só vale depois do "sim";
//! - toda mudança fica no histórico e pode ser desfeita;
//! - segredos vão do campo seguro direto para o keyring; o agente só vê o nome.

use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use audio::{Bus, Capture, Track};
use serde_json::{Map, Value, json};
use tauri::{AppHandle, Emitter, Manager};

use crate::{Config, Connector, State};

const KEYRING_SERVICE: &str = "copilot-reunioes";
const HISTORY_LIMIT: usize = 20;
/// Tempo máximo esperando o usuário responder a uma confirmação.
const ASK_TIMEOUT: Duration = Duration::from_secs(300);

pub fn handle(app: &AppHandle, method: &str, params: Value) -> Result<Value> {
    match method {
        "config.get" => Ok(json!(*app.state::<State>().cfg.lock().unwrap())),
        "config.propose" => propose(app, params["changes"].as_object().context("faltam as mudanças")?),
        "config.undo" => undo(app),
        "secret.request" => secret(app, params["name"].as_str().unwrap_or_default(), params["label"].as_str().unwrap_or_default()),
        "confirm" => confirm_tool(app, params["tool"].as_str().unwrap_or_default(), params["detail"].as_str().unwrap_or_default()),
        "capture.test" => capture_test(app, params["what"].as_str().unwrap_or_default()),
        "connectors.list" => connectors(app),
        other => bail!("método desconhecido: {other}"),
    }
}

// ---------- perguntas ao usuário ----------

/// Mostra uma pergunta na janela principal e espera a resposta.
/// Confirmação devolve `true`/`false` (ou "always"); campo seguro devolve o texto ou `false`.
fn ask(app: &AppHandle, mut payload: Value) -> Result<Value> {
    // Só para o autoteste, que não tem quem clique. Não existe no build de release:
    // lá nenhuma variável de ambiente dispensa a confirmação do usuário.
    if cfg!(debug_assertions) && std::env::var("COPILOT_SELFTEST_AUTOCONFIRM").is_ok() {
        return Ok(if payload["kind"] == "secret" { json!("segredo-de-teste") } else { json!(true) });
    }
    let st = app.state::<State>();
    let id = st.next_ask.fetch_add(1, Relaxed);
    payload["id"] = json!(id);
    let (tx, rx) = mpsc::channel();
    st.asks.lock().unwrap().insert(id, (payload.clone(), tx));
    crate::show_window(app);
    let _ = app.emit("ask", payload); // janela recém-criada busca as pendentes em `asks_pending`
    if let Ok(answer) = rx.recv_timeout(ASK_TIMEOUT) {
        return Ok(answer);
    }
    st.asks.lock().unwrap().remove(&id);
    // A resposta pode ter chegado entre o estouro e a remoção: `reply` já a deu como aceita.
    Ok(rx.try_recv().unwrap_or_else(|_| {
        let _ = app.emit("ask-expired", json!({ "id": id }));
        Value::Bool(false) // sem resposta = não
    }))
}

pub fn pending(app: &AppHandle) -> Vec<Value> {
    app.state::<State>().asks.lock().unwrap().values().map(|(payload, _)| payload.clone()).collect()
}

/// Entrega a resposta do usuário. `false` se a pergunta já não existe (expirou ou foi respondida).
pub fn reply(app: &AppHandle, id: u64, value: Value) -> bool {
    // O envio acontece com a trava na mão: quem remove a pergunta depois encontra a resposta no canal.
    let st = app.state::<State>();
    let mut asks = st.asks.lock().unwrap();
    asks.remove(&id).is_some_and(|(_, tx)| tx.send(value).is_ok())
}

// ---------- configuração com confirmação e desfazer ----------

fn show(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(on) => if *on { "ligado" } else { "desligado" }.into(),
        other => other.to_string(),
    }
}

/// Nome do campo como aparece na tela de Ajustes; campo sem rótulo mostra a própria chave.
fn label(key: &str) -> &str {
    match key {
        "notes_dir" => "Pasta das notas",
        "oldest_first" => "Reuniões mais antigas primeiro",
        "glossary" => "Glossário",
        "model_quality" => "Modelo das notas e do chat",
        "model_live" => "Modelo das ações ao vivo",
        "stt_model" => "Modelo de transcrição",
        "audio_retention_days" => "Apagar o áudio bruto depois de (dias)",
        "live_transcription" => "Transcrever durante a reunião",
        "panel_hidden_from_share" => "Esconder o painel do compartilhamento de tela",
        "screen_context" => "Usar a tela como contexto",
        "screen_interval_secs" => "Intervalo entre capturas de tela (segundos)",
        "hotkey_record" => "Atalho para gravar e parar",
        "hotkey_suggest" => "Atalho de Sugerir resposta",
        "hotkey_explain" => "Atalho de Explicar tela",
        "connectors" => "Conectores",
        "claude_connectors" => "Usar os conectores do Claude Code",
        "trusted_tools" => "Ferramentas sempre permitidas",
        "onboarded" => "Configuração inicial concluída",
        other => other,
    }
}

/// O que o usuário autoriza ao aceitar o conector: comando ou endereço inteiros, e só os
/// nomes das variáveis que recebem segredo.
fn describe(c: &Connector) -> String {
    let command = || std::iter::once(&c.command).chain(&c.args).map(String::as_str).collect::<Vec<_>>().join(" ");
    let target = match c.kind.as_str() {
        "claude-code" => String::new(),
        "stdio" => format!(": {}", command()),
        "http" => format!(": {}", c.url),
        _ => format!(": {} {}", command(), c.url), // tipo desconhecido: mostra tudo
    };
    let mut secrets: Vec<&str> = c.env.keys().chain(c.headers.keys()).map(String::as_str).collect();
    secrets.sort_unstable();
    let secrets = if secrets.is_empty() { String::new() } else { format!(" · segredos: {}", secrets.join(", ")) };
    format!("\"{}\" ({}){target}{secrets}", c.name, c.kind)
}

fn diff_connectors(old: &[Connector], new: &[Connector]) -> Vec<String> {
    let mut lines = Vec::new();
    for c in new.iter().filter(|c| !old.iter().any(|o| json!(o) == json!(c))) {
        lines.push(if old.iter().any(|o| o.name == c.name) { format!("conector alterado \"{}\": {}", c.name, describe(c)) } else { format!("conector novo {}", describe(c)) });
    }
    lines.extend(old.iter().filter(|o| !new.iter().any(|c| c.name == o.name)).map(|o| format!("conector removido \"{}\"", o.name)));
    lines
}

fn diff_list(old: &[String], new: &[String]) -> Vec<String> {
    let added = new.iter().filter(|t| !old.contains(t)).map(|t| format!("+ {t}"));
    added.chain(old.iter().filter(|t| !new.contains(t)).map(|t| format!("− {t}"))).collect()
}

/// Uma linha por mudança, para o usuário conferir antes de aceitar.
fn diff(old: &Config, new: &Config) -> Vec<String> {
    let (before, after) = (json!(old), json!(new));
    let mut lines = Vec::new();
    for (k, v) in before.as_object().into_iter().flatten().filter(|(k, v)| after[k.as_str()] != **v) {
        let name = label(k);
        let changes = match k.as_str() {
            "connectors" => diff_connectors(&old.connectors, &new.connectors),
            "glossary" => diff_list(&old.glossary, &new.glossary),
            "trusted_tools" => diff_list(&old.trusted_tools, &new.trusted_tools),
            _ => {
                lines.push(format!("{name}: {} → {}", show(v), show(&after[k.as_str()])));
                continue;
            }
        };
        if changes.is_empty() {
            lines.push(format!("{name}: só a ordem ou repetições mudam"));
        } else if k == "connectors" {
            lines.extend(changes);
        } else {
            lines.push(format!("{name}: {}", changes.join(", ")));
        }
    }
    lines
}

fn history(st: &State) -> Vec<Config> {
    std::fs::read_to_string(&st.history_file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Confirma com o usuário, guarda o estado anterior e aplica.
/// `build` monta a configuração nova duas vezes: para o diálogo e, depois do "sim", sobre a
/// configuração daquele momento, para não reverter o que o usuário mudou enquanto decidia.
fn change(app: &AppHandle, title: &str, build: &dyn Fn(&Config) -> Result<Config>, undoing: bool) -> Result<Value> {
    let st = app.state::<State>();
    let old = st.cfg.lock().unwrap().clone();
    let shown = build(&old)?;
    let lines = diff(&old, &shown);
    if lines.is_empty() {
        return Ok(json!({ "applied": false, "message": "nada a mudar: a configuração já está assim" }));
    }
    if ask(app, json!({ "kind": "confirm", "title": title, "lines": lines }))? != true {
        return Ok(json!({ "applied": false, "message": "o usuário não confirmou" }));
    }
    let current = st.cfg.lock().unwrap().clone();
    let new = build(&current)?;
    let mut past = history(&st);
    if undoing {
        past.pop();
    } else {
        past.push(current);
        let excess = past.len().saturating_sub(HISTORY_LIMIT);
        past.drain(..excess);
    }
    let problems = crate::apply_config(app, new)?;
    std::fs::write(&st.history_file, serde_json::to_string(&past)?)?;
    Ok(json!({ "applied": true, "changed": lines, "problems": problems, "can_undo": !past.is_empty() }))
}

/// Limites do que o agente pode propor, além da confirmação do usuário.
fn guard(old: &Config, new: &mut Config) -> Result<()> {
    for (i, Connector { name, .. }) in new.connectors.iter().enumerate() {
        let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') && !name.contains("__");
        // `app` e `memoria` são os servidores internos do agente: um conector homônimo os substituiria.
        if !valid || name == "app" || name == "memoria" {
            bail!("nome de conector inválido: {name}");
        }
        if new.connectors[..i].iter().any(|c| c.name == *name) {
            bail!("nome de conector repetido: {name}");
        }
    }
    if new.trusted_tools.iter().any(|t| !old.trusted_tools.contains(t)) {
        bail!("ferramentas confiáveis só entram pelo botão \"Sempre permitir\" do diálogo de confirmação");
    }
    // A confiança era no conector como estava: se ele saiu, mudou ou acabou de chegar (e pode ser
    // homônimo de um já removido), ela cai.
    let same = |a: &Connector, b: &Connector| a.name == b.name && a.kind == b.kind && a.command == b.command && a.args == b.args && a.url == b.url;
    let gone = old.connectors.iter().filter(|o| !new.connectors.iter().any(|n| same(o, n)));
    let arrived = new.connectors.iter().filter(|n| !old.connectors.iter().any(|o| same(o, n)));
    let prefixes: Vec<String> = gone.chain(arrived).map(|c| format!("mcp__{}__", c.name)).collect();
    new.trusted_tools.retain(|t| !prefixes.iter().any(|p| t.starts_with(p)));
    Ok(())
}

fn propose(app: &AppHandle, changes: &Map<String, Value>) -> Result<Value> {
    let build = |cfg: &Config| -> Result<Config> {
        let mut next = json!(cfg);
        for (key, value) in changes {
            if next.get(key).is_none() {
                bail!("campo de configuração desconhecido: {key}");
            }
            next[key] = value.clone();
        }
        // Desserializar valida os tipos: valor malformado não chega a virar configuração.
        let mut next: Config = serde_json::from_value(next).context("valor inválido para a configuração")?;
        guard(cfg, &mut next)?;
        Ok(next)
    };
    change(app, "O Copiloto quer alterar a configuração", &build, false)
}

fn undo(app: &AppHandle) -> Result<Value> {
    let Some(previous) = history(&app.state::<State>()).pop() else {
        return Ok(json!({ "applied": false, "message": "não há mudança para desfazer" }));
    };
    // ponytail: o desfazer restaura a foto inteira; o que mudou depois dela também volta atrás.
    change(app, "Desfazer a última mudança de configuração", &|_| Ok(previous.clone()), true)
}

// ---------- segredos ----------

fn secret_name(name: &str) -> Result<&str> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        bail!("nome de segredo inválido: use letras, números, - e _");
    }
    Ok(name)
}

/// Abre o campo seguro. O valor vai direto para o keyring e nunca volta ao agente.
fn secret(app: &AppHandle, name: &str, label: &str) -> Result<Value> {
    let name = secret_name(name)?;
    let Value::String(value) = ask(app, json!({ "kind": "secret", "title": label, "lines": [format!("Será guardado no cofre do sistema como \"{name}\".")] }))? else {
        return Ok(json!({ "stored": false, "message": "o usuário cancelou" }));
    };
    if value.is_empty() {
        return Ok(json!({ "stored": false, "message": "valor vazio" }));
    }
    keyring::Entry::new(KEYRING_SERVICE, name)?.set_password(&value).context("gravando no cofre do sistema")?;
    // Os conectores abertos ainda usam o valor antigo: o agente recarrega com o novo.
    let st = app.state::<State>();
    if st.sidecar.running() {
        let sidecar = st.sidecar.clone();
        std::thread::spawn(move || {
            let _ = sidecar.call("chat.refresh", json!({}));
        });
    }
    Ok(json!({ "stored": true, "name": name }))
}

fn read_secret(name: &str) -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, secret_name(name).ok()?).ok()?.get_password().ok()
}

pub fn forget_secret(name: &str) -> Result<()> {
    Ok(keyring::Entry::new(KEYRING_SERVICE, secret_name(name)?)?.delete_credential()?)
}

/// Conectores com os segredos já resolvidos, para o sidecar montar os servidores MCP.
/// Isto vai para o processo do sidecar, não para o modelo.
fn connectors(app: &AppHandle) -> Result<Value> {
    let cfg = app.state::<State>().cfg.lock().unwrap().clone();
    let resolved: Vec<Value> = cfg
        .connectors
        .iter()
        .map(|c| {
            let mut missing = Vec::new();
            let mut fill = |refs: &HashMap<String, String>| -> HashMap<String, String> {
                refs.iter()
                    .filter_map(|(key, name)| read_secret(name).map(|v| (key.clone(), v)).or_else(|| {
                        missing.push(name.clone());
                        None
                    }))
                    .collect()
            };
            let (env, headers) = (fill(&c.env), fill(&c.headers));
            json!({ "name": c.name, "kind": c.kind, "command": c.command, "args": c.args, "url": c.url, "env": env, "headers": headers, "missing_secrets": missing })
        })
        .collect();
    Ok(json!({ "connectors": resolved, "claude_connectors": cfg.claude_connectors }))
}

// ---------- confirmação de ferramenta externa ----------

/// Linhas do diálogo: conector e ação quando o id tem a forma `mcp__<conector>__<ação>`.
fn tool_lines(tool: &str, detail: &str) -> Vec<String> {
    // O nome do conector nunca tem `__` (veja `guard`): o primeiro `__` separa a ação.
    match tool.strip_prefix("mcp__").and_then(|rest| rest.split_once("__")).filter(|(server, action)| !server.is_empty() && !action.is_empty()) {
        Some((server, action)) => vec![format!("Conector: {server}"), format!("Ação: {action}"), detail.to_owned()],
        None => vec![format!("Ferramenta: {tool}"), detail.to_owned()],
    }
}

/// Pergunta antes de o agente usar uma ferramenta de conector que pode escrever fora do app.
fn confirm_tool(app: &AppHandle, tool: &str, detail: &str) -> Result<Value> {
    let st = app.state::<State>();
    if st.cfg.lock().unwrap().trusted_tools.iter().any(|t| t == tool) {
        return Ok(json!({ "allowed": true }));
    }
    let answer = ask(app, json!({ "kind": "confirm", "title": "O Copiloto quer usar uma ferramenta externa", "lines": tool_lines(tool, detail), "allow_always": true }))?;
    if answer == "always" {
        let mut cfg = st.cfg.lock().unwrap().clone();
        cfg.trusted_tools.push(tool.to_owned());
        crate::apply_config(app, cfg)?;
    }
    Ok(json!({ "allowed": answer == true || answer == "always" }))
}

// ---------- teste de captura (primeiro uso) ----------

fn capture_test(app: &AppHandle, what: &str) -> Result<Value> {
    if what == "screen" {
        let shot = app.state::<State>().data.join("teste-de-captura.png");
        let _ = std::fs::remove_file(&shot);
        crate::screen::capture_region(&shot)?;
        let bytes = std::fs::metadata(&shot)?.len();
        std::fs::remove_file(&shot)?;
        return Ok(json!({ "ok": bytes > 0, "bytes": bytes }));
    }
    if app.state::<State>().session.lock().unwrap().is_some() {
        bail!("há uma gravação em andamento; o teste de áudio fica para depois");
    }
    // Três segundos das duas trilhas, sem gravar em disco: só os níveis.
    let bus = std::sync::Arc::new(Bus::default());
    let rx = bus.subscribe();
    let capture = Capture::start(bus)?;
    let devices = capture.devices.clone();
    let (mut peak, until) = ([0f32; 2], Instant::now() + Duration::from_secs(3));
    while let Ok(chunk) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        let level = chunk.samples.iter().fold(0f32, |m, s| m.max(s.abs()));
        peak[chunk.track as usize] = peak[chunk.track as usize].max(level);
    }
    capture.stop();
    let report = |track: Track| json!({ "device": devices[track as usize], "peak": peak[track as usize], "heard_something": peak[track as usize] > 0.01 });
    Ok(json!({ "microphone": report(Track::Mic), "system_audio": report(Track::System), "seconds": 3 }))
}

// ---------- lembretes de prazo ----------

/// Quantas tarefas e pendências abertas vencem até hoje (inclui atrasadas).
pub fn due_count(app: &AppHandle, today: &str) -> Result<usize> {
    let filter = serde_json::from_value(json!({ "due_to": today, "limit": 10_000 }))?;
    let rows = app.state::<State>().store.lock().unwrap().items(&filter)?;
    Ok(rows.iter().filter(|r| r.item.due.is_some()).count())
}

pub fn remind(app: &AppHandle, today: &str) -> Result<()> {
    use tauri_plugin_notification::NotificationExt;
    let count = due_count(app, today)?;
    if count == 0 {
        return Ok(());
    }
    let body = if count == 1 { "1 item vence hoje ou está atrasado.".to_owned() } else { format!("{count} itens vencem hoje ou estão atrasados.") };
    app.notification().builder().title("Copilot — prazos").body(body).show().map_err(|e| anyhow!("notificação: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stdio(name: &str, command: &str, args: &[&str]) -> Connector {
        Connector { name: name.into(), kind: "stdio".into(), command: command.into(), args: args.iter().map(|a| a.to_string()).collect(), ..Default::default() }
    }

    fn with(connectors: Vec<Connector>, trusted: &[&str]) -> Config {
        Config { connectors, trusted_tools: trusted.iter().map(|t| t.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn diff_lists_show_additions_and_removals() {
        let old = Config { glossary: vec!["fica".into(), "sai".into()], ..Default::default() };
        let new = Config { glossary: vec!["fica".into(), "novo1".into(), "novo2".into()], ..Default::default() };
        assert_eq!(diff(&old, &new), ["Glossário: + novo1, + novo2, − sai"]);
        let reordered = Config { glossary: vec!["sai".into(), "fica".into()], ..Default::default() };
        assert_eq!(diff(&old, &reordered), ["Glossário: só a ordem ou repetições mudam"], "mudança só de ordem também aparece");
        assert!(diff(&old, &old).is_empty());
    }

    #[test]
    fn diff_uses_settings_labels() {
        let old = Config { notes_dir: "/a".into(), ..Default::default() };
        let new = Config { notes_dir: "/b".into(), screen_context: true, live_transcription: false, audio_retention_days: 30, ..Default::default() };
        let mut lines = diff(&old, &new);
        lines.sort();
        assert_eq!(lines, ["Apagar o áudio bruto depois de (dias): 7 → 30", "Pasta das notas: /a → /b", "Transcrever durante a reunião: ligado → desligado", "Usar a tela como contexto: desligado → ligado"]);
        // Campo novo na configuração tem que ganhar rótulo; chave desconhecida aparece como veio.
        for key in json!(Config::default()).as_object().unwrap().keys() {
            assert_ne!(label(key), key, "falta o rótulo de {key}");
        }
        assert_eq!(label("campo_novo"), "campo_novo");
    }

    #[test]
    fn tool_lines_split_connector_and_action() {
        assert_eq!(tool_lines("mcp__jira__create_ticket", "Criar PROJ-1"), ["Conector: jira", "Ação: create_ticket", "Criar PROJ-1"]);
        assert_eq!(tool_lines("mcp__azure-devops_1__wit__update", "x"), ["Conector: azure-devops_1", "Ação: wit__update", "x"]);
        for raw in ["Bash", "mcp__solto", "mcp____x"] {
            assert_eq!(tool_lines(raw, "x"), [format!("Ferramenta: {raw}"), "x".into()]);
        }
    }

    #[test]
    fn diff_connectors_show_full_command() {
        let mut c = stdio("jira", "bunx", &["servidor", "--flag"]);
        c.env.insert("TOKEN".into(), "nome-no-cofre".into());
        let (none, one) = (with(vec![], &[]), with(vec![c], &[]));
        assert_eq!(diff(&none, &one), ["conector novo \"jira\" (stdio): bunx servidor --flag · segredos: TOKEN"]);
        assert_eq!(diff(&one, &none), ["conector removido \"jira\""]);
        let changed = diff(&one, &with(vec![stdio("jira", "outro", &["--x"])], &[]));
        assert_eq!(changed.len(), 1);
        assert!(changed[0].starts_with("conector alterado \"jira\":") && changed[0].contains("outro --x"), "{changed:?}");
    }

    #[test]
    fn guard_rejects_reserved_and_malformed_names() {
        let old = Config::default();
        for name in ["app", "memoria", "a__b", "", "com espaço"] {
            assert!(guard(&old, &mut with(vec![stdio(name, "x", &[])], &[])).is_err(), "{name:?}");
        }
        assert!(guard(&old, &mut with(vec![stdio("azure-devops_1", "x", &[])], &[])).is_ok());
        assert!(guard(&old, &mut with(vec![stdio("jira", "x", &[]), stdio("jira", "y", &[])], &[])).is_err(), "repetido");
    }

    #[test]
    fn guard_rejects_new_trusted_tools_but_allows_removal() {
        let old = with(vec![], &["mcp__a__x", "mcp__a__y"]);
        assert!(guard(&old, &mut with(vec![], &["mcp__a__x", "mcp__a__z"])).is_err());
        let mut fewer = with(vec![], &["mcp__a__x"]);
        guard(&old, &mut fewer).unwrap();
        assert_eq!(fewer.trusted_tools, ["mcp__a__x"]);
    }

    #[test]
    fn guard_prunes_trusted_tools_of_changed_connector() {
        let trusted = ["mcp__muda__x", "mcp__some__x", "mcp__fica__x"];
        let old = with(vec![stdio("muda", "a", &[]), stdio("some", "a", &[]), stdio("fica", "a", &[])], &trusted);
        let mut new = with(vec![stdio("muda", "b", &[]), stdio("fica", "a", &[])], &trusted);
        guard(&old, &mut new).unwrap();
        assert_eq!(new.trusted_tools, ["mcp__fica__x"]);
    }

    #[test]
    fn guard_prunes_leftover_trust_of_new_connector() {
        let old = with(vec![], &["mcp__volta__x"]);
        let mut new = with(vec![stdio("volta", "a", &[])], &["mcp__volta__x"]);
        guard(&old, &mut new).unwrap();
        assert!(new.trusted_tools.is_empty());
    }
}
