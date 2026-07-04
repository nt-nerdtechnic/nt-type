//! Inject text into the foreground app's cursor position.
//! Two strategies: keyboard simulation (enigo) or clipboard paste.
//! For non-ASCII (CJK), clipboard paste is the reliable path.

use anyhow::Result;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    /// Type each character via simulated key events.
    /// Direct typing works in terminals/IDEs (which often ignore Cmd+V)
    /// as well as normal apps, so it's the more universal default.
    #[default]
    Keyboard,
    /// Put text on the clipboard and simulate Cmd+V.
    Clipboard,
}

/// Maximum chars per enigo.text() call to avoid input-buffer overflow.
const TYPE_CHUNK: usize = 80;

/// Type text via enigo's unicode path (handles CJK). Works in terminals and
/// IDE consoles where clipboard Cmd+V is unreliable. Newlines are sent as
/// Return key presses.
pub fn type_text(text: &str) -> Result<()> {
    let mut enigo = Enigo::new(&Settings::default())?;
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            enigo.key(Key::Return, Direction::Click)?;
        }
        if !line.is_empty() {
            let chars: Vec<char> = line.chars().collect();
            for chunk in chars.chunks(TYPE_CHUNK) {
                let s: String = chunk.iter().collect();
                enigo.text(&s)?;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    }
    Ok(())
}

/// Simulate the paste shortcut. The caller must put the text on the clipboard first.
///
/// On macOS, enigo's CGEventPost Cmd+V is unreliable — events are often silently
/// dropped even with Accessibility granted. We instead drive paste via osascript
/// (AppleScript → System Events), the approach proven in opentypeless. This needs
/// the Automation permission (macOS prompts for it on first use).
pub fn send_paste() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("osascript")
            .args([
                "-e",
                r#"tell application "System Events" to keystroke "v" using command down"#,
            ])
            .status()?;
        if !status.success() {
            anyhow::bail!("osascript paste failed: {:?}", status.code());
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut enigo = Enigo::new(&Settings::default())?;
        enigo.key(Key::Control, Direction::Press)?;
        enigo.key(Key::Unicode('v'), Direction::Click)?;
        enigo.key(Key::Control, Direction::Release)?;
        Ok(())
    }
}

/// Resolve the output strategy. We now respect the user's choice for all text
/// (direct typing handles CJK fine via the unicode path), instead of forcing
/// clipboard for non-ASCII as before.
pub fn auto_mode(_text: &str, preferred: OutputMode) -> OutputMode {
    preferred
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_mode_respects_user_choice() {
        assert_eq!(auto_mode("hello", OutputMode::Keyboard), OutputMode::Keyboard);
        assert_eq!(auto_mode("hello", OutputMode::Clipboard), OutputMode::Clipboard);
    }

    #[test]
    fn auto_mode_keeps_keyboard_for_cjk() {
        // CJK now stays in keyboard mode — unicode typing handles it.
        assert_eq!(auto_mode("你好", OutputMode::Keyboard), OutputMode::Keyboard);
    }

    #[test]
    fn default_mode_is_keyboard() {
        assert_eq!(OutputMode::default(), OutputMode::Keyboard);
    }
}
