//! M0 T0.2 — verify streaming text polish via local Ollama /api/chat.
//! Run: cargo run --example spike_ollama -- <model>   (default model: qwen2.5)

use futures_util::StreamExt;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let model = std::env::args().nth(1).unwrap_or_else(|| "qwen2.5".to_string());
    let raw = "嗯 那個 我想說的是 呃 我們明天 不對 是後天要開會 你知道嗎";

    let body = serde_json::json!({
        "model": model,
        "stream": true,
        "messages": [
            { "role": "system", "content": "你是文字潤飾助手。移除口頭禪與填充詞(嗯、呃、那個、你知道嗎),修正自我更正(只保留最終意圖),補上正確標點,輸出通順書面中文。只輸出潤飾後的文字,不要解釋。" },
            { "role": "user", "content": raw }
        ]
    });

    let client = reqwest::Client::new();
    let resp = client
        .post("http://localhost:11434/api/chat")
        .json(&body)
        .send()
        .await?;

    println!("status: {}", resp.status());
    print!("POLISHED: ");
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        for line in chunk.split(|&b| b == b'\n') {
            if line.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(line) {
                if let Some(tok) = v["message"]["content"].as_str() {
                    print!("{}", tok);
                    use std::io::Write;
                    std::io::stdout().flush().ok();
                }
            }
        }
    }
    println!();
    Ok(())
}
