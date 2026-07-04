//! NT-Type — local-first AI voice input.

pub mod audio;
pub mod llm;
pub mod output;
pub mod pipeline;
pub mod storage;
pub mod stt;

#[cfg(target_os = "macos")]
mod fn_key;

#[cfg(target_os = "macos")]
mod caret;

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use llm::LlmConfig;
use output::OutputMode;
use pipeline::{PipelineHandle, PipelineState, RuntimeConfig};
use storage::{Db, DictEntry, HistoryEntry};

/// Config shape exchanged with the frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ConfigDto {
    output_mode: OutputMode,
    polish_enabled: bool,
    ollama_url: String,
    ollama_model: String,
    language: String,
    dictionary: Vec<String>,
    whisper_model: String,
    input_device: String,
}

impl From<&RuntimeConfig> for ConfigDto {
    fn from(c: &RuntimeConfig) -> Self {
        Self {
            output_mode: c.output_mode,
            polish_enabled: c.llm.enabled,
            ollama_url: c.llm.base_url.clone(),
            ollama_model: c.llm.model.clone(),
            language: c.language.clone(),
            dictionary: c.dictionary.clone(),
            whisper_model: c.whisper_model.clone(),
            input_device: c.input_device.clone(),
        }
    }
}

impl From<ConfigDto> for RuntimeConfig {
    fn from(d: ConfigDto) -> Self {
        Self {
            llm: LlmConfig {
                base_url: d.ollama_url,
                model: d.ollama_model,
                enabled: d.polish_enabled,
            },
            output_mode: d.output_mode,
            dictionary: d.dictionary,
            language: d.language,
            whisper_model: d.whisper_model,
            input_device: d.input_device,
        }
    }
}

/// Available whisper model sizes, reported to the frontend.
#[derive(Debug, Clone, Serialize)]
struct WhisperModelInfo {
    size: String,
    downloaded: bool,
    mb: u32,
}

const WHISPER_MODELS: &[(&str, u32)] =
    &[("tiny", 75), ("base", 142), ("small", 466), ("medium", 1500)];

// ─── Commands ───

#[tauri::command]
fn check_accessibility() -> bool {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "ApplicationServices", kind = "framework")]
        extern "C" {
            fn AXIsProcessTrusted() -> u8;
        }
        unsafe { AXIsProcessTrusted() != 0 }
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Build identity baked at compile time (see build.rs) so the UI can show
/// exactly which build is running — distinguishing a fresh build from a stale one.
#[derive(Debug, Clone, Serialize)]
struct VersionInfo {
    hash: String,
    built_unix: u64,
}

#[tauri::command]
fn app_version() -> VersionInfo {
    VersionInfo {
        hash: env!("NT_GIT_HASH").to_string(),
        built_unix: env!("NT_BUILD_UNIX").parse().unwrap_or(0),
    }
}

#[tauri::command]
fn request_accessibility() {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .spawn();
    }
}

#[tauri::command]
fn start_recording(pipeline: State<'_, Arc<PipelineHandle>>) -> Result<(), String> {
    pipeline.start().map_err(|e| e.to_string())
}

#[tauri::command]
async fn stop_recording(pipeline: State<'_, Arc<PipelineHandle>>) -> Result<(), String> {
    pipeline.stop().await.map_err(|e| e.to_string())
}

#[tauri::command]
fn pipeline_state(pipeline: State<'_, Arc<PipelineHandle>>) -> PipelineState {
    pipeline.state()
}

#[tauri::command]
fn audio_level(pipeline: State<'_, Arc<PipelineHandle>>) -> u32 {
    pipeline.recorder_level()
}

#[tauri::command]
fn get_config(pipeline: State<'_, Arc<PipelineHandle>>) -> ConfigDto {
    ConfigDto::from(&pipeline.snapshot_config())
}

#[tauri::command]
fn set_config(pipeline: State<'_, Arc<PipelineHandle>>, config: ConfigDto) {
    pipeline.update_config(config.into());
}

/// Names of all available microphone input devices, for the Settings picker.
#[tauri::command]
fn list_input_devices() -> Vec<String> {
    audio::input_device_names()
}

#[tauri::command]
async fn check_ollama(url: String) -> bool {
    llm::is_running(&url).await
}

#[tauri::command]
async fn list_ollama_models(url: String) -> Vec<String> {
    llm::list_models(&url).await.unwrap_or_default()
}

/// (Re)start the fn-hold event tap — call after Accessibility is granted.
#[tauri::command]
fn enable_fn_hold(_pipeline: State<'_, Arc<PipelineHandle>>) {
    #[cfg(target_os = "macos")]
    fn_key::start_listener(_pipeline.inner().clone());
}

#[tauri::command]
fn history_list(db: State<'_, Arc<Db>>, limit: Option<i64>) -> Result<Vec<HistoryEntry>, String> {
    db.list_history(limit.unwrap_or(100)).map_err(|e| e.to_string())
}

#[tauri::command]
fn history_search(db: State<'_, Arc<Db>>, query: String) -> Result<Vec<HistoryEntry>, String> {
    db.search_history(&query, 100).map_err(|e| e.to_string())
}

#[tauri::command]
fn history_delete(db: State<'_, Arc<Db>>, id: i64) -> Result<(), String> {
    db.delete_history(id).map_err(|e| e.to_string())
}

#[tauri::command]
fn dict_list(db: State<'_, Arc<Db>>) -> Result<Vec<DictEntry>, String> {
    db.list_words().map_err(|e| e.to_string())
}

#[tauri::command]
fn dict_add(
    db: State<'_, Arc<Db>>,
    word: String,
    pronunciation: Option<String>,
) -> Result<(), String> {
    db.add_word(&word, pronunciation.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn dict_delete(db: State<'_, Arc<Db>>, id: i64) -> Result<(), String> {
    db.delete_word(id).map_err(|e| e.to_string())
}

#[tauri::command]
fn whisper_models(pipeline: State<'_, Arc<PipelineHandle>>) -> Vec<WhisperModelInfo> {
    WHISPER_MODELS
        .iter()
        .map(|(size, mb)| WhisperModelInfo {
            size: size.to_string(),
            downloaded: pipeline.model_available(size),
            mb: *mb,
        })
        .collect()
}

#[tauri::command]
async fn download_whisper_model(
    app: AppHandle,
    pipeline: State<'_, Arc<PipelineHandle>>,
    size: String,
) -> Result<(), String> {
    let dir = pipeline.models_dir().to_path_buf();
    download_model(app, dir, &size)
        .await
        .map_err(|e| e.to_string())
}

/// Stream-download a ggml model from Hugging Face, emitting progress events.
async fn download_model(
    app: AppHandle,
    dir: std::path::PathBuf,
    size: &str,
) -> anyhow::Result<()> {
    use futures_util::StreamExt;
    use std::io::Write;

    std::fs::create_dir_all(&dir)?;
    let url = format!(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{}.bin",
        size
    );
    let dest = dir.join(format!("ggml-{}.bin", size));
    let tmp = dir.join(format!("ggml-{}.bin.part", size));

    let resp = reqwest::Client::new().get(&url).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("下載失敗:HTTP {}", resp.status());
    }
    let total = resp.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(&tmp)?;
    let mut downloaded = 0u64;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        file.write_all(&chunk)?;
        downloaded += chunk.len() as u64;
        let pct = if total > 0 {
            (downloaded * 100 / total) as u32
        } else {
            0
        };
        let _ = app.emit("model:download", serde_json::json!({"size": size, "pct": pct}));
    }
    file.flush()?;
    std::fs::rename(&tmp, &dest)?;
    let _ = app.emit(
        "model:download",
        serde_json::json!({"size": size, "pct": 100, "done": true}),
    );
    Ok(())
}

// ─── Setup ───

/// Resolve the bundled whisper model, falling back to the dev resources dir.
fn resolve_model_path(app: &tauri::AppHandle) -> PathBuf {
    if let Ok(p) = app
        .path()
        .resolve("resources/models/ggml-base.bin", tauri::path::BaseDirectory::Resource)
    {
        if p.exists() {
            return p;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/models/ggml-base.bin")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "nt_type_lib=info".into()),
        )
        .init();

    // Toggle hotkey: Cmd+Shift+D (press once to start, again to stop).
    let toggle = Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyD);

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, sc, event| {
                    if sc != &toggle {
                        return;
                    }
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let p = app.state::<Arc<PipelineHandle>>().inner().clone();
                    match p.state() {
                        PipelineState::Idle => {
                            if let Err(e) = p.start() {
                                tracing::error!("start failed: {}", e);
                            }
                        }
                        PipelineState::Recording => {
                            tauri::async_runtime::spawn(async move {
                                let _ = p.stop().await;
                            });
                        }
                        _ => {}
                    }
                })
                .build(),
        )
        .setup(move |app| {
            // Run as a menubar/background agent — no Dock icon, lives in the tray.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let db_path = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("nttype.db");
            let db = Arc::new(Db::open(&db_path).expect("failed to open database"));
            app.manage(db);

            let bundled_base = resolve_model_path(app.handle());
            let app_data = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from("."));
            let models_dir = app_data.join("models");
            let config_path = app_data.join("config.json");
            tracing::info!(
                "bundled base: {} | models dir: {}",
                bundled_base.display(),
                models_dir.display()
            );
            let pipeline = Arc::new(PipelineHandle::new(
                app.handle().clone(),
                models_dir,
                bundled_base,
                config_path,
            ));
            // fn-hold (Typeless-style): press fn to record, release to process.
            #[cfg(target_os = "macos")]
            fn_key::start_listener(pipeline.clone());

            // Warm up models at startup to eliminate first-use latency
            // (Ollama cold start was ~10s; whisper model load adds more).
            {
                let cfg = LlmConfig::default();
                tauri::async_runtime::spawn(async move {
                    let _ = llm::warm_up(&cfg).await;
                });
                let p = pipeline.clone();
                std::thread::spawn(move || {
                    if let Err(e) = p.preload_model() {
                        tracing::warn!("whisper 預載失敗: {}", e);
                    }
                });
            }

            app.manage(pipeline);
            app.global_shortcut().register(toggle)?;

            // Capsule must follow the user across Spaces / full-screen apps,
            // otherwise it stays on the Space where it was created and the user
            // sees nothing after swiping to another desktop.
            #[cfg(target_os = "macos")]
            if let Some(capsule) = app.get_webview_window("capsule") {
                let _ = capsule.set_visible_on_all_workspaces(true);
                if let Ok(ns_window) = capsule.ns_window() {
                    use objc::runtime::{Class, Object};
                    use objc::{msg_send, sel, sel_impl};
                    extern "C" {
                        fn object_setClass(obj: *mut Object, cls: *const Class) -> *const Class;
                    }
                    let win = ns_window as *mut Object;
                    unsafe {
                        // Morph the capsule's NSWindow into a non-activating NSPanel.
                        // A plain background-app NSWindow cannot enter another app's
                        // full-screen Space even with fullScreenAuxiliary; a
                        // non-activating panel can float over it. NSPanel is an
                        // NSWindow subclass, so Tauri's window handling still works.
                        if let Some(panel_cls) = Class::get("NSPanel") {
                            object_setClass(win, panel_cls as *const Class);
                            let style: u64 = msg_send![win, styleMask];
                            // NSWindowStyleMaskNonactivatingPanel = 1 << 7.
                            let _: () = msg_send![win, setStyleMask: style | (1u64 << 7)];
                            let _: () = msg_send![win, setFloatingPanel: true];
                            let _: () = msg_send![win, setBecomesKeyOnlyIfNeeded: true];
                        }
                        // canJoinAllSpaces | fullScreenAuxiliary (re-asserted on each
                        // show in pipeline.rs).
                        let behavior: u64 = (1 << 0) | (1 << 8);
                        let _: () = msg_send![win, setCollectionBehavior: behavior];
                    }
                }
            }

            // System tray with show / quit menu.
            let show = MenuItem::with_id(app, "show", "顯示 NT-Type", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "結束", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let _tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("NT-Type — 按 ⌘⇧D 開始語音輸入")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the main window hides it to the menubar instead of quitting.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            check_accessibility,
            app_version,
            request_accessibility,
            start_recording,
            stop_recording,
            pipeline_state,
            audio_level,
            get_config,
            set_config,
            check_ollama,
            list_ollama_models,
            list_input_devices,
            enable_fn_hold,
            history_list,
            history_search,
            history_delete,
            dict_list,
            dict_add,
            dict_delete,
            whisper_models,
            download_whisper_model,
        ])
        .build(tauri::generate_context!())
        .expect("error while building NT-Type")
        .run(|app_handle, event| {
            // Any quit path (tray, Cmd+Q, Dock) lands here. `app.exit()` does not
            // unwind other threads, so without this the mic can stay held open
            // if the app quits mid-recording.
            if let tauri::RunEvent::Exit = event {
                if let Some(p) = app_handle.try_state::<Arc<PipelineHandle>>() {
                    p.release_audio();
                }
            }
        });
}
