# NT-Type 技術計劃 (Technical Plan)

> 本文件描述「怎麼做」(HOW):架構、技術選型、模組設計、關鍵風險。
> 版本:0.1.0 ｜ 對應規格:`01-spec.md`

## 1. 整體架構

沿用 `opentypeless-main` 的 **Tauri 2** 架構,但 UI 精簡、AI 管線改為**全本地**。

```
┌─────────────────────────────────────────────────────────┐
│  前端 (React + TS + Vite) — 精簡 UI                       │
│  - 膠囊 Capsule(狀態/波形)  - 設定  - 歷史  - 權限引導    │
│        ▲ Tauri events            │ Tauri commands         │
└────────┼─────────────────────────┼────────────────────────┘
         │                          ▼
┌─────────────────────────────────────────────────────────┐
│  後端 (Rust / Tauri core)                                 │
│  hotkey → audio(cpal) → stt(whisper-rs) →                 │
│           llm(Ollama HTTP) → output(enigo/clipboard)      │
│  pipeline.rs 統籌狀態機 ｜ storage(SQLite) 歷史/詞典      │
└─────────────────────────────────────────────────────────┘
         │ 本機程序                  │ localhost:11434
         ▼                          ▼
   whisper.cpp 模型(ggml)      Ollama(本機 LLM)
```

**關鍵設計決策**:STT 改為**錄完再辨識**(批次)而非串流。原因:whisper.cpp 是批次模型,串流辨識複雜度高;對齊 Typeless 體驗,放開快捷鍵後辨識整段即可。LLM 潤飾階段才做**串流輸出**(體感快)。

## 2. 技術選型與理由

| 模組 | 選型 | 理由 |
|---|---|---|
| 桌面框架 | Tauri 2 (`=2.x`) | 對齊參考專案;Rust 後端適合做系統輸入與本地模型綁定 |
| 前端 | React 19 + Vite + Tailwind + Zustand | 對齊參考專案,降低學習/移植成本 |
| 錄音 | `cpal` | 跨平台音訊擷取,參考專案已驗證 |
| STT | `whisper-rs`(whisper.cpp 綁定) | 本地、離線、Apple Silicon 有 Metal 加速;Rust 直接綁定免額外程序 |
| LLM 潤飾 | Ollama via `reqwest`(HTTP `/api/chat`,stream) | 本機跑、模型可換、有串流 API;不需自行管理模型載入 |
| 系統輸入 | `enigo` + `tauri-plugin-clipboard-manager` | 對齊參考專案的鍵盤模擬 + 剪貼簿兩種輸出 |
| 全域快捷鍵 | `tauri-plugin-global-shortcut` | 對齊參考專案 |
| 本地儲存 | `rusqlite`(bundled) | 歷史 + 詞典,對齊參考專案 schema |
| 狀態管理 | Zustand | 對齊參考專案 |

## 3. 後端模組設計 (`src-tauri/src/`)

```
lib.rs            Tauri 啟動、command 註冊、tray、權限快取
pipeline.rs       核心狀態機:Idle→Recording→Transcribing→Polishing→Outputting
hotkey.rs         全域快捷鍵解析與註冊(hold / toggle)
audio/            cpal 錄音、音量取樣(膠囊波形用)、輸出 16kHz mono PCM/WAV
stt/              whisper-rs 封裝:載入 ggml 模型、辨識 PCM → 文字
llm/              Ollama client:/api/chat 串流潤飾;prompt 組裝(含詞典)
                  潤飾可關(passthrough)
output/           enigo 鍵盤模擬 + 剪貼簿兩種輸出策略
storage/          SQLite:history、dictionary(沿用參考專案 schema)
commands/         前端可呼叫的 Tauri commands(config/history/dictionary/stt/llm/misc)
error.rs          統一錯誤型別與前端可讀訊息
permissions.rs    macOS Accessibility / 麥克風 權限檢查與請求(從 pipeline 抽出)
```

**對 `opentypeless-main` 的取捨**:
- ✅ 直接借鑑:`pipeline.rs` 狀態機、`output/`(enigo+clipboard)、`audio/`、`storage/` schema、`hotkey.rs`、膠囊 UI 元件結構。
- 🔁 改寫:`stt/`(雲端 provider → whisper-rs 本地)、`llm/`(雲端 provider → Ollama 本地)。
- ❌ 移除:`stt/cloud.rs`、`llm/cloud.rs`、better-auth、`SessionTokenStore`、`UpgradePage`、付費 / 帳號相關。

## 4. 前端結構 (`src/`,精簡版)

```
App.tsx                 路由:主視窗 vs 膠囊視窗(依 window label 分流)
components/
  Capsule/              膠囊:Idle/Recording/Transcribing/Polishing/Error + Waveform
  Settings/             General(快捷鍵/模式/輸出) / Stt(whisper模型) / Llm(Ollama) / Dictionary
  History/              歷史列表 + 搜尋
  Onboarding/           權限引導 + 模型下載/檢查 + 模式選擇
hooks/                  useRecording / useTauriEvents / useTheme
stores/                 appStore(config/state)
lib/                    tauri(command 封裝) / constants
```

UI 精簡原則:不做多語系 i18n(先 zh/en 介面文字直接寫死或單一語系)、不做主題切換以外的視覺裝飾、設定項只留 spec 所列。

## 5. 本地模型整備策略

### whisper.cpp 模型 (O-1)
- 模型檔(ggml,`base`≈140MB / `small`≈460MB / `medium`≈1.5GB)。
- **建議方案**:onboarding 時提供「下載」按鈕,由 app 從 Hugging Face 官方 ggml repo 下載到 app data 目錄;同時允許進階使用者手動指定路徑。
- 預設模型:`small`(中英平衡);Apple Silicon 啟用 Metal。

### Ollama
- 不由 app 安裝 Ollama(避免複雜度);onboarding 偵測 `http://localhost:11434` 是否在跑,給出安裝指引連結。
- 預設潤飾模型建議:`qwen2.5:7b`(中英佳)或 `llama3.1:8b`;使用者可改。
- 偵測模型是否已 pull,未有則提示 `ollama pull <model>`。

## 6. 關鍵流程時序(US-1)

1. 按快捷鍵 → `hotkey` 觸發 → `pipeline.start()` → 狀態 Recording,顯示膠囊。
2. `audio` 以 16kHz mono 擷取;每 ~50ms 回報音量給膠囊波形。
3. 放開/再按 → 停止擷取 → 狀態 Transcribing。
4. `stt` 用 whisper-rs 辨識 PCM → 原始文字。
5. 若潤飾開啟 → 狀態 Polishing → `llm` 呼叫 Ollama `/api/chat`(stream),組 prompt(系統指示去填充詞/修標點 + 詞典);否則跳過。
6. 狀態 Outputting → `output` 將文字串流送出(enigo 逐段打字 或 剪貼簿一次貼上)。
7. 寫入 `storage` 歷史 → 回 Idle,隱藏膠囊。
8. 任一步 Err → Error 狀態(膠囊顯示)→ 短暫後回 Idle。

## 7. 主要風險與對策

| 風險 | 影響 | 對策 |
|---|---|---|
| whisper-rs 編譯 / Metal 整合在 macOS 出問題 | 阻塞核心 | **M0 先做技術驗證(spike)**:最小程式跑通「WAV→文字」再繼續 |
| 模型體積大、首次體驗差 | 留存 | onboarding 下載 + 進度條;預設 small |
| Ollama 未安裝/未啟動 | 潤飾不可用 | 偵測 + 指引;潤飾可關,STT 仍可單獨用 |
| macOS Accessibility 權限未授予 → 打字無效 | 核心失效 | 啟動即檢查 `AXIsProcessTrusted`,引導開啟(參考專案已有做法) |
| enigo 對中文/Unicode 輸入相容性 | 中文輸出亂碼 | 對非 ASCII 優先走**剪貼簿貼上**策略;鍵盤模擬作為備選 |
| 端到端延遲過高 | 體驗差 | 模型大小可調;潤飾可關;串流輸出 |

## 8. 里程碑(對應 `03-tasks.md`)

- **M0 技術驗證**:whisper-rs 跑通 WAV→文字;Ollama 串流潤飾跑通;enigo 在 macOS 真打字成功。
- **M1 最小閉環**:快捷鍵→錄音→本地辨識→輸出文字(US-1, US-2, US-6)。
- **M2 智慧潤飾**:Ollama 潤飾 + 串流 + 詞典(US-4, US-5, US-8)。
- **M3 體驗完善**:膠囊 UI、設定、歷史、模型管理、onboarding(US-3, US-7, US-9, US-10)。
- **M4 打磨**:錯誤處理、效能、權限流程、打包簽章(NFR)。

## 9. 驗收 / 驗證方式

- Rust:對 prompt 組裝、詞典套用、輸出策略選擇等純邏輯寫單元測試(對齊參考專案測試風格)。
- 前端:Vitest + Testing Library 測膠囊狀態與設定表單。
- 端到端:M1/M2 各有一條「人工冒煙腳本」(在 Notes 中實測一句中文+一句英文)。
- 隱私驗證:M1 完成後拔網路線實測核心流程仍可用。
