//! Transcrição local: fluxo de `PcmChunk` → VAD → ASR → `Segment`.
//!
//! `Transcriber::run` não sabe se o fluxo vem de arquivo (Fase 1) ou do barramento
//! ao vivo (Fase 2): é o mesmo código nos dois casos.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use audio::{PcmChunk, RATE, Track};
use sha2::{Digest, Sha256};
use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig, OfflineWhisperModelConfig, SileroVadModelConfig,
    VadModelConfig, VoiceActivityDetector,
};

/// Trecho de fala transcrito. Tempos em segundos desde o início da sessão.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub track: Track,
    pub start: f64,
    pub end: f64,
    pub text: String,
}

pub const DEFAULT_MODEL: &str = "parakeet";
const RELEASES: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models";
const VAD: &str = "silero_vad.onnx";
const PARAKEET: &str = "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8";

/// sha256 de cada download, fixado na primeira vez que o arquivo foi conferido.
const PINNED: &[(&str, &str)] = &[
    ("silero_vad.onnx", "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6"),
    ("sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2", "45894326b0394a80b928be7f80dad937e94275acd0ebbd8de356c95f4d539f9d"),
    ("sherpa-onnx-whisper-small.tar.bz2", "486a46afbb7ba798507190ffe02fea2dd726049af212e774537efac6afb210a6"),
    ("sherpa-onnx-whisper-turbo.tar.bz2", "b11acbbcd660b44a8e0df33724feb5aaa709cf65668f2823d59f656312544f22"),
];

/// Confere o nome do modelo sem baixar nada. Use ao salvar a configuração.
pub fn check_model(model: &str) -> Result<()> {
    let pinned = model.strip_prefix("whisper-").is_some_and(|size| {
        let file = format!("sherpa-onnx-whisper-{size}.tar.bz2");
        PINNED.iter().any(|(name, _)| *name == file)
    });
    if model != DEFAULT_MODEL && !pinned {
        bail!("modelo de transcrição desconhecido: {model}. Use parakeet, whisper-small ou whisper-turbo");
    }
    Ok(())
}

/// O modelo e o VAD já estão em `models`? Falso significa que o próximo uso baixa ~640 MB.
pub fn is_ready(models: &Path, model: &str) -> bool {
    let dir = match model.strip_prefix("whisper-") {
        Some(size) => format!("sherpa-onnx-whisper-{size}"),
        None => PARAKEET.into(),
    };
    check_model(model).is_ok() && models.join(dir).exists() && models.join(VAD).exists()
}

/// Baixa o modelo e o VAD que faltarem, sem carregar nada: o app adianta o download antes da primeira gravação.
pub fn prepare(models: &Path, model: &str) -> Result<()> {
    check_model(model)?;
    let dir = match model.strip_prefix("whisper-") {
        Some(size) => format!("sherpa-onnx-whisper-{size}"),
        None => PARAKEET.into(),
    };
    fetch(models, &format!("{dir}.tar.bz2"))?;
    fetch(models, VAD)
}

pub struct Transcriber {
    recognizer: OfflineRecognizer,
    vad: VadModelConfig,
}

impl Transcriber {
    /// `model`: "parakeet" (padrão) ou "whisper-<tamanho>" (ex.: whisper-small, whisper-turbo).
    /// Baixa o que faltar para `models`.
    pub fn new(models: &Path, model: &str) -> Result<Self> {
        check_model(model)?;
        let path = |rel: String| Some(models.join(rel).to_string_lossy().into_owned());
        let mut cfg = OfflineRecognizerConfig::default();
        let m = &mut cfg.model_config;
        // Metade dos threads lógicos ≈ núcleos físicos; mais que isso só disputa cache.
        m.num_threads = (std::thread::available_parallelism().map_or(2, |n| n.get()) / 2).max(1) as i32;
        match model.strip_prefix("whisper-") {
            None if model == DEFAULT_MODEL => {
                fetch(models, &format!("{PARAKEET}.tar.bz2"))?;
                m.transducer = OfflineTransducerModelConfig {
                    encoder: path(format!("{PARAKEET}/encoder.int8.onnx")),
                    decoder: path(format!("{PARAKEET}/decoder.int8.onnx")),
                    joiner: path(format!("{PARAKEET}/joiner.int8.onnx")),
                };
                m.tokens = path(format!("{PARAKEET}/tokens.txt"));
                m.model_type = Some("nemo_transducer".into());
            }
            Some(size) => {
                let dir = format!("sherpa-onnx-whisper-{size}");
                fetch(models, &format!("{dir}.tar.bz2"))?;
                m.whisper = OfflineWhisperModelConfig {
                    encoder: path(format!("{dir}/{size}-encoder.int8.onnx")),
                    decoder: path(format!("{dir}/{size}-decoder.int8.onnx")),
                    language: Some("pt".into()),
                    task: Some("transcribe".into()),
                    ..Default::default()
                };
                m.tokens = path(format!("{dir}/{size}-tokens.txt"));
            }
            None => bail!("modelo desconhecido: {model}"),
        }
        fetch(models, VAD)?;
        let recognizer = OfflineRecognizer::create(&cfg).ok_or_else(|| anyhow!("falha ao carregar o modelo {model}"))?;
        let vad = VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: path(VAD.into()),
                threshold: 0.5,
                min_silence_duration: 0.8,
                min_speech_duration: 0.25,
                window_size: 512,
                // Corte forçado: limita a latência ao vivo e o tamanho de cada decodificação.
                max_speech_duration: 12.0,
            },
            sample_rate: RATE as i32,
            num_threads: 1,
            ..Default::default()
        };
        Ok(Transcriber { recognizer, vad })
    }

    /// Consome o fluxo e chama `on_segment` assim que cada trecho de fala fecha.
    /// As trilhas podem vir intercaladas; cada uma tem seu VAD.
    pub fn run(&self, chunks: impl IntoIterator<Item = PcmChunk>, mut on_segment: impl FnMut(Segment)) -> Result<()> {
        let mut vads: [Option<(VoiceActivityDetector, u64)>; 2] = [None, None];
        // Amostra em que começou a fala dos outros que ainda não fechou.
        let mut talking: Option<u64> = None;
        for chunk in chunks {
            let slot = &mut vads[chunk.track as usize];
            if slot.is_none() {
                let vad = VoiceActivityDetector::create(&self.vad, 60.0).ok_or_else(|| anyhow!("falha ao criar o VAD"))?;
                *slot = Some((vad, chunk.start));
            }
            let (vad, base) = slot.as_ref().unwrap();
            vad.accept_waveform(&chunk.samples);
            if chunk.track == Track::System {
                talking = if vad.detected() { talking.or(Some(chunk.start)) } else { None };
            }
            self.drain(vad, *base, chunk.track, talking, &mut on_segment);
        }
        for (track, slot) in Track::ALL.into_iter().zip(&vads) {
            if let Some((vad, base)) = slot {
                vad.flush();
                self.drain(vad, *base, track, None, &mut on_segment);
            }
        }
        Ok(())
    }

    /// Transcreve o que o VAD fechou. O trecho do microfone que se sobrepõe à fala dos outros ainda aberta (`talking`)
    /// espera na fila: pode ser eco da caixa de som, e só a fala deles, depois de fechada, permite saber (`merge`).
    /// Sem isto o eco aparecia ao vivo como "Eu".
    // ponytail: quem fala por cima dos outros só aparece quando eles pausam (até ~12 s); AEC resolveria.
    fn drain(&self, vad: &VoiceActivityDetector, base: u64, track: Track, talking: Option<u64>, on_segment: &mut impl FnMut(Segment)) {
        while let Some(speech) = vad.front() {
            if track == Track::Mic && talking.is_some_and(|since| base + (speech.start() + speech.n() as i64) as u64 > since) {
                return;
            }
            let stream = self.recognizer.create_stream();
            stream.accept_waveform(RATE as i32, speech.samples());
            self.recognizer.decode(&stream);
            let text = stream.get_result().map(|r| r.text.trim().to_owned()).unwrap_or_default();
            let start = (base + speech.start() as u64) as f64 / RATE as f64;
            if !text.is_empty() {
                on_segment(Segment { track, start, end: start + speech.n() as f64 / RATE as f64, text });
            }
            drop(speech);
            vad.pop();
        }
    }
}

/// Baixa `file` do release do sherpa-onnx para `models`, confere o sha256 e extrai.
// ponytail: usa `curl` e `tar` do sistema (existem no Linux, macOS e Windows 10+);
// trocar por HTTP em processo quando o instalador for para quem não é dev.
fn fetch(models: &Path, file: &str) -> Result<()> {
    // Um download por vez: uma gravação descartada segue baixando, e a seguinte disputaria o mesmo `.part`.
    // Quem espera aqui encontra o modelo pronto logo abaixo.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap();
    if models.join(file.trim_end_matches(".tar.bz2")).exists() {
        return Ok(());
    }
    std::fs::create_dir_all(models)?;
    let tmp = models.join(format!("{file}.part"));
    eprintln!("baixando {file}...");
    sh(Command::new("curl").args(["-sSfL", "-o"]).arg(&tmp).arg(format!("{RELEASES}/{file}")))?;

    let mut hasher = Sha256::new();
    let mut f = std::fs::File::open(&tmp)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    match PINNED.iter().find(|(name, _)| *name == file) {
        Some((_, want)) if *want != got => {
            std::fs::remove_file(&tmp)?;
            bail!("{file}: sha256 {got} não confere com o fixado {want}");
        }
        Some(_) => {}
        None => {
            std::fs::remove_file(&tmp)?;
            bail!("{file}: sem sha256 fixado em PINNED (obtido: {got})");
        }
    }

    if file.ends_with(".tar.bz2") {
        unpack(models, &tmp, file.trim_end_matches(".tar.bz2"))?;
        std::fs::remove_file(&tmp)?;
    } else {
        std::fs::rename(&tmp, models.join(file))?;
    }
    Ok(())
}

/// Extrai numa pasta temporária e só então renomeia: `models/<dir_name>` só existe completo.
fn unpack(models: &Path, archive: &Path, dir_name: &str) -> Result<()> {
    let tmp = models.join(".extraindo");
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp)?;
    }
    std::fs::create_dir_all(&tmp)?;
    sh(Command::new("tar").arg("-xjf").arg(archive).arg("-C").arg(&tmp))?;
    std::fs::rename(tmp.join(dir_name), models.join(dir_name))?;
    std::fs::remove_dir_all(&tmp)?;
    Ok(())
}

fn sh(cmd: &mut Command) -> Result<()> {
    // O app não tem console no Windows: sem isto, o `curl` deixa um terminal aberto o download inteiro.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let status = cmd.status().with_context(|| format!("executando {cmd:?}"))?;
    if !status.success() {
        bail!("{cmd:?} falhou: {status}");
    }
    Ok(())
}

/// Fração das palavras do microfone que também aparecem no sistema para ser eco.
const ECHO_SIMILARITY: f64 = 0.6;
/// Janela de tolerância entre as trilhas, em segundos.
const ECHO_WINDOW: f64 = 2.0;

/// Ordena por tempo e remove do microfone o que é eco da caixa de som
/// (mesmo texto que a trilha do sistema, na mesma janela de tempo).
// ponytail: heurística por texto; o teto é fala simultânea. Trocar por AEC se incomodar.
pub fn merge(mut segments: Vec<Segment>) -> Vec<Segment> {
    let words = |s: &str| -> HashSet<String> {
        s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
    };
    let system: Vec<(f64, f64, HashSet<String>)> =
        segments.iter().filter(|s| s.track == Track::System).map(|s| (s.start, s.end, words(&s.text))).collect();
    segments.retain(|s| {
        if s.track != Track::Mic {
            return true;
        }
        let mine = words(&s.text);
        let heard: HashSet<&String> = system
            .iter()
            .filter(|(start, end, _)| *start < s.end + ECHO_WINDOW && *end > s.start - ECHO_WINDOW)
            .flat_map(|(_, _, w)| w)
            .collect();
        let echoed = mine.iter().filter(|w| heard.contains(w)).count();
        mine.is_empty() || (echoed as f64) < ECHO_SIMILARITY * mine.len() as f64
    });
    segments.sort_by(|a, b| a.start.total_cmp(&b.start));
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(track: Track, start: f64, text: &str) -> Segment {
        Segment { track, start, end: start + 3.0, text: text.into() }
    }

    #[test]
    fn check_model_accepts_only_pinned() {
        for model in ["parakeet", "whisper-small", "whisper-turbo"] {
            assert!(check_model(model).is_ok(), "{model}");
        }
        for model in ["whisper-large", "whisper-x/../y", "", "outro"] {
            assert!(check_model(model).is_err(), "{model}");
        }
    }

    #[test]
    fn unpack_is_atomic() {
        let dir = std::env::temp_dir().join(format!("copilot-stt-unpack-{}", std::process::id()));
        let (source, models) = (dir.join("fonte"), dir.join("models"));
        std::fs::create_dir_all(source.join("modelo-x")).unwrap();
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(source.join("modelo-x/a.txt"), "a").unwrap();
        let archive = dir.join("modelo-x.tar.bz2");
        sh(Command::new("tar").arg("-cjf").arg(&archive).arg("-C").arg(&source).arg("modelo-x")).unwrap();

        unpack(&models, &archive, "modelo-x").unwrap();
        assert!(models.join("modelo-x/a.txt").exists());
        assert!(!models.join(".extraindo").exists());

        let broken = dir.join("outro.tar.bz2");
        std::fs::write(&broken, "isto não é um tar").unwrap();
        assert!(unpack(&models, &broken, "outro").is_err());
        assert!(!models.join("outro").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn merge_drops_echo_and_sorts() {
        let out = merge(vec![
            seg(Track::Mic, 10.4, "a gente move o deploy pra quinta"), // eco da caixa de som
            seg(Track::Mic, 20.0, "eu atualizo o runbook até segunda"), // fala própria
            seg(Track::System, 10.0, "A gente move o deploy pra quinta, então."),
            seg(Track::Mic, 90.0, "a gente move o deploy pra quinta"), // mesmo texto, fora da janela
        ]);
        let got: Vec<(Track, f64)> = out.iter().map(|s| (s.track, s.start)).collect();
        assert_eq!(got, [(Track::System, 10.0), (Track::Mic, 20.0), (Track::Mic, 90.0)]);
    }
}
