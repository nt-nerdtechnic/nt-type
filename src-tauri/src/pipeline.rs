//! Core state machine: Idle → Recording → Transcribing → Polishing → Outputting.
//! Wires audio capture → whisper STT → Ollama polish → system text output,
//! emitting state/token/result events to the frontend.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

use crate::audio::AudioRecorder;
use crate::llm::{self, LlmConfig};
use crate::output::{self, OutputMode};
use crate::storage::Db;
use crate::stt::Transcriber;

/// Loaded whisper model slot: (transcriber, model-size-tag). None until first use.
type TranscriberSlot = Arc<Mutex<Option<(Arc<Transcriber>, String)>>>;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineState {
    Idle,
    Recording,
    Transcribing,
    Polishing,
    Outputting,
    Error,
}

/// User-tunable runtime config consumed by the pipeline. Persisted to disk so
/// choices (input device, language, model…) survive an app restart.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeConfig {
    pub llm: LlmConfig,
    pub output_mode: OutputMode,
    pub dictionary: Vec<String>,
    pub language: String,
    pub whisper_model: String,
    /// Preferred input device name; empty ⇒ follow the system default.
    pub input_device: String,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            llm: LlmConfig::default(),
            output_mode: OutputMode::default(),
            dictionary: Vec::new(),
            language: "auto".to_string(),
            whisper_model: "base".to_string(),
            input_device: String::new(),
        }
    }
}

pub struct PipelineHandle {
    app: AppHandle,
    /// Where downloaded ggml models live (app data dir).
    models_dir: PathBuf,
    /// Bundled base model shipped in resources (fallback for "base").
    bundled_base: PathBuf,
    /// JSON file the runtime config is persisted to / loaded from.
    config_path: PathBuf,
    /// Cached transcriber + the model size it was loaded from.
    transcriber: TranscriberSlot,
    config: Arc<Mutex<RuntimeConfig>>,
    recorder: Arc<Mutex<Option<AudioRecorder>>>,
    state: Arc<Mutex<PipelineState>>,
    /// True while a live (streaming) transcription loop should keep running.
    streaming: Arc<AtomicBool>,
    /// Serializes whisper inference so partial + final never run concurrently
    /// on the same WhisperContext.
    transcribe_lock: Arc<Mutex<()>>,
}

impl PipelineHandle {
    pub fn new(
        app: AppHandle,
        models_dir: PathBuf,
        bundled_base: PathBuf,
        config_path: PathBuf,
    ) -> Self {
        let config = Self::load_config(&config_path).unwrap_or_default();
        Self {
            app,
            models_dir,
            bundled_base,
            config_path,
            transcriber: Arc::new(Mutex::new(None)),
            config: Arc::new(Mutex::new(config)),
            recorder: Arc::new(Mutex::new(None)),
            state: Arc::new(Mutex::new(PipelineState::Idle)),
            streaming: Arc::new(AtomicBool::new(false)),
            transcribe_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Load persisted config from disk (None if absent or unreadable → defaults).
    fn load_config(path: &std::path::Path) -> Option<RuntimeConfig> {
        let data = std::fs::read_to_string(path).ok()?;
        match serde_json::from_str(&data) {
            Ok(cfg) => Some(cfg),
            Err(e) => {
                tracing::warn!("設定檔解析失敗,改用預設: {}", e);
                None
            }
        }
    }

    /// Persist the current config to disk (best-effort).
    fn save_config(&self) {
        let json = {
            let cfg = self.config.lock().unwrap();
            serde_json::to_string_pretty(&*cfg)
        };
        if let Ok(json) = json {
            if let Some(parent) = self.config_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = std::fs::write(&self.config_path, json) {
                tracing::warn!("設定存檔失敗: {}", e);
            }
        }
    }

    pub fn models_dir(&self) -> &std::path::Path {
        &self.models_dir
    }

    /// Resolve the file path for a given model size, falling back to the
    /// bundled base model when the size is "base" and nothing is downloaded.
    pub fn model_path(&self, size: &str) -> PathBuf {
        let p = self.models_dir.join(format!("ggml-{}.bin", size));
        if p.exists() {
            p
        } else if size == "base" {
            self.bundled_base.clone()
        } else {
            p
        }
    }

    /// Whether the model for `size` is available on disk.
    pub fn model_available(&self, size: &str) -> bool {
        self.model_path(size).exists()
    }

    pub fn update_config(&self, cfg: RuntimeConfig) {
        *self.config.lock().unwrap() = cfg;
        self.save_config();
    }

    pub fn snapshot_config(&self) -> RuntimeConfig {
        self.config.lock().unwrap().clone()
    }

    /// Eagerly load the whisper model so the first transcription isn't delayed
    /// by model loading. Safe to call on a background thread at startup.
    pub fn preload_model(&self) -> Result<()> {
        self.get_transcriber()?;
        tracing::info!("whisper 模型已預載");
        Ok(())
    }

    pub fn state(&self) -> PipelineState {
        *self.state.lock().unwrap()
    }

    pub fn recorder_level(&self) -> u32 {
        self.recorder
            .lock()
            .unwrap()
            .as_ref()
            .map(|r| r.level())
            .unwrap_or(0)
    }

    fn set_state(&self, s: PipelineState) {
        *self.state.lock().unwrap() = s;
        let _ = self.app.emit("pipeline:state", s);
        // Show the floating capsule while active, hide when idle.
        match s {
            PipelineState::Recording => self.show_capsule(),
            PipelineState::Idle => {
                if let Some(w) = self.app.get_webview_window("capsule") {
                    let _ = w.hide();
                }
            }
            _ => {}
        }
    }

    /// Show the capsule on whatever Space is active *right now*.
    ///
    /// Recording starts from the fn-key tap thread, and a capsule created on
    /// Space 1 otherwise stays there. We therefore (on the main thread):
    ///   1. `w.show()` so the transparent webview actually paints,
    ///   2. set `moveToActiveSpace` collection behavior,
    ///   3. `orderOut` + `orderFrontRegardless` to make the WindowServer
    ///      re-place the window on the current Space.
    ///
    /// `orderFrontRegardless` brings it forward WITHOUT making it key, so it does
    /// not steal focus from the app the user is typing into.
    fn show_capsule(&self) {
        #[cfg(target_os = "macos")]
        {
            let app = self.app.clone();
            let _ = app.clone().run_on_main_thread(move || {
                let Some(w) = app.get_webview_window("capsule") else {
                    return;
                };
                let _ = w.show();
                if let Ok(ns) = w.ns_window() {
                    use objc::{msg_send, sel, sel_impl};
                    let win = ns as *mut objc::runtime::Object;
                    let nil: *mut objc::runtime::Object = std::ptr::null_mut();
                    // canJoinAllSpaces (1<<0) | fullScreenAuxiliary (1<<8): appear
                    // on every Space INCLUDING a full-screen app's own Space. The
                    // orderOut→orderFront below forces the WindowServer to honor it.
                    let behavior: u64 = (1 << 0) | (1 << 8);
                    // NSScreenSaverWindowLevel (1000): high enough to float over a
                    // full-screen app's content (status level 25 sat below it).
                    let level: i64 = 1000;
                    unsafe {
                        let _: () = msg_send![win, setCollectionBehavior: behavior];
                        let _: () = msg_send![win, setLevel: level];
                        let _: () = msg_send![win, orderOut: nil];
                        let _: () = msg_send![win, orderFrontRegardless];
                        let on_active: bool = msg_send![win, isOnActiveSpace];
                        tracing::info!("show_capsule: onActiveSpace={}", on_active);
                    }
                }
            });
        }
        #[cfg(not(target_os = "macos"))]
        if let Some(w) = self.app.get_webview_window("capsule") {
            let _ = w.show();
        }
    }

    /// Load (or reuse) the whisper model matching the configured size.
    /// Reloads automatically when the user switches models.
    fn get_transcriber(&self) -> Result<Arc<Transcriber>> {
        let size = self.config.lock().unwrap().whisper_model.clone();
        let mut guard = self.transcriber.lock().unwrap();
        if let Some((t, cached)) = guard.as_ref() {
            if cached == &size {
                return Ok(t.clone());
            }
        }
        let path = self.model_path(&size);
        if !path.exists() {
            anyhow::bail!("whisper 模型「{}」尚未下載", size);
        }
        let t = Arc::new(Transcriber::load(&path)?);
        *guard = Some((t.clone(), size));
        Ok(t)
    }

    /// Begin recording. No-op if not idle.
    pub fn start(&self) -> Result<()> {
        if self.state() != PipelineState::Idle {
            return Ok(());
        }
        let device = self.config.lock().unwrap().input_device.clone();
        let rec = AudioRecorder::start(&device)?;
        *self.recorder.lock().unwrap() = Some(rec);
        // Refresh the whisper decoder's initial_prompt so it biases toward the
        // live personal dictionary and produces Traditional Chinese output.
        // Done here (not in stop()) so streaming partials also benefit.
        if let Ok(tr) = self.get_transcriber() {
            let cfg = self.config.lock().unwrap().clone();
            let words = self
                .app
                .try_state::<std::sync::Arc<crate::storage::Db>>()
                .map(|db| db.words())
                .filter(|w| !w.is_empty())
                .unwrap_or_else(|| cfg.dictionary.clone());
            tr.set_initial_prompt(&words);
        }
        #[cfg(target_os = "macos")]
        self.position_capsule();
        self.set_state(PipelineState::Recording);
        self.streaming.store(true, Ordering::Relaxed);
        self.spawn_partial_loop();
        Ok(())
    }

    /// Move the capsule just above the text caret (fallback: mouse cursor), so it
    /// floats at the user's input position instead of a fixed screen spot.
    #[cfg(target_os = "macos")]
    fn position_capsule(&self) {
        const CAPSULE_W: f64 = 240.0;
        const CAPSULE_H: f64 = 96.0;
        let pos = crate::caret::caret_screen_position().or_else(crate::caret::mouse_position);
        if let Some((x, y)) = pos {
            if let Some(w) = self.app.get_webview_window("capsule") {
                let cap_x = (x - CAPSULE_W / 2.0).max(0.0);
                let cap_y = (y - CAPSULE_H - 14.0).max(0.0);
                let _ = w.set_position(tauri::LogicalPosition::new(cap_x, cap_y));
            }
        }
    }

    /// While recording, transcribe the audio-so-far every ~1.5s and emit it as
    /// `pipeline:partial` for live capsule display. Inference is serialized via
    /// `transcribe_lock` so it never runs concurrently with the final pass.
    fn spawn_partial_loop(&self) {
        let streaming = self.streaming.clone();
        let recorder = self.recorder.clone();
        let transcriber_cell = self.transcriber.clone();
        let app = self.app.clone();
        let state = self.state.clone();
        let txlock = self.transcribe_lock.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(1500)).await;
                if !streaming.load(Ordering::Relaxed) {
                    break;
                }
                if *state.lock().unwrap() != PipelineState::Recording {
                    break;
                }
                let snap = match recorder.lock().unwrap().as_ref() {
                    Some(r) => r.snapshot(),
                    None => break,
                };
                if snap.len() < 16_000 {
                    continue; // less than ~1s of audio
                }
                let tr = transcriber_cell
                    .lock()
                    .unwrap()
                    .as_ref()
                    .map(|(t, _)| t.clone());
                let Some(tr) = tr else {
                    continue; // model not loaded yet
                };
                let app2 = app.clone();
                let lock = txlock.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let _guard = lock.lock().unwrap();
                    if let Ok(text) = tr.transcribe(&snap) {
                        if !text.trim().is_empty() {
                            let _ = app2.emit("pipeline:partial", text);
                        }
                    }
                })
                .await;
            }
        });
    }

    /// Immediately drop any live recorder, releasing the microphone without
    /// running transcribe/polish/output. Called on app quit so `app.exit()`
    /// (which does not unwind other threads) can't leave the mic held open.
    pub fn release_audio(&self) {
        self.streaming.store(false, Ordering::Relaxed);
        self.recorder.lock().unwrap().take();
    }

    /// Stop recording and run transcribe → polish → output.
    pub async fn stop(&self) -> Result<()> {
        // Stop the live partial loop before the final transcription pass.
        self.streaming.store(false, Ordering::Relaxed);
        let recorder = self.recorder.lock().unwrap().take();
        let Some(rec) = recorder else {
            return Ok(());
        };
        if self.state() != PipelineState::Recording {
            return Ok(());
        }

        match self.run(rec).await {
            Ok(()) => {}
            Err(e) => {
                tracing::error!("pipeline error: {}", e);
                let _ = self.app.emit("pipeline:error", e.to_string());
                self.set_state(PipelineState::Error);
                // Keep the error visible briefly before hiding the capsule.
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                self.set_state(PipelineState::Idle);
            }
        }
        Ok(())
    }

    async fn run(&self, rec: AudioRecorder) -> Result<()> {
        let t0 = std::time::Instant::now();
        self.set_state(PipelineState::Transcribing);
        let peak = rec.peak_level();
        let used_device = rec.device_name().to_string();
        let samples = rec.stop();
        if samples.len() < 1600 {
            // < 0.1s of audio — nothing meaningful was said.
            self.set_state(PipelineState::Idle);
            return Ok(());
        }

        // Silence guard (A): the device delivered (near-)zero signal. Warn, and
        // auto-fall-back to the built-in mic (B) when a different device was used
        // — covers a flaky Bluetooth mic or one grabbed by another app.
        const SILENCE_PEAK: u32 = 2;
        if peak < SILENCE_PEAK {
            let builtin = crate::audio::builtin_input_name();
            let msg = match &builtin {
                Some(b) if *b != used_device => {
                    self.config.lock().unwrap().input_device = b.clone();
                    self.save_config();
                    format!("未偵測到聲音(來源:{used_device}),已自動切換到「{b}」,請再說一次")
                }
                _ => format!("未偵測到聲音,請檢查麥克風或輸入裝置(目前:{used_device})"),
            };
            tracing::warn!("{}", msg);
            let _ = self.app.emit("pipeline:error", &msg);
            self.set_state(PipelineState::Error);
            tokio::time::sleep(Duration::from_secs(3)).await;
            self.set_state(PipelineState::Idle);
            return Ok(());
        }

        let transcriber = self.get_transcriber()?;
        let lang = self.config.lock().unwrap().language.clone();
        transcriber.set_language(&lang);
        let txlock = self.transcribe_lock.clone();
        let raw = tokio::task::spawn_blocking(move || {
            let _guard = txlock.lock().unwrap();
            transcriber.transcribe(&samples)
        })
        .await??;
        tracing::info!("STT 耗時 {} ms", t0.elapsed().as_millis());

        if raw.trim().is_empty() {
            self.set_state(PipelineState::Idle);
            return Ok(());
        }

        let cfg = self.config.lock().unwrap().clone();
        // Pull the live dictionary from the DB (falls back to config copy).
        let dictionary = self
            .app
            .try_state::<std::sync::Arc<Db>>()
            .map(|db| db.words())
            .filter(|w| !w.is_empty())
            .unwrap_or_else(|| cfg.dictionary.clone());

        let final_text = if cfg.llm.enabled && llm::is_running(&cfg.llm.base_url).await {
            self.set_state(PipelineState::Polishing);
            let app = self.app.clone();
            llm::polish(&cfg.llm, &raw, &dictionary, move |tok| {
                let _ = app.emit("pipeline:token", tok);
            })
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("polish failed, using raw text: {}", e);
                raw.clone()
            })
        } else {
            raw.clone()
        };

        self.set_state(PipelineState::Outputting);
        self.output(&final_text, cfg.output_mode).await?;
        let _ = self.app.emit("pipeline:result", &final_text);

        let total_ms = t0.elapsed().as_millis();
        tracing::info!("管線總耗時 {} ms", total_ms);

        // Persist to local history (with end-to-end latency).
        if let Some(db) = self.app.try_state::<std::sync::Arc<Db>>() {
            let _ = db.add_history(&raw, &final_text, Some(&lang), Some(total_ms as i64));
        }

        self.set_state(PipelineState::Idle);
        Ok(())
    }

    async fn output(&self, text: &str, preferred: OutputMode) -> Result<()> {
        // enigo on macOS calls HIToolbox TSM APIs that assert they run on the
        // main thread — dispatching from a worker thread crashes the process.
        // So all enigo work is marshalled onto the main thread.
        let mode = output::auto_mode(text, preferred);
        tracing::info!("輸出: 模式={:?} 內容={:?}", mode, text);
        let app = self.app.clone();
        match mode {
            OutputMode::Keyboard => {
                let t = text.to_string();
                app.run_on_main_thread(move || match output::type_text(&t) {
                    Ok(_) => tracing::info!("[main] type_text 完成"),
                    Err(e) => tracing::error!("[main] type_text 失敗: {}", e),
                })?;
            }
            OutputMode::Clipboard => {
                match self.app.clipboard().write_text(text.to_string()) {
                    Ok(_) => tracing::info!("剪貼簿已寫入"),
                    Err(e) => tracing::error!("剪貼簿寫入失敗: {}", e),
                }
                tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                // osascript paste runs in a subprocess — no main-thread requirement.
                match tokio::task::spawn_blocking(output::send_paste).await {
                    Ok(Ok(())) => tracing::info!("貼上(osascript)完成"),
                    Ok(Err(e)) => tracing::error!("貼上失敗: {}", e),
                    Err(e) => tracing::error!("貼上任務錯誤: {}", e),
                }
            }
        }
        Ok(())
    }
}
