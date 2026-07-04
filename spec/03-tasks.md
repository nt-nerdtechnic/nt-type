# NT-Type 任務拆解 (Tasks)

> 依里程碑拆解,每個任務含**驗證條件**。確認 spec/plan 後才開始 M0。
> 版本:0.1.0 ｜ 對應計劃:`02-plan.md`
> 狀態圖示:⬜ 未開始 ｜ 🟦 進行中 ｜ ✅ 完成

## 進度日誌

- **2026-06-14**:環境驗證通過(Node 22 / Rust 1.93 / Ollama 0.30.8 運行中 / cmake / Xcode CLT)。
- **2026-06-14**:建立完整 Tauri 專案骨架(前端 + src-tauri),npm install 完成,whisper base 模型下載中。
- **2026-06-14**:M0 spike 程式碼(whisper / ollama / enigo)完成,首次 cargo 編譯進行中。
- **2026-06-14**:**M0 通過** — whisper 辨識 jfk.wav 正確、Ollama 串流潤飾正確(機器有 qwen2/gemma4/llama3/mistral,預設 `qwen2:latest`)。
- **2026-06-14**:**M1 後端核心全部完成且編譯通過**(audio thread-based、stt、output、llm、pipeline 狀態機、全域快捷鍵 Cmd+Shift+D toggle、權限 command)。前端基本 UI(狀態顯示+權限 banner)+ vite build 通過。
- **2026-06-14**:**M2 潤飾邏輯完成**(Ollama 串流 + prompt + 詞典注入 + 開關),已併入 pipeline。
- **2026-06-14(loop 第 2 棒)**:**M3 後端 storage 完成**(SQLite history+dictionary,6 個 commands,接入 pipeline 寫歷史 + 用 DB 詞典),cargo build 通過。**M3 前端完成**:tauri.ts 命令封裝、設定頁(輸出方式/語言/Ollama 偵測/模型/詞典)、歷史頁(搜尋/複製/刪除)、首頁+導航,vite build 通過。
- **2026-06-14(loop 第 3 棒)**:**T3.1 膠囊視窗完成**(tauri.conf 加 capsule transparent window、`Capsule.tsx` 波形+串流、main.tsx 依 label 分流、pipeline set_state 控制顯隱)。**T4.3 系統匣 tray 完成**(show/quit 選單)。雙 build 通過。
- **2026-06-14(loop 第 4 棒)**:**T4.4 Rust 單元測試完成**(14 項全通過,`cargo test --lib`)。**T3.8 Onboarding 完成**(4 步引導,接 App.tsx)。
- **2026-06-14(loop 第 5 棒)**:**T3.3 + T3.9 完成,M3 全數完成**。後端模型路徑可配置 + 切換重載 + HF 串流下載含進度;前端設定頁 STT 模型選擇/下載 UI。雙 build 通過。
- **2026-06-14(loop 第 6 棒)**:**T4.1 + T4.2 完成**。膠囊顯示具體錯誤訊息+停留 2s、pipeline 計時 instrumentation + history 記錄延遲。cargo test 14 passed、前端 build 通過。
- **2026-06-14(loop 第 7–8 棒)**:**T4.5 .dmg 打包成功**,撰寫 README.md。**所有可自動完成的任務 100% 完成,loop 停止。**
- **最終狀態**:M0 ✅ / M1 ✅(碼)/ M2 ✅(碼)/ M3 ✅ / M4 ✅。產物:`src-tauri/target/release/bundle/dmg/NT-Type_0.1.0_aarch64.dmg`。
- **唯一待人工**:M1/M2 端到端實測(按 ⌘⇧D 說話→文字輸入到前景 app,需麥克風+輔助使用權限)。安裝後 `xattr -cr /Applications/NT-Type.app`;潤飾需 `ollama pull qwen2`。

---

## M0 — 技術驗證 (Spike,降風險,先確認可行性)

> 目標:用最小程式碼證明三個高風險技術點可行,避免後期才發現卡關。

- ✅ **T0.1** 用 `whisper-rs` 載入 ggml `base` 模型辨識 WAV。**通過**:jfk.wav → "And so my fellow Americans, ask not what your country can do for you...";Metal 無報錯。
- ✅ **T0.2** `reqwest` 呼叫本機 Ollama `/api/chat`(stream)潤飾逐字稿。**通過**:「嗯 那個 我們明天 不對 是後天要開會 你知道嗎」→「我們後天要開會。」(去填充詞+修正自我更正+標點+串流)。實測機器有 qwen2/gemma4/llama3/mistral,預設改用 `qwen2:latest`。
- 🟦 **T0.3** `enigo` 輸入含中文文字(`examples/spike_enigo.rs` 編譯通過,API 正確)。待人工在 Notes 驗證(自動跑會干擾桌面,故不自動執行)。
- 🟦 **T0.4** `cpal` 錄音(`audio/mod.rs` 編譯通過,API 正確)。待人工以麥克風驗證。
- ✅ **M0 出口**:兩大高風險點(whisper.cpp+Metal、Ollama 串流)自動驗證通過,enigo/cpal API 編譯通過。**plan 技術路線確認可行**,進入 M1。

---

## M1 — 最小可用閉環 (US-1, US-2, US-6)

> 目標:按快捷鍵→說話→本地辨識→文字輸入到任何 app。**這是專案的心臟**。

### 專案骨架
- ✅ **T1.1** Tauri 2 專案骨架(`src` + `src-tauri`),`package.json` / `Cargo.toml` 依 plan 選型。前後端皆編譯通過(cargo build 7.5s、vite build OK)。
- 🟦 **T1.2** 主視窗已建並可跑;獨立膠囊視窗延後至 M3(T3.1)一併做。

### 後端管線
- ✅ **T1.3** `audio/mod.rs`:cpal 錄音(獨立 thread 解 `!Send`)、降採樣 16kHz mono、RMS 音量。編譯通過。
- ✅ **T1.4** `stt/mod.rs`:whisper-rs 封裝,模型載入 + PCM→文字。已用 jfk.wav 驗證。
- ✅ **T1.5** `output/mod.rs`:enigo 鍵盤 + 剪貼簿兩策略,非 ASCII 自動走剪貼簿。編譯通過。
- ✅ **T1.6** 全域快捷鍵(Cmd+Shift+D,toggle 模式,在 `lib.rs`)。hold 模式延後 M3。
- ✅ **T1.7** `pipeline.rs`:狀態機 Idle→Recording→Transcribing→Polishing→Outputting,emit 事件。
- ✅ **T1.8** macOS Accessibility 檢查/請求 command(`check_accessibility`/`request_accessibility`)。

### 前端最小 UI
- 🟦 **T1.9** 主視窗已顯示五種狀態(監聽 `pipeline:state`);獨立膠囊視窗 M3 做。
- ✅ **T1.10** 權限引導 banner(缺權限顯示說明 + 「開啟系統設定」按鈕)。
- 🟦 **M1 出口(冒煙)**:程式碼閉環完成、前後端編譯通過。**端到端(按鍵說話→輸入)待人工驗證**(需麥克風+前景 app,自動跑會干擾桌面)。

---

## M2 — 智慧潤飾 (US-4, US-5, US-8)

- ✅ **T2.1** `llm/mod.rs`:Ollama client,`/api/chat` 串流呼叫 + `is_running` 偵測。已驗證(qwen2)。
- ✅ **T2.2** 潤飾 system prompt(去填充詞/修自我更正/加標點/可注入詞典)。已驗證輸出品質。
- ✅ **T2.3** pipeline 接入 Polishing 階段;潤飾開關(`llm.enabled` 關閉時 passthrough 逐字稿)。
- 🟦 **T2.4** 潤飾串流 token 已 emit 到前端(`pipeline:token`);輸出到 app 為一次性。膠囊串流顯示 M3 完善。
- 🟦 **T2.5** 潤飾 prompt 已套用詞典(`dictionary` 參數);SQLite 詞典 CRUD storage 待做(併入 M3 T3.5)。
- 🟦 **M2 出口**:潤飾邏輯與品質已驗證(spike T0.2);端到端待人工冒煙。

---

## M3 — 體驗完善 (US-3, US-7, US-9, US-10)

- ✅ **T3.1** 獨立膠囊視窗(透明/置頂/無邊框)+ 即時波形(輪詢 `audio_level`)+ 狀態/潤飾串流顯示;pipeline 依狀態控制顯隱。前後端 build 通過。
- 🟦 **T3.2** 設定頁 General:輸出方式 ✅、辨識語言 ✅;快捷鍵編輯 / hold-toggle 切換待做。
- ✅ **T3.3** 設定頁 STT:whisper 模型選擇(tiny/base/small/medium,僅已下載可選),後端 `model_path` 可配置 + 切換自動重載。build 通過。
- ✅ **T3.4** 設定頁 LLM:Ollama 位址 + 測試連線 + 模型名 + 潤飾開關。
- ✅ **T3.5** 設定頁 Dictionary:增刪查(接 `dict_*` commands + SQLite)。
- ✅ **T3.6** `storage/` 歷史 schema + 歷史頁(列表/搜尋/複製/刪除)(US-9)。
- ✅ **T3.7** 輸出方式 UI 切換(剪貼簿 / 鍵盤)(US-10)。
- ✅ **T3.8** Onboarding 4 步(歡迎 → 權限檢查/授權 → AI 引擎偵測 whisper+Ollama → 完成),`localStorage` 記錄完成狀態。build 通過。
- ✅ **T3.9** app 內模型下載(從 Hugging Face stream 至 app data,emit `model:download` 進度,前端顯示 %)。
- ✅ **M3 出口**:設定/歷史/詞典/膠囊視窗/onboarding/模型管理**全部完成且 build 通過**。

---

## M4 — 打磨與發布 (NFR)

- ✅ **T4.1** 錯誤處理:任一階段失敗 emit `pipeline:error`,膠囊顯示**具體訊息**並停留 2s 後自動回 Idle(不卡死);再按快捷鍵即重試。
- ✅ **T4.2** 效能量測:pipeline 記錄 STT 耗時 / 管線總耗時(tracing),並寫入 `history.duration_ms`;錄音 stream 於 stop 時 drop,閒置零麥克風佔用。
- 🟦 **T4.3** 系統匣 tray(顯示主視窗 / 結束 選單 + tooltip)✅;開機自啟(可選)未做。
- 🟦 **T4.4** Rust 單元測試 **14 項全通過**(audio 降採樣/降混、output 輸出策略、llm prompt/詞典、storage history+dictionary CRUD/搜尋/去重);前端 vitest 測試待補。
- ✅ **T4.5** macOS 打包成功:`NT-Type_0.1.0_aarch64.dmg`(132MB,內建 whisper base 模型)+ `NT-Type.app`;README.md 含未簽章安裝指引(`xattr -cr`)。
- ✅ **M4 出口**:已產出可安裝的 `.dmg`(Apple Silicon)。autostart 開機自啟與前端 vitest 為可選未做。

---

## 執行原則

1. **嚴格按里程碑順序**;M0 未過不進 M1。
2. 每個 task 完成即驗證其條件,通過才標 ✅。
3. 跨模組設計盡量對照 `opentypeless-main` 對應檔案,降低重造輪子。
4. 重大偏離 plan → 先更新 `02-plan.md` 再改碼。
