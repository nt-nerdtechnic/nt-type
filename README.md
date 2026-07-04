<h1 align="center">NT-Type</h1>

<p align="center">
  完全本地化的 AI 語音輸入工具 —— 說話,得到潤飾後的文字,直接輸入到任何 App。
</p>

<p align="center">
  按一個快捷鍵、自然說話,NT-Type 在<strong>本機</strong>完成語音辨識與 AI 潤飾,<br/>
  再把結果直接輸入到游標所在位置。語音永不離開你的電腦。
</p>

---

## 為什麼選 NT-Type?

對標 [Typeless](https://www.typeless.com/),但**全程本地、隱私至上**:

| | NT-Type | Typeless | macOS 內建聽寫 |
|---|---|---|---|
| AI 文字潤飾 | ✅ 本地 Ollama | ✅ 雲端 | ❌ |
| 語音辨識 | ✅ 本地 whisper | 雲端 | Apple |
| 完全離線可用 | ✅ | ❌ | 部分 |
| 隱私(零外流) | ✅ 預設零網路 | 宣稱不留存 | — |
| 輸入到任何 App | ✅ | ✅ | ✅ |
| 開源 | ✅ MIT | ❌ | ❌ |
| 自訂詞典 | ✅ | ✅ | ❌ |

## 功能

- 🎙️ 全域快捷鍵錄音(⌘⇧D,toggle 模式)
- 💊 浮動膠囊:即時波形 + 狀態 + 潤飾串流顯示
- 🗣️ 本地語音辨識:whisper.cpp(tiny / base / small / medium,可 app 內下載)
- 🤖 本地 AI 潤飾:Ollama(去口頭禪、修自我更正、加標點),可關閉
- ⌨️ 輸出方式:剪貼簿貼上(中文穩定)或鍵盤模擬
- 📖 個人詞典:專有名詞正確寫法
- 📜 本地歷史:列表 / 搜尋 / 複製,只存本機
- 🌗 深色 / 淺色自動
- 🚀 系統匣常駐

## 隱私

- **預設零網路外流**:whisper 與 Ollama 皆在本機執行
- 不需帳號、無遙測
- 語音、文字、歷史全部留在你的機器

## 技術棧

Tauri 2 · Rust(cpal 錄音 / whisper-rs / enigo / rusqlite)· React 19 + TypeScript · Ollama

## 安裝

> NT-Type 是未簽章的開源應用,安裝時 macOS Gatekeeper 可能提示「已損毀」,這是正常的。

下載 `.dmg` 安裝後,若無法開啟,執行:

```bash
xattr -cr /Applications/NT-Type.app
```

接著正常開啟即可。

### 必要條件

- **Ollama**(選用,啟用潤飾才需要):從 [ollama.com](https://ollama.com) 安裝後執行
  ```bash
  ollama pull qwen2   # 或 llama3 / gemma4 等中文佳的模型
  ```
- whisper 模型:首次啟動可在「設定 → 辨識模型」中下載

## 開發

### 前置需求

- [Node.js](https://nodejs.org/) 20+
- [Rust](https://rustup.rs/)(stable)
- Xcode Command Line Tools、cmake(編譯 whisper.cpp)

### 開始

```bash
npm install
npm run tauri dev      # 開發模式
npm run tauri build    # 打包 .dmg / .app
npm run build          # 僅前端
cargo test --lib --manifest-path src-tauri/Cargo.toml   # 後端測試
```

## 使用

1. 啟動後完成 onboarding(授予「輔助使用」權限、確認 AI 引擎)
2. 在任何 App 的輸入框,按 **⌘⇧D** 開始錄音
3. 說話,再按一次 **⌘⇧D** 結束
4. 文字會自動辨識、潤飾,輸入到游標處

## 授權

MIT
