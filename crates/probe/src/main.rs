//! Protótipo de captura e medições (1º entregável da Fase 1).
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use audio::{Bus, Capture, RATE, Track};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let dir = PathBuf::from(flag("--out").unwrap_or_else(|| "gravacao".into()));
    let models = PathBuf::from(flag("--models").unwrap_or_else(|| "models".into()));
    let model = flag("--model").unwrap_or_else(|| stt::DEFAULT_MODEL.into());
    let secs: u64 = flag("--secs").map_or(Ok(30), |s| s.parse())?;
    match args.first().map(String::as_str) {
        Some("devices") => audio::devices()?.iter().for_each(|l| println!("{l}")),
        Some("record") => record(secs, &dir)?,
        Some("transcribe") => transcribe(&dir, &models, &model)?,
        Some("live") => live(secs, &models, &model)?,
        _ => bail!(
            "uso: probe devices\n     probe record     [--secs 30] [--out DIR]\n     probe transcribe [--out DIR] [--model parakeet|whisper-small|whisper-turbo]\n     probe live       [--secs 30] [--model ...]\n     (--models DIR: pasta dos modelos, padrão ./models)"
        ),
    }
    Ok(())
}

fn clock(secs: f64) -> String {
    let s = secs as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn who(track: Track) -> &'static str {
    match track {
        Track::Mic => "Eu",
        Track::System => "Outros",
    }
}

/// Memória do processo em MB. Linux: pico (VmHWM). Windows: uso atual via `tasklist`,
/// que ao fim da transcrição, com o modelo ainda carregado, fica próximo do pico.
fn peak_rss_mb() -> Option<u64> {
    if cfg!(windows) {
        let pid = format!("PID eq {}", std::process::id());
        let out = std::process::Command::new("tasklist").args(["/FI", &pid, "/FO", "CSV", "/NH"]).output().ok()?;
        // "probe.exe","1234","Console","1","123.456 K"
        let line = String::from_utf8_lossy(&out.stdout).into_owned();
        let kb: String = line.trim().rsplit('"').nth(1)?.chars().filter(char::is_ascii_digit).collect();
        return Some(kb.parse::<u64>().ok()? / 1024);
    }
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: u64 = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?.trim().trim_end_matches("kB").trim().parse().ok()?;
    Some(kb / 1024)
}

/// Lote (Fase 1): lê os WAV gravados pelo mesmo estágio que o modo ao vivo usa.
fn transcribe(dir: &Path, models: &Path, model: &str) -> Result<()> {
    let transcriber = stt::Transcriber::new(models, model)?;
    let started = Instant::now();
    let (mut segments, mut meeting_secs) = (Vec::new(), 0f64);
    for track in Track::ALL {
        let chunks: Vec<_> = audio::read_wav(&dir.join(track.file()), track)?.collect();
        meeting_secs = meeting_secs.max(chunks.iter().map(|c| c.samples.len()).sum::<usize>() as f64 / RATE as f64);
        transcriber.run(chunks, |s| segments.push(s))?;
    }
    let took = started.elapsed().as_secs_f64();
    for s in stt::merge(segments) {
        println!("[{}] {:<7}{}", clock(s.start), who(s.track), s.text);
    }
    println!(
        "modelo {model} · reunião de {meeting_secs:.1} s (2 trilhas) transcrita em {took:.1} s · {:.1}× tempo real · pico de RAM {} MB",
        meeting_secs / took,
        peak_rss_mb().map_or("n/d".into(), |m| m.to_string()),
    );
    Ok(())
}

/// Ao vivo (prévia da Fase 2): o mesmo `Transcriber::run`, agora assinando o barramento.
fn live(secs: u64, models: &Path, model: &str) -> Result<()> {
    let transcriber = stt::Transcriber::new(models, model)?;
    let bus = Arc::new(Bus::default());
    let rx = bus.subscribe();
    let cap = Capture::start(bus)?;
    let t0 = Instant::now();
    println!("ouvindo {secs} s (microfone + sistema)...");
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs));
        cap.stop();
    });
    let mut delays = Vec::new();
    transcriber.run(rx, |s| {
        let delay = t0.elapsed().as_secs_f64() - s.end;
        println!("[{}] {:<7}(+{delay:.1} s) {}", clock(s.start), who(s.track), s.text);
        delays.push(delay);
    })?;
    if !delays.is_empty() {
        delays.sort_by(f64::total_cmp);
        println!("atraso fim da fala → texto: mediana {:.1} s · pior {:.1} s · {} trechos", delays[delays.len() / 2], delays[delays.len() - 1], delays.len());
    }
    Ok(())
}

fn record(secs: u64, dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let bus = Arc::new(Bus::default());
    let (rx, out) = (bus.subscribe(), dir.to_owned());
    let writer = std::thread::spawn(move || audio::record_wav(rx, &out));
    let cap = Capture::start(bus)?;
    println!("microfone: {}\nsistema:   {}\ngravando {secs} s...", cap.devices[0], cap.devices[1]);
    std::thread::sleep(Duration::from_secs(secs));
    let errors = cap.errors.clone();
    cap.stop();
    writer.join().unwrap()?;
    for track in Track::ALL {
        let s: Vec<f32> = audio::read_wav(&dir.join(track.file()), track)?.flat_map(|c| c.samples.to_vec()).collect();
        let peak = s.iter().fold(0f32, |m, v| m.max(v.abs()));
        let rms = (s.iter().map(|v| v * v).sum::<f32>() / s.len().max(1) as f32).sqrt();
        println!("{:<11}{:7.2} s  pico {peak:.4}  rms {rms:.5}", track.file(), s.len() as f32 / RATE as f32);
    }
    println!("erros de stream / blocos descartados: {}", errors.load(Relaxed));
    Ok(())
}
