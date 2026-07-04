//! Microphone capture via cpal. The cpal `Stream` is `!Send` on macOS, so it
//! lives on a dedicated OS thread; this handle only holds channels + atomics
//! and is therefore Send + Sync (safe to keep in Tauri's async state).
//! Records f32 samples, downmixes to mono, resamples to 16kHz for whisper.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

const TARGET_SAMPLE_RATE: u32 = 16_000;
/// ~12 min at 16kHz; guards against unbounded growth.
const MAX_SAMPLES: usize = 16_000 * 60 * 12;

/// Handle to a recording running on a dedicated thread.
pub struct AudioRecorder {
    stop_tx: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
    samples: Arc<Mutex<Vec<f32>>>,
    level: Arc<AtomicU32>,
    /// Highest level seen during the whole recording — used to detect a dead /
    /// silent input device (e.g. a flaky Bluetooth mic grabbed by another app).
    peak: Arc<AtomicU32>,
    source_rate: Arc<AtomicU32>,
    channels: Arc<AtomicU32>,
    /// Name of the input device actually opened.
    device_name: String,
}

impl AudioRecorder {
    /// Open an input device and start capturing on a dedicated thread.
    /// `preferred` is a device name; empty → system default. Falls back to the
    /// system default (then any device) when the named device isn't found.
    pub fn start(preferred: &str) -> Result<Self> {
        let (device, device_name) = resolve_input_device(preferred)?;
        tracing::info!("收音裝置: {}", device_name);

        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();

        let samples = Arc::new(Mutex::new(Vec::<f32>::new()));
        let level = Arc::new(AtomicU32::new(0));
        let peak = Arc::new(AtomicU32::new(0));
        let source_rate = Arc::new(AtomicU32::new(0));
        let channels = Arc::new(AtomicU32::new(1));

        let s = samples.clone();
        let l = level.clone();
        let pk = peak.clone();
        let sr = source_rate.clone();
        let ch = channels.clone();

        let thread = std::thread::spawn(move || {
            match build_stream(device, s, l, pk, sr, ch) {
                Ok(stream) => {
                    if stream.play().is_err() {
                        let _ = ready_tx.send(Err(anyhow::anyhow!("failed to start stream")));
                        return;
                    }
                    let _ = ready_tx.send(Ok(()));
                    // Keep the stream alive until asked to stop.
                    let _ = stop_rx.recv();
                    // cpal's macOS Stream has no Drop impl — dropping it while
                    // still playing never calls AudioOutputUnitStop, so the
                    // mic stays flagged "in use" until the whole process exits.
                    let _ = stream.pause();
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        });

        ready_rx
            .recv()
            .context("audio thread did not report readiness")??;

        Ok(Self {
            stop_tx: Some(stop_tx),
            thread: Some(thread),
            samples,
            level,
            peak,
            source_rate,
            channels,
            device_name,
        })
    }

    /// Current input level, 0..1000 (RMS scaled).
    pub fn level(&self) -> u32 {
        self.level.load(Ordering::Relaxed)
    }

    /// Highest level seen so far (0..1000). Near-zero ⇒ the device captured silence.
    pub fn peak_level(&self) -> u32 {
        self.peak.load(Ordering::Relaxed)
    }

    /// Name of the input device this recording is using.
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// Snapshot the audio captured so far as 16kHz mono f32, WITHOUT stopping.
    /// Used by streaming/live transcription to transcribe partial audio while
    /// the user is still speaking. The batch `stop()` path is unaffected.
    pub fn snapshot(&self) -> Vec<f32> {
        let raw = self.samples.lock().unwrap().clone();
        let channels = self.channels.load(Ordering::Relaxed).max(1) as u16;
        let rate = self.source_rate.load(Ordering::Relaxed).max(1);
        resample_linear(&downmix_mono(&raw, channels), rate, TARGET_SAMPLE_RATE)
    }

    /// Stop recording and return 16kHz mono f32 samples ready for whisper.
    pub fn stop(mut self) -> Vec<f32> {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let raw = self.samples.lock().unwrap().clone();
        let channels = self.channels.load(Ordering::Relaxed).max(1) as u16;
        let rate = self.source_rate.load(Ordering::Relaxed).max(1);
        let mono = downmix_mono(&raw, channels);
        resample_linear(&mono, rate, TARGET_SAMPLE_RATE)
    }
}

/// Resolve which input device to open: the named `preferred` device, else the
/// system default, else the first available device. Returns the device and its
/// resolved name so callers can report what's actually capturing.
fn resolve_input_device(preferred: &str) -> Result<(cpal::Device, String)> {
    let host = cpal::default_host();
    if !preferred.is_empty() {
        if let Ok(mut devices) = host.input_devices() {
            if let Some(d) =
                devices.find(|d| d.name().map(|n| n == preferred).unwrap_or(false))
            {
                let name = d.name().unwrap_or_else(|_| preferred.to_string());
                return Ok((d, name));
            }
        }
        tracing::warn!("找不到指定輸入裝置「{}」,改用系統預設", preferred);
    }
    if let Some(d) = host.default_input_device() {
        let name = d.name().unwrap_or_default();
        return Ok((d, name));
    }
    if let Ok(mut devices) = host.input_devices() {
        if let Some(d) = devices.next() {
            let name = d.name().unwrap_or_default();
            return Ok((d, name));
        }
    }
    anyhow::bail!("no input device available")
}

/// All available input device names, for the Settings device picker.
pub fn input_device_names() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

/// The built-in Mac microphone's name, if present — the safe fallback target
/// when the selected device captures silence.
pub fn builtin_input_name() -> Option<String> {
    input_device_names()
        .into_iter()
        .find(|n| n.contains("Microphone") || n.contains("麥克風"))
}

fn build_stream(
    device: cpal::Device,
    samples: Arc<Mutex<Vec<f32>>>,
    level: Arc<AtomicU32>,
    peak: Arc<AtomicU32>,
    source_rate: Arc<AtomicU32>,
    channels: Arc<AtomicU32>,
) -> Result<cpal::Stream> {
    let config = device.default_input_config()?;
    source_rate.store(config.sample_rate().0, Ordering::Relaxed);
    channels.store(config.channels() as u32, Ordering::Relaxed);

    let err_fn = |e| tracing::error!("audio stream error: {}", e);

    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &config.into(),
            move |data: &[f32], _: &_| {
                let mut rms = 0.0f32;
                for &x in data {
                    rms += x * x;
                }
                let rms = (rms / data.len().max(1) as f32).sqrt();
                let lvl = (rms * 1000.0) as u32;
                level.store(lvl, Ordering::Relaxed);
                peak.fetch_max(lvl, Ordering::Relaxed);
                let mut buf = samples.lock().unwrap();
                if buf.len() < MAX_SAMPLES {
                    buf.extend_from_slice(data);
                }
            },
            err_fn,
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_input_stream(
            &config.into(),
            move |data: &[i16], _: &_| {
                let mut rms = 0.0f32;
                let mut buf = samples.lock().unwrap();
                for &x in data {
                    let f = x as f32 / 32768.0;
                    rms += f * f;
                    if buf.len() < MAX_SAMPLES {
                        buf.push(f);
                    }
                }
                let rms = (rms / data.len().max(1) as f32).sqrt();
                let lvl = (rms * 1000.0) as u32;
                level.store(lvl, Ordering::Relaxed);
                peak.fetch_max(lvl, Ordering::Relaxed);
            },
            err_fn,
            None,
        )?,
        other => anyhow::bail!("unsupported sample format: {:?}", other),
    };
    Ok(stream)
}

/// Average interleaved channels into a single mono track.
fn downmix_mono(samples: &[f32], channels: u16) -> Vec<f32> {
    if channels <= 1 {
        return samples.to_vec();
    }
    let ch = channels as usize;
    samples
        .chunks(ch)
        .map(|frame| frame.iter().sum::<f32>() / ch as f32)
        .collect()
}

/// Naive linear-interpolation resampler. Adequate for speech → whisper.
fn resample_linear(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = to as f64 / from as f64;
    let out_len = (input.len() as f64 * ratio).round() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src = i as f64 / ratio;
        let idx = src.floor() as usize;
        let frac = (src - idx as f64) as f32;
        let a = input.get(idx).copied().unwrap_or(0.0);
        let b = input.get(idx + 1).copied().unwrap_or(a);
        out.push(a + (b - a) * frac);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmix_averages_stereo_frames() {
        // interleaved 2ch: frames (1,3) and (2,4) → averages 2.0 and 3.0
        let stereo = vec![1.0, 3.0, 2.0, 4.0];
        assert_eq!(downmix_mono(&stereo, 2), vec![2.0, 3.0]);
    }

    #[test]
    fn downmix_mono_is_passthrough() {
        let mono = vec![1.0, 2.0, 3.0];
        assert_eq!(downmix_mono(&mono, 1), mono);
    }

    #[test]
    fn resample_same_rate_is_identity() {
        let s = vec![1.0, 2.0, 3.0];
        assert_eq!(resample_linear(&s, 16_000, 16_000), s);
    }

    #[test]
    fn resample_halves_length_when_downsampling() {
        let s = vec![0.5; 32_000];
        let out = resample_linear(&s, 32_000, 16_000);
        assert_eq!(out.len(), 16_000);
    }

    #[test]
    fn resample_empty_stays_empty() {
        let empty: Vec<f32> = vec![];
        assert!(resample_linear(&empty, 44_100, 16_000).is_empty());
    }
}
