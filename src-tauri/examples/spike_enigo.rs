//! M0 T0.3 — verify enigo can type Unicode (Chinese) text into the foreground app.
//! Gives you 3 seconds to focus a text field (e.g. Notes), then types.
//! Run: cargo run --example spike_enigo

use enigo::{Enigo, Keyboard, Settings};

fn main() -> anyhow::Result<()> {
    println!("Focus a text field now — typing in 3 seconds...");
    std::thread::sleep(std::time::Duration::from_secs(3));

    let mut enigo = Enigo::new(&Settings::default())?;
    // enigo .text() uses the OS unicode-paste path on macOS, which handles CJK.
    enigo.text("你好,這是 NT-Type 的中文輸入測試。")?;
    println!("done");
    Ok(())
}
