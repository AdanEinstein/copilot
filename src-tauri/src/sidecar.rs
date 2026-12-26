//! Cliente JSON Lines do sidecar do agente (processo sob demanda).
//!
//! O sidecar só existe enquanto é usado: sobe na primeira chamada e é encerrado
//! depois de `IDLE` sem uso, para o app em repouso ser só o núcleo Rust.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

const PROTOCOL: u64 = 1;
const IDLE: Duration = Duration::from_secs(300);

type Reply = Result<Value, String>;
type Pending = Arc<Mutex<HashMap<u64, mpsc::Sender<Reply>>>>;
/// Atende o que o sidecar pede (`store.*`) ou avisa (`chat.delta`).
pub type Handler = Arc<dyn Fn(&str, Value) -> Result<Value> + Send + Sync>;

struct Proc {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    pending: Pending,
}

pub struct Sidecar {
    proc: Mutex<Option<Proc>>,
    next_id: AtomicU64,
    last_used: Mutex<Instant>,
    handler: Handler,
    /// Ligado durante a gravação: o agente pré-aquecido não pode ser encerrado por ociosidade.
    pub keep_alive: AtomicBool,
}

impl Sidecar {
    pub fn new(handler: Handler) -> Arc<Self> {
        let sidecar = Arc::new(Sidecar {
            proc: Mutex::new(None),
            next_id: AtomicU64::new(1),
            last_used: Mutex::new(Instant::now()),
            handler,
            keep_alive: AtomicBool::new(false),
        });
        let weak = Arc::downgrade(&sidecar);
        std::thread::spawn(move || {
            while let Some(s) = weak.upgrade() {
                s.reap_if_idle();
                drop(s);
                std::thread::sleep(Duration::from_secs(30));
            }
        });
        sidecar
    }

    /// Chamada bloqueante. Sobe o sidecar se ele não estiver rodando.
    pub fn call(&self, method: &str, params: Value) -> Result<Value> {
        let (id, rx, pending) = {
            let mut proc = self.proc.lock().unwrap();
            if proc.as_mut().is_none_or(|p| p.child.try_wait().ok().flatten().is_some()) {
                *proc = Some(self.spawn()?);
            }
            let proc = proc.as_ref().unwrap();
            let (id, rx) = self.request(proc, method, params)?;
            (id, rx, proc.pending.clone())
        };
        let reply = match rx.recv_timeout(timeout_for(method)) {
            Ok(reply) => reply,
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("o agente encerrou durante `{method}`"),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                pending.lock().unwrap().remove(&id);
                // Com a trava de `proc` na mão nenhum pedido novo entra em `pending` até a decisão.
                let mut proc = self.proc.lock().unwrap();
                let same_process = proc.as_ref().is_some_and(|p| Arc::ptr_eq(&p.pending, &pending));
                let still_pending = pending.lock().unwrap().len();
                if should_kill(still_pending, same_process) {
                    kill(proc.take());
                    bail!("o agente não respondeu a tempo (`{method}`) e foi reiniciado");
                }
                bail!("o agente não respondeu a tempo (`{method}`)");
            }
        };
        *self.last_used.lock().unwrap() = Instant::now();
        reply.map_err(|e| anyhow!(e))
    }

    fn request(&self, proc: &Proc, method: &str, params: Value) -> Result<(u64, mpsc::Receiver<Reply>)> {
        let id = self.next_id.fetch_add(1, Relaxed);
        let (tx, rx) = mpsc::channel();
        proc.pending.lock().unwrap().insert(id, tx);
        *self.last_used.lock().unwrap() = Instant::now();
        writeln!(proc.stdin.lock().unwrap(), "{}", json!({ "id": id, "method": method, "params": params })).context("escrevendo no agente")?;
        Ok((id, rx))
    }

    fn spawn(&self) -> Result<Proc> {
        // Instalado não há terminal: o diagnóstico do agente vai para o registro do app.
        let log = crate::log_path().filter(|_| !cfg!(debug_assertions)).and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok());
        let stderr = log.map_or_else(Stdio::inherit, Stdio::from);
        let mut child = command().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(stderr).spawn().context("iniciando o agente (sidecar)")?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().unwrap()));
        let stdout = child.stdout.take().unwrap();
        let pending: Pending = Arc::default();

        let (handler, replies, waiting) = (self.handler.clone(), stdin.clone(), pending.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                    eprintln!("agente: linha fora do protocolo ignorada");
                    continue;
                };
                match msg.get("method").and_then(Value::as_str) {
                    None => {
                        let Some(tx) = msg["id"].as_u64().and_then(|id| waiting.lock().unwrap().remove(&id)) else { continue };
                        let _ = tx.send(match msg.get("error") {
                            Some(e) => Err(e["message"].as_str().unwrap_or("erro do agente").to_string()),
                            None => Ok(msg["result"].clone()),
                        });
                    }
                    Some(method) => {
                        let params = msg["params"].clone();
                        // Avisos (streaming) são tratados em ordem, aqui mesmo.
                        let Some(id) = msg.get("id").filter(|v| !v.is_null()).cloned() else {
                            let _ = handler(method, params);
                            continue;
                        };
                        // Pedidos podem esperar o usuário (confirmação, campo de segredo):
                        // cada um em sua thread, para não travar o resto do protocolo.
                        let (handler, replies, method) = (handler.clone(), replies.clone(), method.to_owned());
                        std::thread::spawn(move || {
                            let reply = match handler(&method, params) {
                                Ok(v) => json!({ "id": id, "result": v }),
                                Err(e) => json!({ "id": id, "error": { "message": format!("{e:#}") } }),
                            };
                            let _ = writeln!(replies.lock().unwrap(), "{reply}");
                        });
                    }
                }
            }
            waiting.lock().unwrap().clear(); // quem esperava resposta recebe erro em vez de travar
        });

        let proc = Proc { child, stdin, pending };
        let hello = self.request(&proc, "hello", json!({ "protocol": PROTOCOL })).and_then(|(_, rx)| {
            rx.recv_timeout(timeout_for("hello")).map_err(|_| anyhow!("o agente não respondeu ao iniciar"))?.map_err(|e| anyhow!(e))
        });
        if let Err(e) = hello {
            kill(Some(proc)); // sem isto o processo ficaria órfão
            return Err(e);
        }
        Ok(proc)
    }

    pub fn running(&self) -> bool {
        self.proc.lock().unwrap().as_mut().is_some_and(|p| p.child.try_wait().ok().flatten().is_none())
    }

    fn reap_if_idle(&self) {
        let mut proc = self.proc.lock().unwrap();
        let idle = !self.keep_alive.load(Relaxed) && self.last_used.lock().unwrap().elapsed() > IDLE;
        if idle && proc.as_ref().is_some_and(|p| p.pending.lock().unwrap().is_empty()) {
            kill(proc.take());
        }
    }

    pub fn kill(&self) {
        kill(self.proc.lock().unwrap().take());
    }
}

/// Quanto esperar pela resposta de cada método antes de dar o agente por travado.
fn timeout_for(method: &str) -> Duration {
    Duration::from_secs(match method {
        "hello" => 30,
        "extract" => 600,
        "chat.send" => 900, // um turno pode esperar o usuário em um diálogo de até 300 s
        "screen.describe" => 90,
        _ => 120, // inclui os `live.*`
    })
}

/// Depois de um estouro de prazo, encerra o agente (a próxima chamada sobe outro) só se ninguém
/// mais espera resposta dele, para um método menor não derrubar uma extração ou conversa em
/// andamento, e só se ele ainda é o processo que recebeu o pedido.
fn should_kill(still_pending: usize, same_process: bool) -> bool {
    still_pending == 0 && same_process
}

fn kill(proc: Option<Proc>) {
    if let Some(mut p) = proc {
        let _ = p.child.kill();
        let _ = p.child.wait();
    }
}

/// Instalado: o executável `copilot-agent` ao lado do app. Em desenvolvimento: `bun` no fonte.
fn command() -> Command {
    let name = if cfg!(windows) { "copilot-agent.exe" } else { "copilot-agent" };
    let bundled = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(name)));
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = match bundled.filter(|p| p.exists()) {
        Some(path) => Command::new(path),
        None => {
            let mut bun = Command::new("bun");
            bun.arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../sidecar/src/main.ts"));
            bun
        }
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: sem janela de console piscando
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_for_known_methods() {
        for (method, secs) in [("hello", 30), ("extract", 600), ("chat.send", 900), ("screen.describe", 90), ("live.suggest", 120), ("chat.refresh", 120)] {
            assert_eq!(timeout_for(method), Duration::from_secs(secs), "{method}");
        }
    }

    #[test]
    fn timeout_kills_only_an_idle_and_current_process() {
        assert!(should_kill(0, true));
        assert!(!should_kill(1, true), "outro pedido ainda espera resposta");
        assert!(!should_kill(0, false), "outra chamada já subiu um processo novo");
        assert!(!should_kill(1, false));
    }
}
