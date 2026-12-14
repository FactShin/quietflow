//! Microphone (and, for meetings, the computer's own sound) capture, 16 kHz WAV encoding, silence
//! trimming, a boost for quiet or whispered speech, start/stop sounds and playback.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Recordings are 16 kHz mono, which speech services expect.
pub const RATE: u32 = 16_000;

/// Microphones plugged in right now (asked fresh each time, so a newly plugged one appears).
pub fn input_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|ds| ds.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

pub fn default_input_name() -> String {
    cpal::default_host().default_input_device().and_then(|d| d.name().ok()).unwrap_or_default()
}

pub struct Recorder {
    stream: Option<cpal::Stream>,
    error: Arc<Mutex<Option<String>>>,
    samples: Arc<Mutex<Vec<f32>>>,
    level: Arc<AtomicU32>,
    /// While set, silence is recorded instead of the microphone (hold Space to think).
    pub muted: Arc<AtomicBool>,
    pub rate: u32,
    /// The device actually used.
    pub device: String,
}

fn push(buf: &Mutex<Vec<f32>>, level: &AtomicU32, muted: &AtomicBool, channels: usize, it: impl Iterator<Item = f32>) {
    let ch = channels.max(1);
    let v: Vec<f32> = it.collect();
    let mut mono = Vec::with_capacity(v.len() / ch + 1);
    let silent = muted.load(Ordering::Relaxed);
    for frame in v.chunks(ch) {
        mono.push(if silent { 0.0 } else { frame.iter().sum::<f32>() / frame.len() as f32 });
    }
    let rms = (mono.iter().map(|x| x * x).sum::<f32>() / mono.len().max(1) as f32).sqrt();
    level.store(rms.to_bits(), Ordering::Relaxed);
    if let Ok(mut b) = buf.lock() {
        b.extend_from_slice(&mono);
    }
}

fn build(device: cpal::Device, loopback: bool) -> Result<Recorder, String> {
    let name = device.name().unwrap_or_default();
    // Recording the computer's sound (Windows): an input stream on the output device.
    let supported = if loopback { device.default_output_config() } else { device.default_input_config() }
        .map_err(|e| format!("Microphone: {e}"))?;
    let rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let samples = Arc::new(Mutex::new(Vec::with_capacity(rate as usize * 30)));
    let level = Arc::new(AtomicU32::new(0));
    let muted = Arc::new(AtomicBool::new(false));
    let error = Arc::new(Mutex::new(None));
    let stream_error = error.clone();
    let err = move |e: cpal::StreamError| {
        if let Ok(mut slot) = stream_error.lock() {
            *slot = Some(e.to_string());
        }
    };
    let (s, l, m) = (samples.clone(), level.clone(), muted.clone());
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &config,
            move |d: &[f32], _: &cpal::InputCallbackInfo| push(&s, &l, &m, channels, d.iter().copied()),
            err,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            &config,
            move |d: &[i16], _: &cpal::InputCallbackInfo| push(&s, &l, &m, channels, d.iter().map(|v| *v as f32 / 32768.0)),
            err,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            &config,
            move |d: &[u16], _: &cpal::InputCallbackInfo| {
                push(&s, &l, &m, channels, d.iter().map(|v| (*v as f32 - 32768.0) / 32768.0))
            },
            err,
            None,
        ),
        other => return Err(format!("Unsupported audio format {other:?}")),
    }
    .map_err(|e| format!("Microphone: {e}"))?;
    stream.play().map_err(|e| format!("Microphone: {e}"))?;
    Ok(Recorder { stream: Some(stream), error, samples, level, muted, rate, device: name })
}

impl Recorder {
    /// Start the first available microphone from a ranked list (first = preferred); falls back to
    /// the system default when none of them is plugged in, or one fails to open.
    pub fn start_ranked(preferred: &[String]) -> Result<Self, String> {
        let host = cpal::default_host();
        let mut last_error = "No microphone found".to_string();
        // An empty first choice means "system default". Try it before its
        // backups, even when a previously selected backup is still plugged in.
        let mut tried_default = false;
        for want in preferred.iter().map(String::as_str).chain(std::iter::once("")) {
            let device = if want.trim().is_empty() {
                if tried_default {
                    continue;
                }
                tried_default = true;
                host.default_input_device()
            } else {
                host.input_devices().ok().and_then(|mut ds| ds.find(|d| d.name().ok().as_deref() == Some(want)))
            };
            if let Some(d) = device {
                match build(d, false) {
                    Ok(r) => return Ok(r),
                    Err(e) => last_error = e,
                }
            }
        }
        Err(last_error)
    }

    pub fn stream_error(&self) -> Option<String> {
        self.error.lock().ok()?.clone()
    }

    pub fn start(mic: &str) -> Result<Self, String> {
        Self::start_ranked(&[mic.to_string()])
    }

    /// The computer's own sound (what the other people on a call say). Windows records the
    /// speakers directly; Linux uses a "Monitor of …" input when PulseAudio/PipeWire offers one.
    pub fn start_system_audio() -> Result<Self, String> {
        let host = cpal::default_host();
        if cfg!(windows) {
            let d = host.default_output_device().ok_or("No speakers found")?;
            return build(d, true);
        }
        if let Ok(mut ds) = host.input_devices() {
            if let Some(d) = ds.find(|d| d.name().map(|n| n.to_lowercase().contains("monitor")).unwrap_or(false)) {
                return build(d, false);
            }
        }
        Err("This computer doesn't offer its own sound as a recording source, so only your microphone is recorded.".into())
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// A copy of everything recorded so far (for live words and meeting chunks).
    pub fn snapshot(&self) -> Vec<f32> {
        self.samples.lock().map(|b| b.clone()).unwrap_or_default()
    }

    /// Samples from `from` on (for meetings, which take the next piece every half minute).
    pub fn since(&self, from: usize) -> Vec<f32> {
        self.samples.lock().map(|b| b.get(from..).map(|s| s.to_vec()).unwrap_or_default()).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.samples.lock().map(|b| b.len()).unwrap_or(0)
    }

    pub fn stop(mut self) -> (Vec<f32>, u32) {
        self.stream.take();
        let data = std::mem::take(&mut *self.samples.lock().unwrap());
        (data, self.rate)
    }
}

/// A recorder whose audio stream lives on a thread of its own, so it can be kept anywhere (a
/// meeting being recorded). Audio streams may only be used on the thread that made them.
pub struct Background {
    samples: Arc<Mutex<Vec<f32>>>,
    level: Arc<AtomicU32>,
    pub rate: u32,
    pub device: String,
    stop: std::sync::mpsc::Sender<()>,
    done: Option<std::thread::JoinHandle<()>>,
}

impl Background {
    pub fn start(make: impl FnOnce() -> Result<Recorder, String> + Send + 'static) -> Result<Self, String> {
        let (info_tx, info_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let done = std::thread::spawn(move || match make() {
            Ok(r) => {
                let _ = info_tx.send(Ok((r.samples.clone(), r.level.clone(), r.rate, r.device.clone())));
                // Until told to stop (or the owner is gone).
                let _ = stop_rx.recv();
                drop(r);
            }
            Err(e) => {
                let _ = info_tx.send(Err(e));
            }
        });
        let (samples, level, rate, device) = info_rx.recv().map_err(|_| "The recorder stopped unexpectedly".to_string())??;
        Ok(Self { samples, level, rate, device, stop: stop_tx, done: Some(done) })
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn since(&self, from: usize) -> Vec<f32> {
        self.samples.lock().map(|b| b.get(from..).map(|s| s.to_vec()).unwrap_or_default()).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.samples.lock().map(|b| b.len()).unwrap_or(0)
    }

    pub fn stop(mut self) -> (Vec<f32>, u32) {
        let _ = self.stop.send(());
        if let Some(h) = self.done.take() {
            let _ = h.join();
        }
        let data = std::mem::take(&mut *self.samples.lock().unwrap());
        (data, self.rate)
    }
}

/// Linear resample to 16 kHz.
pub fn resample_16k(input: &[f32], rate: u32) -> Vec<f32> {
    if rate == RATE || input.is_empty() {
        return input.to_vec();
    }
    let ratio = rate as f64 / RATE as f64;
    let out_len = (input.len() as f64 / ratio) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos as usize;
        let frac = (pos - idx as f64) as f32;
        let a = input[idx.min(input.len() - 1)];
        let b = input[(idx + 1).min(input.len() - 1)];
        out.push(a + (b - a) * frac);
    }
    out
}

pub fn rms(s: &[f32]) -> f32 {
    (s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32).sqrt()
}

/// Drop only the silence before the first and after the last sound, keeping half a second around
/// the speech. Nothing inside is ever cut: shortening pauses inside (as 1.2.0 first did) also cut
/// softly spoken words, and the speech engine then missed them. 16 kHz input.
pub fn trim_silence(pcm: &[f32]) -> Vec<f32> {
    const FRAME: usize = 320; // 20 ms
    if pcm.len() < FRAME * 25 {
        return pcm.to_vec();
    }
    let levels: Vec<f32> = pcm.chunks(FRAME).map(rms).collect();
    let mut sorted = levels.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // Anything clearly above the room's own noise counts as sound (a low bar on purpose).
    let floor = sorted[sorted.len() / 10];
    let threshold = (floor * 2.0).max(0.002);
    let voiced: Vec<bool> = levels.iter().map(|l| *l > threshold).collect();
    let Some(first) = voiced.iter().position(|v| *v) else { return pcm.to_vec() };
    let last = voiced.iter().rposition(|v| *v).unwrap_or(first);
    let pad = 25; // 500 ms kept before and after
    let start = first.saturating_sub(pad) * FRAME;
    let end = ((last + pad + 1) * FRAME).min(pcm.len());
    if end <= start || end - start < FRAME * 10 {
        return pcm.to_vec();
    }
    pcm[start..end].to_vec()
}

/// Quiet or whispered speech is raised so its loudest part sits near full scale (at most 8×).
pub fn boost(pcm: &mut [f32]) {
    let peak = pcm.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if peak <= 0.0001 || peak >= 0.5 {
        return;
    }
    let gain = (0.9 / peak).min(8.0);
    for x in pcm.iter_mut() {
        *x = (*x * gain).clamp(-1.0, 1.0);
    }
}

/// 16-bit mono WAV at 16 kHz.
pub fn wav_bytes(s: &[f32]) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut cur = std::io::Cursor::new(Vec::new());
    {
        let mut w = hound::WavWriter::new(&mut cur, spec).expect("wav writer");
        for x in s {
            let _ = w.write_sample((x.clamp(-1.0, 1.0) * 32767.0) as i16);
        }
        let _ = w.finalize();
    }
    cur.into_inner()
}

/// Read a WAV file as mono samples and its rate.
pub fn read_wav(path: &std::path::Path) -> Result<(Vec<f32>, u32), String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    read_wav_from(std::io::BufReader::new(f))
}

/// The same, from bytes in memory.
pub fn read_wav_bytes(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    read_wav_from(std::io::Cursor::new(bytes.to_vec()))
}

fn read_wav_from<R: std::io::Read>(reader: R) -> Result<(Vec<f32>, u32), String> {
    let mut r = hound::WavReader::new(reader).map_err(|e| e.to_string())?;
    let spec = r.spec();
    let ch = spec.channels.max(1) as usize;
    let all: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let max = (1i64 << (spec.bits_per_sample.max(1) - 1)) as f32;
            r.samples::<i32>().filter_map(Result::ok).map(|v| v as f32 / max).collect()
        }
    };
    let mono = all.chunks(ch).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect();
    Ok((mono, spec.sample_rate))
}

// ---------------------------------------------------------------- sounds and playback

/// Stops the current playback when set.
static PLAYING: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

/// Play samples on the default speakers in the background. Any earlier playback stops.
pub fn play(samples: Vec<f32>, rate: u32) {
    stop_playing();
    let stop = Arc::new(AtomicBool::new(false));
    if let Ok(mut p) = PLAYING.lock() {
        *p = Some(stop.clone());
    }
    std::thread::spawn(move || {
        let host = cpal::default_host();
        let Some(dev) = host.default_output_device() else { return };
        let Ok(cfg) = dev.default_output_config() else { return };
        let out_rate = cfg.sample_rate().0;
        let ch = cfg.channels() as usize;
        // Simple linear resample to the speaker rate.
        let ratio = rate as f64 / out_rate as f64;
        let n = (samples.len() as f64 / ratio) as usize;
        let data: Arc<Vec<f32>> = Arc::new((0..n).map(|i| samples[((i as f64 * ratio) as usize).min(samples.len().saturating_sub(1))]).collect());
        let pos = Arc::new(Mutex::new(0usize));
        let (d2, p2, s2) = (data.clone(), pos.clone(), stop.clone());
        let config: cpal::StreamConfig = cfg.clone().into();
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_output_stream(
                &config,
                move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    let mut p = p2.lock().unwrap();
                    for frame in out.chunks_mut(ch) {
                        let v = if s2.load(Ordering::Relaxed) { 0.0 } else { d2.get(*p).copied().unwrap_or(0.0) };
                        *p += 1;
                        frame.iter_mut().for_each(|x| *x = v);
                    }
                },
                |e| eprintln!("playback error: {e}"),
                None,
            ),
            cpal::SampleFormat::I16 => dev.build_output_stream(
                &config,
                move |out: &mut [i16], _: &cpal::OutputCallbackInfo| {
                    let mut p = p2.lock().unwrap();
                    for frame in out.chunks_mut(ch) {
                        let v = if s2.load(Ordering::Relaxed) { 0.0 } else { d2.get(*p).copied().unwrap_or(0.0) };
                        *p += 1;
                        frame.iter_mut().for_each(|x| *x = (v.clamp(-1.0, 1.0) * 32767.0) as i16);
                    }
                },
                |e| eprintln!("playback error: {e}"),
                None,
            ),
            _ => return,
        };
        let Ok(stream) = stream else { return };
        if stream.play().is_err() {
            return;
        }
        loop {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let done = *pos.lock().unwrap() >= data.len();
            if done || stop.load(Ordering::Relaxed) {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    });
}

pub fn stop_playing() {
    if let Ok(mut p) = PLAYING.lock() {
        if let Some(s) = p.take() {
            s.store(true, Ordering::Relaxed);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Start,
    Stop,
    Error,
    Reminder,
}

/// A short, soft sound (opt-in "Start and stop sounds").
pub fn tone(kind: Tone) {
    let (notes, len): (&[f32], f32) = match kind {
        Tone::Start => (&[660.0, 880.0], 0.07),
        Tone::Stop => (&[880.0, 660.0], 0.07),
        Tone::Error => (&[330.0, 262.0], 0.12),
        Tone::Reminder => (&[784.0, 988.0, 1175.0], 0.12),
    };
    let rate = 16_000u32;
    let mut s = Vec::new();
    for f in notes {
        let n = (len * rate as f32) as usize;
        for i in 0..n {
            let t = i as f32 / rate as f32;
            let env = (1.0 - i as f32 / n as f32).powf(1.5) * (i as f32 / 160.0).min(1.0);
            s.push((t * f * std::f32::consts::TAU).sin() * 0.18 * env);
        }
    }
    // Sounds don't interrupt playback of a recording: they use their own stream.
    std::thread::spawn(move || {
        let host = cpal::default_host();
        let Some(dev) = host.default_output_device() else { return };
        let Ok(cfg) = dev.default_output_config() else { return };
        if cfg.sample_format() != cpal::SampleFormat::F32 {
            return;
        }
        let out_rate = cfg.sample_rate().0 as f32;
        let ch = cfg.channels() as usize;
        let ratio = rate as f32 / out_rate;
        let pos = Arc::new(Mutex::new(0f32));
        let (p2, s2) = (pos.clone(), Arc::new(s));
        let total = s2.len() as f32;
        let config: cpal::StreamConfig = cfg.into();
        let Ok(stream) = dev.build_output_stream(
            &config,
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let mut p = p2.lock().unwrap();
                for frame in out.chunks_mut(ch) {
                    let v = s2.get(*p as usize).copied().unwrap_or(0.0);
                    *p += ratio;
                    frame.iter_mut().for_each(|x| *x = v);
                }
            },
            |_| {},
            None,
        ) else {
            return;
        };
        let _ = stream.play();
        while *pos.lock().unwrap() < total {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_silence_around_speech_and_boosts_quiet_speech() {
        let mut pcm = vec![0.0005f32; 16_000]; // 1 s of near-silence
        pcm.extend((0..16_000).map(|i| (i as f32 * 0.05).sin() * 0.2)); // 1 s of "speech"
        pcm.extend(vec![0.0005f32; 32_000]); // 2 s of near-silence
        let out = trim_silence(&pcm);
        assert!(out.len() <= 34_000 && out.len() > 16_000, "{}", out.len());
        // A soft word after a long pause is never cut out: everything between the first and
        // the last sound is kept.
        let mut talk: Vec<f32> = (0..16_000).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
        talk.extend(vec![0.0005f32; 48_000]); // a 3 s pause
        talk.extend((0..8_000).map(|i| (i as f32 * 0.05).sin() * 0.01)); // a soft word
        talk.extend(vec![0.0005f32; 16_000]);
        let kept = trim_silence(&talk);
        assert!(kept.len() >= 16_000 + 48_000 + 8_000, "{}", kept.len());
        let mut quiet: Vec<f32> = (0..1600).map(|i| (i as f32 * 0.1).sin() * 0.05).collect();
        boost(&mut quiet);
        let peak = quiet.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.35 && peak <= 0.91, "{peak}");
    }
}
