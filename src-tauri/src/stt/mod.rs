//! Local speech-to-text via whisper.cpp (whisper-rs binding).
//! Batch transcription: feed 16kHz mono f32 PCM, get text back.

use std::os::raw::c_int;
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

/// Holds a loaded whisper model. Created once, reused across transcriptions.
pub struct Transcriber {
    ctx: WhisperContext,
    /// "auto" for autodetect, or an ISO code like "zh" / "en".
    language: Mutex<String>,
    /// Optional initial_prompt for decoder biasing (hot-words, Traditional Chinese hint).
    initial_prompt: Mutex<String>,
}

impl Transcriber {
    /// Load a ggml model file (e.g. resources/models/ggml-base.bin).
    pub fn load(model_path: &Path) -> Result<Self> {
        let path = model_path
            .to_str()
            .context("model path is not valid UTF-8")?;
        let mut ctx_params = WhisperContextParameters::default();
        ctx_params.flash_attn(true);
        let ctx = WhisperContext::new_with_params(path, ctx_params)
            .context("failed to load whisper model")?;
        Ok(Self {
            ctx,
            language: Mutex::new("auto".to_string()),
            initial_prompt: Mutex::new(String::new()),
        })
    }

    pub fn set_language(&self, lang: &str) {
        *self.language.lock().unwrap() = lang.to_string();
    }

    /// Set decoder initial_prompt from the personal dictionary + Traditional Chinese hint.
    /// Words are space-joined; most-important words should be at the end (whisper 224-token limit).
    pub fn set_initial_prompt(&self, words: &[String]) {
        let prompt = if words.is_empty() {
            // Always include the Traditional Chinese hint even with no dictionary.
            "以下是繁體中文語音記錄。".to_string()
        } else {
            // Cap at 80 words to stay within the 224-token window; important words go last.
            let tail: Vec<&str> = words
                .iter()
                .rev()
                .take(80)
                .rev()
                .map(|s| s.as_str())
                .collect();
            format!("以下是繁體中文語音記錄。{}", tail.join(" "))
        };
        *self.initial_prompt.lock().unwrap() = prompt;
    }

    /// Transcribe 16kHz mono f32 samples into a single trimmed string.
    pub fn transcribe(&self, samples: &[f32]) -> Result<String> {
        let mut state = self.ctx.create_state()?;

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        let lang = self.language.lock().unwrap().clone();
        params.set_language(Some(&lang));
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_translate(false);
        // Voice input is always a fresh utterance — no cross-sentence context.
        params.set_no_context(true);
        // Short voice clips need only a single output segment.
        params.set_single_segment(true);
        // Decoder runs on CPU even with Metal; cap threads to avoid context-switch overhead.
        let n_threads = (std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4) as c_int)
            .min(4);
        params.set_n_threads(n_threads);
        // Bias decoder toward known hot-words and Traditional Chinese output.
        let prompt = self.initial_prompt.lock().unwrap().clone();
        if !prompt.is_empty() {
            params.set_initial_prompt(&prompt);
        }

        state.full(params, samples).context("whisper inference failed")?;

        let n = state.full_n_segments()?;
        let mut out = String::new();
        for i in 0..n {
            out.push_str(&state.full_get_segment_text(i)?);
        }
        Ok(strip_non_speech(&out))
    }
}

/// Remove whisper non-speech annotations like [BLANK_AUDIO], [Music], [音樂],
/// 【...】 — these are model markers, not user speech, and must not be typed out.
fn strip_non_speech(text: &str) -> String {
    let mut out = String::new();
    let mut depth: i32 = 0;
    for c in text.chars() {
        match c {
            '[' | '【' => depth += 1,
            ']' | '】' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::strip_non_speech;

    #[test]
    fn strips_blank_audio_marker() {
        assert_eq!(strip_non_speech("[BLANK_AUDIO]"), "");
        assert_eq!(strip_non_speech("[_BLANK_AUDIO_]"), "");
        assert_eq!(strip_non_speech("  [BLANK_AUDIO]  "), "");
    }

    #[test]
    fn strips_inline_markers_keeps_speech() {
        assert_eq!(strip_non_speech("你好[Music]世界"), "你好世界");
        assert_eq!(strip_non_speech("【音樂】今天天氣不錯"), "今天天氣不錯");
    }

    #[test]
    fn keeps_plain_speech() {
        assert_eq!(strip_non_speech("幫我分析專案結構"), "幫我分析專案結構");
    }
}
