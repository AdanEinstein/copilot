//! Captura de microfone + áudio do sistema → 16 kHz mono → barramento com assinantes.
//!
//! O barramento é o ponto de extensão da Fase 2: transcrição ao vivo é só mais um
//! `Bus::subscribe()`, a captura não muda.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};

pub const RATE: u32 = 16_000;
/// Atraso tolerado entre relógio e amostras antes de preencher silêncio.
const SLACK: u64 = RATE as u64 / 4;
/// Amostras silenciadas no início de cada trilha. Ajuste se o estalo do seu microfone durar mais.
const WARMUP: u64 = RATE as u64 / 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Track {
    Mic,
    System,
}

impl Track {
    pub const ALL: [Track; 2] = [Track::Mic, Track::System];
    pub fn file(self) -> &'static str {
        match self {
            Track::Mic => "mic.wav",
            Track::System => "system.wav",
        }
    }
}

/// Bloco de áudio 16 kHz mono. `start` é o índice absoluto da primeira amostra
/// desde o início da sessão: é dele que saem todos os timestamps.
#[derive(Clone)]
pub struct PcmChunk {
    pub track: Track,
    pub start: u64,
    pub samples: Arc<[f32]>,
}

#[derive(Default)]
pub struct Bus(Mutex<Vec<mpsc::Sender<PcmChunk>>>);

impl Bus {
    pub fn subscribe(&self) -> mpsc::Receiver<PcmChunk> {
        let (tx, rx) = mpsc::channel();
        self.0.lock().unwrap().push(tx);
        rx
    }
    fn publish(&self, chunk: PcmChunk) {
        self.0.lock().unwrap().retain(|s| s.send(chunk.clone()).is_ok());
    }
    fn close(&self) {
        self.0.lock().unwrap().clear();
    }
}

pub struct Capture {
    streams: Vec<cpal::Stream>,
    workers: Vec<JoinHandle<()>>,
    bus: Arc<Bus>,
    paused: Arc<AtomicBool>,
    /// Erros de stream + blocos descartados por fila cheia.
    pub errors: Arc<AtomicU64>,
    /// Erros que o dispositivo reportou (ex.: desconectado). Não conta blocos descartados.
    pub stream_errors: Arc<AtomicU64>,
    /// Descrição dos dispositivos abertos, na ordem de `Track::ALL`.
    pub devices: [String; 2],
}

impl Capture {
    /// Abre microfone e loopback do sistema. Assine o `bus` antes de chamar.
    pub fn start(bus: Arc<Bus>) -> Result<Self> {
        let host = host();
        let mic = host.default_input_device().ok_or_else(|| anyhow!("nenhum microfone padrão"))?;
        let sys = loopback_device(&host).ok_or_else(|| anyhow!("nenhum dispositivo de saída para loopback"))?;
        let (paused, errors) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let t0 = Instant::now();
        let mut cap = Capture {
            streams: vec![],
            workers: vec![],
            bus,
            paused,
            errors,
            stream_errors: Arc::new(AtomicU64::new(0)),
            devices: [describe(&mic), describe(&sys)],
        };
        for (dev, track) in [(mic, Track::Mic), (sys, Track::System)] {
            let (stream, worker) = open(&dev, track, &cap, t0).with_context(|| format!("abrindo {track:?}"))?;
            cap.streams.push(stream);
            cap.workers.push(worker);
        }
        Ok(cap)
    }

    /// Pausado: o áudio é descartado e o relógio da sessão para.
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Relaxed);
    }

    /// Para a captura e fecha o barramento (os assinantes veem o fim do canal).
    pub fn stop(mut self) {
        self.streams.clear();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
        self.bus.close();
    }
}

fn host() -> cpal::Host {
    #[cfg(target_os = "linux")]
    if let Ok(h) = cpal::host_from_id(cpal::HostId::PipeWire) {
        return h;
    }
    cpal::default_host()
}

/// Dispositivo cujo `build_input_stream` captura o que está tocando.
/// PipeWire: `sink_default` segue o sink padrão. WASAPI/CoreAudio: a saída padrão em modo loopback.
fn loopback_device(host: &cpal::Host) -> Option<cpal::Device> {
    host.devices()
        .ok()
        .and_then(|mut ds| ds.find(|d| d.id().is_ok_and(|id| id.id() == "sink_default")))
        .or_else(|| host.default_output_device())
}

fn describe(dev: &cpal::Device) -> String {
    let name = dev.description().map(|d| d.name().to_owned()).unwrap_or_default();
    let id = dev.id().map(|i| i.to_string()).unwrap_or_default();
    format!("{name} [{id}]")
}

/// Lista dispositivos do host em uso (diagnóstico).
pub fn devices() -> Result<Vec<String>> {
    let host = host();
    let mut out = vec![format!("host: {:?}", host.id())];
    for d in host.devices()? {
        let dir = d.description().map(|x| format!("{:?}", x.direction())).unwrap_or_default();
        out.push(format!("{dir:>7}  {}", describe(&d)));
    }
    out.push(format!("microfone padrão: {}", host.default_input_device().as_ref().map(describe).unwrap_or_default()));
    out.push(format!("loopback: {}", loopback_device(&host).as_ref().map(describe).unwrap_or_default()));
    Ok(out)
}

fn open(dev: &cpal::Device, track: Track, cap: &Capture, t0: Instant) -> Result<(cpal::Stream, JoinHandle<()>)> {
    let cfg = if dev.supports_input() { dev.default_input_config() } else { dev.default_output_config() }?;
    let (channels, rate) = (cfg.channels() as usize, cfg.sample_rate());
    let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(256);
    let (errors, stream_errors) = (cap.errors.clone(), cap.stream_errors.clone());

    let stream = match cfg.sample_format() {
        SampleFormat::F32 => build::<f32>(dev, cfg.config(), channels, tx, errors, stream_errors, track),
        SampleFormat::I16 => build::<i16>(dev, cfg.config(), channels, tx, errors, stream_errors, track),
        SampleFormat::I32 => build::<i32>(dev, cfg.config(), channels, tx, errors, stream_errors, track),
        other => Err(anyhow!("formato de amostra não suportado: {other:?}")),
    }?;
    stream.play()?;

    let (bus, paused) = (cap.bus.clone(), cap.paused.clone());
    let worker = std::thread::spawn(move || {
        let mut resampler = Resampler::new(rate);
        let (mut emitted, mut origin, mut last) = (0u64, t0, Instant::now());
        let mut out = Vec::new();
        let publish = |samples: &[f32], emitted: &mut u64| {
            bus.publish(PcmChunk { track, start: *emitted, samples: samples.into() });
            *emitted += samples.len() as u64;
        };
        loop {
            let block = match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(b) => Some(b),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            let now = Instant::now();
            if paused.load(Relaxed) {
                origin += now - last;
                last = now;
                continue;
            }
            last = now;
            out.clear();
            if let Some(b) = block {
                resampler.process(&b, &mut out);
            }
            // O microfone acorda com um estalo (medido: rms 0,5 no 1º segundo): silencia o início.
            if emitted < WARMUP {
                let n = ((WARMUP - emitted) as usize).min(out.len());
                out[..n].fill(0.0);
            }
            // O loopback do WASAPI não entrega pacotes quando nada toca: preenche
            // silêncio pelo relógio para os timestamps das duas trilhas não escorregarem.
            let expected = ((now - origin).as_secs_f64() * RATE as f64) as u64;
            let have = emitted + out.len() as u64;
            if expected > have + SLACK {
                publish(&vec![0.0; (expected - have - SLACK / 2) as usize], &mut emitted);
            }
            if !out.is_empty() {
                publish(&out, &mut emitted);
            }
        }
    });
    Ok((stream, worker))
}

fn build<T>(
    dev: &cpal::Device,
    cfg: cpal::StreamConfig,
    channels: usize,
    tx: mpsc::SyncSender<Vec<f32>>,
    errors: Arc<AtomicU64>,
    stream_errors: Arc<AtomicU64>,
    track: Track,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let dropped = errors.clone();
    let stream = dev.build_input_stream(
        cfg,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            // ponytail: aloca no callback de áudio; trocar por ring buffer sem lock se aparecer xrun.
            let mono = data.chunks(channels).map(|f| f.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / channels as f32).collect();
            if tx.try_send(mono).is_err() {
                dropped.fetch_add(1, Relaxed);
            }
        },
        move |e| {
            eprintln!("stream {track:?}: {e}");
            errors.fetch_add(1, Relaxed);
            stream_errors.fetch_add(1, Relaxed);
        },
        None,
    )?;
    Ok(stream)
}

/// Passa-baixa FIR (sinc janelado) + interpolação linear para 16 kHz.
/// ponytail: suficiente para fala/ASR; trocar por `rubato` se algum dia servir para música.
pub struct Resampler {
    taps: Vec<f32>,
    raw: Vec<f32>,
    prev: f32,
    pos: f64,
    step: f64,
}

impl Resampler {
    const TAPS: usize = 63;

    pub fn new(in_rate: u32) -> Self {
        // Corte abaixo do Nyquist da saída (16 kHz) e da entrada (headset em 8 kHz).
        let fc = 7200.0_f64.min(0.45 * in_rate as f64) / in_rate as f64;
        let mid = (Self::TAPS - 1) as f64 / 2.0;
        let mut taps: Vec<f64> = (0..Self::TAPS)
            .map(|n| {
                let x = n as f64 - mid;
                let sinc = if x == 0.0 { 2.0 * fc } else { (2.0 * std::f64::consts::PI * fc * x).sin() / (std::f64::consts::PI * x) };
                let hann = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * n as f64 / (Self::TAPS - 1) as f64).cos();
                sinc * hann
            })
            .collect();
        let sum: f64 = taps.iter().sum();
        taps.iter_mut().for_each(|t| *t /= sum);
        Resampler {
            taps: taps.into_iter().map(|t| t as f32).collect(),
            raw: vec![0.0; Self::TAPS - 1],
            prev: 0.0,
            pos: 0.0,
            step: in_rate as f64 / RATE as f64,
        }
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.step == 1.0 {
            out.extend_from_slice(input);
            return;
        }
        self.raw.extend_from_slice(input);
        // `pos` é a posição da próxima saída relativa à amostra filtrada anterior (`prev`).
        for i in 0..input.len() {
            let cur: f32 = self.taps.iter().zip(&self.raw[i..]).map(|(t, s)| t * s).sum();
            while self.pos < 1.0 {
                out.push(self.prev + (cur - self.prev) * self.pos as f32);
                self.pos += self.step;
            }
            self.pos -= 1.0;
            self.prev = cur;
        }
        self.raw.drain(..input.len());
    }
}

/// Assinante que grava `mic.wav` e `system.wav` (16 kHz mono i16) em `dir`.
/// Retorna quando o barramento fecha.
pub fn record_wav(rx: mpsc::Receiver<PcmChunk>, dir: &Path) -> Result<()> {
    let spec = hound::WavSpec { channels: 1, sample_rate: RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut writers = Vec::new();
    for t in Track::ALL {
        writers.push((hound::WavWriter::create(dir.join(t.file()), spec)?, 0u32));
    }
    for chunk in rx {
        let (w, since_flush) = &mut writers[chunk.track as usize];
        for s in chunk.samples.iter() {
            w.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
        }
        // Cabeçalho válido a cada ~5 s: uma queda do app não perde a gravação.
        *since_flush += chunk.samples.len() as u32;
        if *since_flush > RATE * 5 {
            w.flush()?;
            *since_flush = 0;
        }
    }
    for (w, _) in writers {
        w.finalize()?;
    }
    Ok(())
}

/// Lê um WAV 16 kHz mono como fluxo de blocos de 100 ms (mesmo formato do barramento).
pub fn read_wav(path: &Path, track: Track) -> Result<impl Iterator<Item = PcmChunk>> {
    let reader = hound::WavReader::open(path).with_context(|| format!("abrindo {}", path.display()))?;
    let spec = reader.spec();
    if spec.sample_rate != RATE || spec.channels != 1 || spec.bits_per_sample != 16 {
        return Err(anyhow!("{}: esperado 16 kHz mono i16, veio {spec:?}", path.display()));
    }
    let name = path.display().to_string();
    // ponytail: a assinatura não tem canal de erro; uma leitura que falha no meio encerra o fluxo com aviso.
    let mut samples = reader
        .into_samples::<i16>()
        .map_while(move |s| s.map_err(|e| eprintln!("lendo {name}: {e}")).ok())
        .map(|v| v as f32 / i16::MAX as f32)
        .fuse();
    let mut start = 0u64;
    Ok(std::iter::from_fn(move || {
        let block: Vec<f32> = samples.by_ref().take(RATE as usize / 10).collect();
        if block.is_empty() {
            return None;
        }
        let chunk = PcmChunk { track, start, samples: block.into() };
        start += chunk.samples.len() as u64;
        Some(chunk)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f64, rate: u32, secs: f64) -> Vec<f32> {
        (0..(rate as f64 * secs) as usize).map(|n| (2.0 * std::f64::consts::PI * freq * n as f64 / rate as f64).sin() as f32).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn resampler_keeps_speech_and_cuts_aliasing() {
        for rate in [48_000, 44_100] {
            let run = |freq: f64| {
                let (mut r, mut out) = (Resampler::new(rate), Vec::new());
                // blocos irregulares, como os do callback
                for block in sine(freq, rate, 1.0).chunks(441) {
                    r.process(block, &mut out);
                }
                out
            };
            let voice = run(1_000.0);
            assert!((voice.len() as i64 - RATE as i64).abs() <= 2, "{rate}: {} amostras", voice.len());
            assert!((rms(&voice[1000..]) - 0.707).abs() < 0.02, "{rate}: 1 kHz atenuado");
            assert!(rms(&run(12_000.0)[1000..]) < 0.02, "{rate}: 12 kHz vazou (aliasing)");
        }
    }

    #[test]
    fn resampler_handles_low_input_rates() {
        for rate in [8_000, 11_025] {
            // Em 1 kHz a faixa é mais larga: a interpolação linear atenua tons altos quando a entrada é lenta.
            for (freq, min, max) in [(500.0, 0.677, 0.737), (1_000.0, 0.62, 0.76)] {
                let (mut r, mut out) = (Resampler::new(rate), Vec::new());
                for block in sine(freq, rate, 1.0).chunks(441) {
                    r.process(block, &mut out);
                }
                assert!((out.len() as i64 - RATE as i64).abs() <= 2, "{rate}: {} amostras", out.len());
                let level = rms(&out[1000..]);
                assert!(level > min && level < max, "{rate}: {freq} Hz com rms {level}");
            }
        }
    }

    #[test]
    fn read_wav_streams_blocks() {
        let dir = std::env::temp_dir().join(format!("copilot-audio-blocos-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bus = Bus::default();
        let rx = bus.subscribe();
        bus.publish(PcmChunk { track: Track::Mic, start: 0, samples: sine(440.0, RATE, 0.25).into() });
        bus.close();
        record_wav(rx, &dir).unwrap();
        let got: Vec<(u64, usize)> = read_wav(&dir.join("mic.wav"), Track::Mic).unwrap().map(|c| (c.start, c.samples.len())).collect();
        assert_eq!(got, [(0, 1600), (1600, 1600), (3200, 800)]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn wav_roundtrip() {
        let dir = std::env::temp_dir().join(format!("copilot-audio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bus = Bus::default();
        let rx = bus.subscribe();
        let tone = sine(440.0, RATE, 0.5);
        bus.publish(PcmChunk { track: Track::Mic, start: 0, samples: tone.as_slice().into() });
        bus.close();
        record_wav(rx, &dir).unwrap();
        let back: Vec<f32> = read_wav(&dir.join("mic.wav"), Track::Mic).unwrap().flat_map(|c| c.samples.to_vec()).collect();
        assert_eq!(back.len(), tone.len());
        assert!(back.iter().zip(&tone).all(|(a, b)| (a - b).abs() < 1e-3));
        assert_eq!(read_wav(&dir.join("system.wav"), Track::System).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
