//! Speech to text, fully on this computer: the microphone is read with cpal
//! and transcribed with whisper.cpp (whisper-rs). Nothing is sent anywhere.
//! The only network use is downloading a model once, from the whisper.cpp
//! project on Hugging Face, checked against its published SHA-256.

use anyhow::{anyhow, bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

/// Longest recording; stops by itself after this.
pub const MAX_SECONDS: u64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub file: &'static str,
    pub sha256: &'static str,
    pub mb: u32,
    pub note: &'static str,
}

pub const MODELS: &[Model] = &[
    Model { id: "tiny", name: "Tiny", file: "ggml-tiny.bin", sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21", mb: 78, note: "Fastest. Good for short prompts in English." },
    Model { id: "base", name: "Base", file: "ggml-base-q5_1.bin", sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898", mb: 60, note: "More accurate, a little slower. Good default on Apple chips." },
    Model { id: "small", name: "Small", file: "ggml-small-q5_1.bin", sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb", mb: 190, note: "Most accurate, also for other languages and accents. Slowest." },
];

pub fn model(id: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.id == id)
}

pub fn models_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models")
}

pub fn model_path(data_dir: &Path, m: &Model) -> PathBuf {
    models_dir(data_dir).join(m.file)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub mb: u32,
    pub note: String,
    pub downloaded: bool,
}

pub fn list(data_dir: &Path) -> Vec<ModelInfo> {
    MODELS
        .iter()
        .map(|m| ModelInfo { id: m.id.into(), name: m.name.into(), mb: m.mb, note: m.note.into(), downloaded: model_path(data_dir, m).is_file() })
        .collect()
}

fn sha256_file(p: &Path) -> Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Download a model (once), reporting progress 0.0–1.0, then verify it.
pub fn download(data_dir: &Path, id: &str, progress: impl Fn(f32)) -> Result<()> {
    let m = model(id).ok_or_else(|| anyhow!("unknown model {id}"))?;
    let dir = models_dir(data_dir);
    std::fs::create_dir_all(&dir)?;
    let dest = model_path(data_dir, m);
    if dest.is_file() {
        return Ok(());
    }
    let part = dir.join(format!("{}.part", m.file));
    let _ = std::fs::remove_file(&part);
    let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}", m.file);
    let mut cmd = std::process::Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    cmd.args(["-fsSL", "--proto", "=https", "--retry", "2", "-m", "1800", "-H", "User-Agent: nebulon", "-o"]).arg(&part).arg(&url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().context("couldn't run curl to download the speech model")?;
    let total = m.mb as f32 * 1_000_000.0;
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        let got = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0) as f32;
        progress((got / total).min(0.99));
        std::thread::sleep(Duration::from_millis(300));
    };
    if !status.success() {
        let _ = std::fs::remove_file(&part);
        bail!("Downloading the speech model failed. Check your internet connection and try again.");
    }
    let got = sha256_file(&part)?;
    if got != m.sha256 {
        let _ = std::fs::remove_file(&part);
        bail!("The downloaded speech model didn't match its checksum, so it was deleted. Try again.");
    }
    std::fs::rename(&part, &dest)?;
    progress(1.0);
    Ok(())
}

pub fn delete(data_dir: &Path, id: &str) -> Result<()> {
    let m = model(id).ok_or_else(|| anyhow!("unknown model {id}"))?;
    let p = model_path(data_dir, m);
    if p.exists() {
        std::fs::remove_file(p)?;
    }
    Ok(())
}

/// Mix to mono and resample to 16 kHz (linear interpolation is plenty for speech).
pub fn to_16k_mono(samples: &[f32], channels: usize, rate: u32) -> Vec<f32> {
    let ch = channels.max(1);
    let mono: Vec<f32> = samples.chunks(ch).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    if rate == 16_000 || mono.is_empty() {
        return mono;
    }
    let ratio = rate as f64 / 16_000.0;
    let n = (mono.len() as f64 / ratio).floor() as usize;
    (0..n)
        .map(|i| {
            let pos = i as f64 * ratio;
            let j = pos.floor() as usize;
            let frac = (pos - j as f64) as f32;
            let a = mono[j.min(mono.len() - 1)];
            let b = mono[(j + 1).min(mono.len() - 1)];
            a + (b - a) * frac
        })
        .collect()
}

struct Recording {
    stop: mpsc::Sender<()>,
    done: mpsc::Receiver<Result<(Vec<f32>, usize, u32)>>,
    started: Instant,
}

#[derive(Default)]
pub struct Dictation {
    rec: Mutex<Option<Recording>>,
    ctx: Mutex<Option<(String, Arc<WhisperContext>)>>,
}

impl Dictation {
    pub fn recording(&self) -> bool {
        self.rec.lock().is_some()
    }

    /// Start recording from the default microphone. `level` gets the input
    /// loudness (0–1) a few times a second, for the UI meter.
    pub fn start(&self, level: impl Fn(f32) + Send + 'static) -> Result<()> {
        let mut slot = self.rec.lock();
        if slot.is_some() {
            return Ok(());
        }
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (done_tx, done_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        // cpal streams aren't Send everywhere, so the stream lives on its own thread.
        std::thread::Builder::new().name("nebulon-mic".into()).spawn(move || {
            let run = || -> Result<(Vec<f32>, usize, u32)> {
                let host = cpal::default_host();
                let dev = host.default_input_device().ok_or_else(|| anyhow!("No microphone found. Connect one, or check your sound settings."))?;
                let sup = dev.default_input_config().context("couldn't read the microphone's settings")?;
                let channels = sup.channels() as usize;
                let rate = sup.sample_rate();
                let fmt = sup.sample_format();
                let cfg = sup.config();
                let buf: Arc<Mutex<Vec<f32>>> = Arc::default();
                let max = rate as usize * channels * MAX_SECONDS as usize;
                let last_level = Arc::new(Mutex::new(Instant::now()));
                let push = {
                    let buf = buf.clone();
                    let last_level = last_level.clone();
                    move |data: &[f32]| {
                        let mut b = buf.lock();
                        let room = max.saturating_sub(b.len());
                        b.extend_from_slice(&data[..data.len().min(room)]);
                        let mut t = last_level.lock();
                        if t.elapsed() > Duration::from_millis(120) {
                            *t = Instant::now();
                            let rms = (data.iter().map(|x| x * x).sum::<f32>() / data.len().max(1) as f32).sqrt();
                            level((rms * 6.0).min(1.0));
                        }
                    }
                };
                let err = |e| crate::diag::info(format!("microphone error: {e}"));
                let stream = match fmt {
                    cpal::SampleFormat::F32 => dev.build_input_stream::<f32, _, _>(cfg, move |d, _| push(d), err, None),
                    cpal::SampleFormat::I16 => {
                        dev.build_input_stream::<i16, _, _>(cfg, move |d, _| push(&d.iter().map(|&s| s as f32 / 32768.0).collect::<Vec<_>>()), err, None)
                    }
                    cpal::SampleFormat::U16 => dev.build_input_stream::<u16, _, _>(
                        cfg,
                        move |d, _| push(&d.iter().map(|&s| (s as f32 - 32768.0) / 32768.0).collect::<Vec<_>>()),
                        err,
                        None,
                    ),
                    cpal::SampleFormat::I32 => {
                        dev.build_input_stream::<i32, _, _>(cfg, move |d, _| push(&d.iter().map(|&s| s as f32 / 2_147_483_648.0).collect::<Vec<_>>()), err, None)
                    }
                    other => bail!("unsupported microphone format {other:?}"),
                }
                .context("couldn't open the microphone. On macOS, allow Nebulon in System Settings → Privacy & Security → Microphone; on Windows, in Settings → Privacy → Microphone.")?;
                stream.play().context("couldn't start the microphone")?;
                let _ = ready_tx.send(Ok(()));
                let _ = stop_rx.recv_timeout(Duration::from_secs(MAX_SECONDS + 2));
                drop(stream);
                let samples = std::mem::take(&mut *buf.lock());
                Ok((samples, channels, rate))
            };
            let r = run();
            if let Err(e) = &r {
                let _ = ready_tx.send(Err(anyhow!("{e:#}")));
            }
            let _ = done_tx.send(r);
        })?;
        ready_rx.recv_timeout(Duration::from_secs(10)).map_err(|_| anyhow!("the microphone didn't start"))??;
        *slot = Some(Recording { stop: stop_tx, done: done_rx, started: Instant::now() });
        Ok(())
    }

    /// Stop recording without transcribing.
    pub fn cancel(&self) {
        if let Some(r) = self.rec.lock().take() {
            let _ = r.stop.send(());
        }
    }

    /// Stop recording and transcribe it with the given model.
    pub fn stop(&self, data_dir: &Path, model_id: &str, language: &str) -> Result<String> {
        let rec = self.rec.lock().take().ok_or_else(|| anyhow!("not recording"))?;
        let _ = rec.stop.send(());
        let (samples, channels, rate) = rec.done.recv_timeout(Duration::from_secs(10)).map_err(|_| anyhow!("the microphone didn't stop"))??;
        let audio = to_16k_mono(&samples, channels, rate);
        if audio.len() < 16_000 / 3 || rec.started.elapsed() < Duration::from_millis(300) {
            return Ok(String::new()); // under a third of a second: nothing said
        }
        self.transcribe(data_dir, model_id, language, &audio)
    }

    fn context(&self, data_dir: &Path, model_id: &str) -> Result<Arc<WhisperContext>> {
        let mut c = self.ctx.lock();
        if let Some((id, ctx)) = c.as_ref() {
            if id == model_id {
                return Ok(ctx.clone());
            }
        }
        let m = model(model_id).ok_or_else(|| anyhow!("unknown model {model_id}"))?;
        let p = model_path(data_dir, m);
        if !p.is_file() {
            bail!("The {} speech model isn't downloaded yet. Get it in Settings → Voice.", m.name);
        }
        let ctx = WhisperContext::new_with_params(&p, WhisperContextParameters::default())
            .map_err(|e| anyhow!("couldn't load the speech model: {e}"))?;
        let ctx = Arc::new(ctx);
        *c = Some((model_id.to_string(), ctx.clone()));
        Ok(ctx)
    }

    pub fn transcribe(&self, data_dir: &Path, model_id: &str, language: &str, audio: &[f32]) -> Result<String> {
        let ctx = self.context(data_dir, model_id)?;
        let mut st = ctx.create_state().map_err(|e| anyhow!("speech model error: {e}"))?;
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        let lang = if language.is_empty() { "auto" } else { language };
        p.set_language(Some(lang));
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_special(false);
        p.set_print_timestamps(false);
        p.set_no_timestamps(true);
        p.set_no_context(true);
        p.set_suppress_blank(true);
        p.set_n_threads(std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(4).clamp(1, 8));
        // Whisper pads every clip to 30 s; tell it how long this one really is.
        let secs = audio.len() as f32 / 16_000.0;
        if secs < 29.0 {
            p.set_audio_ctx(((((secs + 1.0) / 30.0) * 1500.0).ceil() as i32).clamp(64, 1500));
        }
        st.full(p, audio).map_err(|e| anyhow!("couldn't transcribe: {e}"))?;
        let mut text = String::new();
        for seg in st.as_iter() {
            text.push_str(&seg.to_string());
        }
        Ok(clean(&text))
    }
}

/// Tidy Whisper's output: trim, collapse spaces, drop its noise markers.
pub fn clean(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '[' | '(' if depth >= 0 => depth += 1,
            ']' | ')' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            _ => out.push(c),
        }
    }
    let joined = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = joined.trim();
    // Whisper says this when it heard only silence.
    if matches!(t.to_lowercase().as_str(), "" | "you" | "thank you." | "thanks for watching!") {
        return String::new();
    }
    t.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_and_mix() {
        let stereo = [1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0];
        assert_eq!(to_16k_mono(&stereo, 2, 16_000), vec![0.5; 4]);
        let one_sec_48k = vec![0.25f32; 48_000];
        let r = to_16k_mono(&one_sec_48k, 1, 48_000);
        assert_eq!(r.len(), 16_000);
        assert!(r.iter().all(|&x| (x - 0.25).abs() < 1e-6));
    }

    #[test]
    fn cleans_output() {
        assert_eq!(clean("  Hello   world. "), "Hello world.");
        assert_eq!(clean("[BLANK_AUDIO]"), "");
        assert_eq!(clean("(keyboard clicking) Fix the bug [music]"), "Fix the bug");
        assert_eq!(clean(" you"), "");
    }

    #[test]
    fn models_are_pinned() {
        for m in MODELS {
            assert_eq!(m.sha256.len(), 64);
            assert!(m.file.starts_with("ggml-") && m.file.ends_with(".bin"));
        }
        assert!(model("base").is_some() && model("nope").is_none());
    }
}

#[cfg(test)]
mod real_model {
    /// Run with NEBULON_TEST_WAV (16-bit mono WAV) and NEBULON_TEST_MODELS
    /// (folder holding the model files) to transcribe for real.
    #[test]
    #[ignore]
    fn transcribes_a_recording() {
        let wav = std::fs::read(std::env::var("NEBULON_TEST_WAV").unwrap()).unwrap();
        let pcm16: Vec<f32> = wav[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        // Pretend the microphone recorded at 48 kHz stereo, as most do.
        let mut mic = Vec::new();
        for w in pcm16.windows(2) {
            for k in 0..3 {
                let v = w[0] + (w[1] - w[0]) * k as f32 / 3.0;
                mic.push(v);
                mic.push(v);
            }
        }
        let audio = super::to_16k_mono(&mic, 2, 48_000);
        let dir = std::path::PathBuf::from(std::env::var("NEBULON_TEST_MODELS").unwrap());
        let data = dir.parent().unwrap().to_path_buf();
        let d = super::Dictation::default();
        let t = std::time::Instant::now();
        let text = d.transcribe(&data, "tiny", "auto", &audio).unwrap();
        println!("TEXT ({:?}): {text}", t.elapsed());
        assert!(text.to_lowercase().contains("refactor"));
    }
}
