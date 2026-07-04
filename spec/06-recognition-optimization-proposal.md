# 辨識速度與正確性優化提案 (Recognition Optimization Proposal)

> **性質**:這是「研究型」文件,目的是調查、整理未來可行的優化方向,**作為開發提案**,不是立即實作清單。
> **loop 任務**:每次喚醒 → 讀本檔找下一個「⬜ 待研究」主題 → 深入研究(可 web search 查 whisper.cpp / faster-whisper / VAD 等最新做法)→ 把分析寫進對應章節(現況 / 選項 / 建議 / 取捨 / 實作成本 / 風險)→ 標記 🔬 已研究。全部研究完用 PushNotification 回報。
> 版本:0.1 ｜ 建立:2026-06-15
> 狀態:⬜ 待研究 ｜ 🔬 已研究 ｜ ⭐ 推薦優先採用

## 背景 / 現況基準
- STT 引擎:whisper.cpp(`whisper-rs`),預設 `ggml-base`,Metal GPU。
- 實測:STT 266–353ms(base,熱機後);潤飾 qwen2 熱機後 ~0.8s。
- 已知問題:base 模型中文準度不足(曾把「結構/功能」聽成「長暗/空能」)、輸出常為简体、無熱詞偏向。
- 已完成的加速(見 `05-speedup.md`):模型預熱、keep_alive、即時辨識(1.5s 切片)、純 STT 模式。

---

## A. 速度優化主題

### 🔬 S1 模型大小與量化取捨

**現況**:預設 `ggml-base`(142MB),中文準度不足。

**模型對照(whisper.cpp / GGML)**:
| 模型 | 參數 | 檔案(fp16) | 記憶體 | 速度 | 中文準度 |
|---|---|---|---|---|---|
| tiny | 39M | 75MB | ~273MB | 最快(Metal 僅 ~1.3x,太小不划算) | 差 |
| base | 74M | 142MB | ~400MB | 快 | 普通(現況痛點) |
| small | 244M | 466MB | ~850MB | 中(可即時) | 良 |
| medium | 769M | 1.5GB | ~2.1GB | 慢 | 佳 |
| large-v3 | 1.55B | 2.9GB | ~3.9GB | 最慢 | 最佳 |
| **large-v3-turbo** | 809M | ~1.6GB | ~2.5GB | **比 large 快 3–4x、Metal 2x+** | **接近 large(WER 差 1–3%)** |

**量化(q5_0 / q8_0)**:5-bit 量化 WER 僅增 <1–2%(dictation 幾乎無感),檔案/記憶體減約 30–65%。例:`small-q5_0` ≈ 180MB、`large-v3-turbo-q5_0` ≈ 550MB。**強烈建議一律用 q5_0 量化版**——速度/記憶體大省、準度幾乎無損。

**三種推薦配置**:
- ⚡ 速度優先:`base-q5_0`(現況升級量化)或 `small-q5_0`
- ⭐ 平衡(建議預設):`small-q5_0`(~180MB,中文良、可即時)
- 🎯 準度優先:`large-v3-turbo-q5_0`(~550MB,中文接近 large 但快很多,Apple Silicon Metal 2x+,是準度/速度甜蜜點)

**實作成本**:低。已有模型選擇/下載 UI(T3.3/T3.9),只需把下載清單改為 q5_0 量化版 + 加入 `small`/`medium`/`large-v3-turbo`,預設改 `small-q5_0`。HF repo `ggerganov/whisper.cpp` 已有對應 `ggml-*-q5_0.bin`。

**風險**:medium/large-turbo 記憶體佔用較高(常駐 2GB+);large-turbo 首次下載 ~550MB。建議讓使用者依機器自選,預設 small-q5_0 折衷。

**來源**:[OpenWhispr 模型比較](https://openwhispr.com/blog/whisper-model-sizes-explained)、[Apple Silicon benchmark M1→M4](https://justvoice.ai/blog/whisper-benchmark-apple-silicon-m3-m4)、[whisper.cpp Metal 加速](https://fazm.ai/blog/whisper-cpp-metal-apple-silicon)。

### ✅ S2 Metal / GPU 加速與推論參數（已實作 2026-06-24）

**現況**:已啟用 Metal(log `use gpu=1`);取樣用 `Greedy { best_of: 1 }`(已是最快策略);`flash_attn`、`n_threads` 未明確設定。

**關鍵發現**:
- **Greedy vs Beam**:**Apple Silicon(尤其 M4)上 `beam_size > 1` 會極慢**(whisper.cpp issue #3493 實測 beam 比 greedy 慢數倍)。→ **務必維持 greedy**(現況正確,不要改 beam)。`best_of` 在 greedy(temp=0)下無作用。
- **Flash Attention**:whisper.cpp 支援 flash-attn,**降低記憶體 + 加速推論**,是「最大速度」配置的一環。whisper-rs 可透過 `WhisperContextParameters::flash_attn(true)` 啟用(需確認版本支援)。
- **n_threads**:Metal 時 encoder 在 GPU,decoder 仍用 CPU;設 `n_threads` = 實體效能核心數(M4 約 4–10)較佳;過高反而 context-switch 浪費。
- **no_context / single_segment**:語音輸入多為短句,設 `single_segment` + 不帶前文 context 可省 decoder 計算。
- **length / 短音訊**:即時辨識用短片(已做 1.5s 切片);small 模型在現代 GPU 約 ~200ms STT 延遲。

**建議**:
1. ⭐ 維持 greedy(已正確,**絕不要改 beam**)。
2. 啟用 `flash_attn(true)`(context 參數)。
3. 明確設 `n_threads` = 效能核心數。
4. 短語音設 `single_segment(true)` + `no_context`(`set_no_context(true)`)。

**實作成本**:低。皆在 `stt/mod.rs` 的 `WhisperContextParameters` / `FullParams` 設定,數行。

**風險**:`flash_attn` 視 whisper-rs 版本而定(舊版無此 API,需升級或略過);`single_segment` 對超長語音會截斷(語音輸入場景幾乎無此問題)。

**來源**:[whisper.cpp issue #3493 (M4 beam 極慢)](https://github.com/ggml-org/whisper.cpp/issues/3493)、[whisper.cpp README](https://github.com/ggml-org/whisper.cpp)、[OpenWhispr how-whisper-works](https://openwhispr.com/blog/how-whisper-ai-works)。

### 🔬 S3 VAD 串流切句(降低端到端等待)

**現況**:即時辨識(B3)用**固定 1.5s 時間切片**辨識 partial。缺點:可能切在字中間;說完一句仍要等到下個 1.5s 邊界才辨識。

**選項對照**:
| 方案 | 準度 | 依賴 | 成本 |
|---|---|---|---|
| RMS 能量門檻 | 低(噪音易誤判) | 無 | 極低 |
| WebRTC VAD | 中 | C 綁定 | 低 |
| **Silero VAD(ONNX)** | **高(6000+ 語言訓練)** | `ort`(ONNX runtime)+ 模型 ~2MB | 中 |

**Silero VAD 細節**(會議記錄專案實證 + Rust 生態):
- Rust crate:`silero-vad-rs` / `silero-vad-rust`(用 `ort` 做 ONNX 推論,bundled 模型)。
- 逐 frame 處理:**512 samples / 32ms @ 16kHz**,單 chunk 推論 **<1ms**(極輕量)。
- 用 VADIterator 偵測 speech **end** 事件 → flush 該段去辨識。
- 配合:`force-flush`(超過 N 秒沒偵到句尾就強制辨識,防卡)+ chunk 重疊 0.5s 去重(避免邊界字丟失)。

**對 NT-Type 的取捨(關鍵)**:本專案是 **fn 按住說話**模式,**放開 fn 就是明確的「結束」訊號**——所以最終辨識的觸發點已經很準(不像會議記錄是持續長錄音才需 VAD 自動切句)。因此:
- VAD 的主要價值在**即時 partial 體驗**:說完一句立刻顯示(不等 1.5s 邊界)、切點落在靜音處更自然。
- 不是必要,屬「體驗加分」而非「正確性必需」。

**建議**:
- ⭐ 短期速贏:**RMS 能量門檻**改良固定切片(偵測到靜音才切 partial,無新依賴)。
- 中期:導入 **Silero VAD(`silero-vad-rs`)**,partial 更自然 + 可加「靜音自動停止錄音」。
- 長錄音/會議模式若未來要做,VAD 才成為必需。

**實作成本**:RMS 低(audio 模組加能量門檻);Silero 中(加 `ort` 依賴 + ONNX 模型 + frame 迴圈,跨平台編譯需留意 ort 版本)。

**風險**:`ort`/ONNX 跨平台編譯與體積;RMS 在吵雜環境誤判。

**來源**:[silero-vad-rs (docs.rs)](https://docs.rs/silero-vad-rs/)、[snakers4/silero-vad](https://github.com/snakers4/silero-vad)、[vox: cpal+VAD+whisper Rust](https://github.com/mrtozner/vox)、會議記錄專案探勘報告(Silero VADIterator + RMS fallback + force-flush)。

### 🔬 S4 預熱 / 常駐 / 資源策略

**現況(已實作,見 05-speedup)**:
- A1:啟動時 `llm::warm_up` 預載 Ollama + 所有請求帶 `keep_alive:"30m"`。
- A2:啟動時背景 `preload_model` 預載 whisper(WhisperContext 常駐)。
- 效果:消除首次 ~10s 冷啟動。

**記憶體佔用估算**:whisper base 常駐 ~400MB(small ~850MB);Ollama 模型 qwen2 ~4–5GB(gemma2:2b ~2GB)。常駐換取零冷啟動。

**選項**:
- **Ollama keep_alive 可調**:`"30m"`(現況)/ `-1`(永久常駐,最快但吃記憶體)/ `0`(用完即卸,省記憶體但每次冷啟動)。建議做成設定項,讓使用者依機器選。
- **whisper 閒置釋放**:閒置 N 分鐘後釋放 WhisperContext 省記憶體,下次按 fn 重載(base 重載 ~0.2s,可接受)。預設「常駐」,低記憶體機器可選「閒置釋放」。
- **多模型併用(會議記錄做法)**:`tiny`(即時 partial,極快)+ `base/small`(放開後最終,精準)。即時感最佳但記憶體 +75MB、複雜度增。
- **預熱用實際設定模型**:目前 warm_up 用 `LlmConfig::default()`,若使用者改了模型,預熱的是錯的模型。應改為從持久化 config 讀實際模型再預熱。

**建議**:
- ⭐ 短期:修正「預熱用實際 config 模型」(目前用 default,使用者改模型後首次仍冷啟動)。
- 中期:keep_alive 與「whisper 閒置釋放」做成設定項(高/低記憶體模式)。
- 進階:多模型(tiny partial + base final)提升即時體驗,視需求再做。

**實作成本**:預熱修正 低;keep_alive 設定 低;閒置釋放 中(需計時器 + 釋放/重載);多模型 中高。

**風險**:永久常駐在低記憶體機器壓力大;閒置釋放增首次延遲;多模型增記憶體與維護複雜度。

**來源**:Ollama `keep_alive` 文件慣例(`30m`/`-1`/`0`)、05-speedup 實作經驗、會議記錄多模型(tiny preview + medium)探勘。

---

## B. 正確性優化主題

### 🔬 C1 模型大小 vs 中文準度(實測導向)

**現況**:base 中文準度不足(實測「結構/功能」聽成「長暗/空能」)。

**研究數據**:
- 模型 tiny→medium,中文 WER/CER **單調遞減**(越大越準)。
- whisper **large-v3** 中文正常語音 CER **~3.95–5.25%**;`large-v3-turbo` 準度接近 large-v3(差 1–3%)。
- tiny/base 中文錯字明顯(本專案痛點);**small 是「堪用」門檻**,medium/large-turbo 才「好用」。
- **中文特化模型更強**:阿里 **Paraformer**、**SenseVoice-Small** 在中文 CER **略勝 whisper**(但非 whisper.cpp 生態)。亦有 `whisper-large-zh-cv11` 等中文微調版。

**評測設計建議**(實測導向,可落地)：
- 建一組 **20–30 句中文 + 中英混** 測試音檔 + 人工標準答案(涵蓋:技術詞、人名、數字、中英夾雜)。
- 指標:**CER(字錯率)**,中文用字級比 WER 合適。
- 跑 base / small / medium / large-v3-turbo(皆 q5_0),列表比較 CER 與延遲,訂出「中文建議模型」。

**建議**:
- ⭐ 中文場景**最低 small**,理想 **large-v3-turbo-q5_0**(準度/速度甜蜜點,呼應 S1)。
- 建立小型中文評測集當回歸測試(換模型/調參時驗證不退步)。
- 進階(長期):評估 SenseVoice/Paraformer 作為中文專用引擎(CER 更低,但需另接非 whisper.cpp 推論,整合成本高)。

**實作成本**:評測集 低(錄音+標註+跑批);換模型 低(S1 已備下載 UI);換引擎(SenseVoice)高。

**風險**:大模型延遲/記憶體;換引擎脫離 whisper.cpp 生態、跨平台與維護成本。

**來源**:[AISHELL6-whisper(中文 CER baseline)](https://arxiv.org/abs/2509.23833)、[whisper large-v3 討論](https://github.com/openai/whisper/discussions/1762)、[whisper-large-zh-cv11](https://model.aibase.com/models/details/1915693354886782978)。

### 🔬 C2 繁體中文輸出 ⭐(使用者實際痛點)

**現況**:whisper 中文常輸出**简体**(訓練語料簡體佔多),實測輸出「专业家购誼」等简体+錯字。

**為何出简体**:whisper 多語模型對中文沒有繁/簡選項,傾向訓練分佈(簡體多)。`language=zh` 不分繁簡。

**解法對照**:
| 解法 | 可靠度 | 成本 | 備註 |
|---|---|---|---|
| (a) `initial_prompt` 引導繁體 | 低–中(whisper 仍可能回簡體) | 極低 | 給繁體範例文字當前綴,軟引導 |
| **(b) OpenCC 简→繁後處理** | **高(確定性)** | 低 | 辨識後一律轉繁,最可靠 ⭐ |
| (c) LLM 潤飾轉繁 | 中(潤飾可關時失效) | 低 | 潤飾 prompt 要求繁體;但純 STT 模式無效 |

**OpenCC Rust 生態**:
- **`ferrous-opencc`**:**純 Rust、無 C++ 依賴**、用 FST 字典,跨平台編譯友善 ⭐
- `opencc-rust`:C++ binding(需 libopencc,跨平台較麻煩)
- 配置用 **`s2twp`**(简 → 繁台灣標準,含詞彙轉換,如「内存→記憶體」「鼠标→滑鼠」)或 `s2t`(僅字形,不轉詞彙)

**建議**:
- ⭐ 採 **`ferrous-opencc` + `s2twp`** 做辨識後處理,STT 結果一律轉繁體(台灣用語)。確定、可靠、純 Rust、潤飾開關都適用。
- 設定可選「輸出:繁體(台灣)/ 繁體(字形)/ 簡體 / 不轉換」,預設繁體台灣。
- 輔助:同時在 `initial_prompt` 放繁體引導詞,降低原始簡體比例(減少 OpenCC 轉換量)。

**實作成本**:低。加 `ferrous-opencc` 依賴 + `stt/mod.rs` 辨識後一行轉換(放在 `strip_non_speech` 之後)。

**風險**:`s2twp` 詞彙轉換偶有過度(多數情況台灣標準正確);純字形要用 `s2t`。FST 字典體積小(可接受)。

**來源**:[ferrous-opencc(純 Rust)](https://lib.rs/crates/ferrous-opencc)、[opencc-rust](https://github.com/magiclen/opencc-rust)、OpenCC s2twp 配置。

### ✅ C3 initial_prompt 熱詞 / 詞典偏向（已實作 2026-06-24）

**現況(重要落差)**:NT-Type 已有個人詞典,但**只注入 LLM 潤飾 prompt**,**完全沒用於 whisper 辨識**。所以詞典目前只能讓潤飾「事後修」,無法讓 STT「當下辨識對」專有名詞。

**機制**:whisper 支援 `initial_prompt`——把一段文字 prepend 到 decoder,**bias 模型偏向偏好詞彙/拼寫**。改善罕見詞/專有名詞(產品名、人名、術語)辨識。

**限制(關鍵)**:
- **只取最後 224 tokens**;後面的 token 權重更高 → **重要/最常用詞要放尾端**。
- 中文詞約 2–3 tokens/詞 → 約可放 **70–100 個詞**。
- 詞彙超量時無法全放、末端權重不均;prompt 過長或不相關反而干擾。

**建議**:
- ⭐ **把個人詞典也注入 whisper `initial_prompt`**(`FullParams::set_initial_prompt`),讓專有名詞在 **STT 階段就辨識對**,比潤飾事後修更根本。
- 詞典超過 ~80 詞時:取「最近使用 / 最常使用」的子集,**最重要的放字串末端**。
- 同一個 `initial_prompt` 順便放**繁體引導詞**(輔助 C2,降低原始簡體比例)。
- 雙層防護:STT initial_prompt 偏向 + 潤飾詞典修正 + OpenCC 轉繁,專有名詞與繁體都更穩。

**實作成本**:低。`stt/mod.rs` 的 `transcribe` 接受詞典參數,組成 initial_prompt 字串呼叫 `set_initial_prompt`;詞典已存在 storage(pipeline 已會傳)。

**風險**:224 token 上限(大詞典需取捨策略);不相關詞反而干擾辨識;需實測調整。

**來源**:[OpenAI Whisper prompting guide](https://developers.openai.com/cookbook/examples/whisper_prompting_guide)、[whisper.cpp hotwords issue #1979](https://github.com/ggml-org/whisper.cpp/issues/1979)、[Contextual Biasing 論文](https://arxiv.org/pdf/2410.18363)。

### 🔬 C4 語言設定:強制 vs 自動偵測

**現況**:config 有 language(auto/zh/en/ja/ko),預設 `auto`;pipeline `set_language(&lang)`。

**研究發現(中英混 code-switching)**:
- **純單語**:`auto` 偵測通常良好。
- **中英混(本專案常見:中文夾技術英文詞)**:
  - 強制單語 `zh`:英文詞可能被音譯成中文(錯)。
  - `auto`:某些情境較好(逐句偵測),但短語音 LID 可能不穩。
  - **強制雙語 token `<|zh|><|en|>`(concat)**:中英混**最佳**,SEAME 上 MER 相對改善 **~19%**;但需底層 token 操作。
  - 進階適配(encoding refining / language-aware decoding)再降 4–7% MER,屬研究級。

**建議**:
- ⭐ 預設維持 `auto`(對多數情況合理),設定保留 auto/zh/en 可選。
- 中文使用者場景:`auto` + 好模型(C1 large-v3-turbo)+ 詞典 initial_prompt(C3 含英文技術詞)已能涵蓋多數中英混。
- 進階(長期):中英混重度使用者提供「中英混模式」= 強制雙語 token concat(whisper-rs 需用 `set_tokens` 注入 `<|zh|><|en|>`,複雜度高)。
- 釐清:實測「結構→長暗」是**模型準度問題(C1)**,非語言設定;語言設定主要影響中英混的語種歸屬。

**實作成本**:現況 auto/zh/en 切換 低(已有);雙語 concat 高(底層 token 操作 + 測試)。

**風險**:強制 zh 漏英文;auto 短語音 LID 不穩;concat 需 whisper-rs token API、維護成本高。

**來源**:[Adapting Whisper for Code-Switching](https://arxiv.org/html/2412.16507v2)、[Whisper Mandarin-English SEAME](https://arxiv.org/pdf/2311.17382)。

### 🔬 C5 以 LLM 潤飾修正辨識錯字

**現況**:潤飾 prompt 做去填充詞/標點/自我更正,**沒明確要求修正辨識錯字**;詞典已注入潤飾 prompt(可輔助專有名詞)。

**研究發現**:
- LLM **擅長修語言/語法錯**,但**對聲學錯誤(同音字、音近字)較弱**——因為它**不知道 ASR 的錯誤分佈**,可能「腦補」成通順但錯誤的內容。
- **過度修正(over-correction)是主要風險** → 文獻一致做法是 system prompt **明確要求「保守修正」**。
- 進階:N-best(讓 whisper 輸出多個候選)+ LLM 選最佳 hypothesis,效果較好但需 whisper 多候選輸出(複雜)。phoneme-augmented 修同音字最佳(研究級)。

**建議**:
- ⭐ 潤飾 prompt 加**保守**修正:「若出現明顯的同音字或專有名詞辨識錯誤(對照詞典),可修正;**不確定就保留原樣,絕不改寫語意**」+ few-shot 示範(同音字修正 vs 不亂改)。搭配詞典(LLM 知道正確寫法)。
- **主力仍放 STT 階段**:C1(更大模型)+ C3(詞典 initial_prompt)讓「當下就辨識對」比事後修可靠。C5 是潤飾開啟時的**輔助補強**。
- 進階(長期):N-best + LLM 選優(需 whisper 多候選 + 較大 LLM)。

**實作成本**:低(潤飾 prompt 加一段 + few-shot)。

**風險**:過度修正改變原意——必須用保守 prompt + 範例約束;純 STT 模式(關潤飾)此項不生效,故不能當主力。

**來源**:[Evolutionary Prompt Design for Post-ASR Correction](https://arxiv.org/abs/2407.16370)、[Can LLMs perform ASR error correction](https://ar5iv.labs.arxiv.org/html/2307.04172)、[Revisiting ASR Error Correction](https://arxiv.org/html/2405.15216)。

### 🔬 C6 進階:領域適應 / 微調 / 多引擎

**現況**:whisper.cpp base(GGML),通用多語模型。

**關鍵候選**:
- ⭐ **Breeze-ASR-25 / 26(MediaTek Research)**:基於 **Whisper-large-v2 微調**,**專門針對台灣華語 + 華英混用**優化——**完全命中 NT-Type 場景**(台灣繁中 + 夾英文技術詞)。會議記錄專案也用它做最終校正。
  - 格式:**CTranslate2**(faster-whisper),**非 GGML**。要用需:(a) 接 faster-whisper(Python/CT2,脫離 Rust whisper.cpp,需 sidecar 或 PyO3),或 (b) 找/轉 GGML 版(社群有嘗試,品質待驗)。
- **SenseVoice-Small(FunAudioLLM)**:50+ 語言,**比 whisper 快 15x**(10s 音訊僅 70ms),非自迴歸,**中文/粵語有優勢**;但非 whisper 架構,需另接推論。
- **faster-whisper(CTranslate2)**:比 whisper.cpp 在某些情境更快,但 Rust 綁定少。
- 自行 fine-tune:成本高(資料+算力),不建議。

**取捨(核心)**:
- 維持 **whisper.cpp(Rust 生態)**:整合簡單、跨平台、已驗證,但中文非最佳。
- 換 **Breeze-ASR**:台灣華語準度最佳,但**架構大改**(CT2/faster-whisper,Rust 整合成本高,可能需 Python sidecar 或等 GGML 版)。
- 換 **SenseVoice**:極速 + 中文好,但脫離 whisper 生態。

**建議**:
- 短中期:**留在 whisper.cpp**(large-v3-turbo-q5 + OpenCC + initial_prompt 已能大幅改善),不輕易換引擎。
- 長期(若中文準度仍是瓶頸):**評估 Breeze-ASR-25/26** 為台灣華語專用引擎——優先找 GGML 版(維持 Rust 生態);否則評估 faster-whisper sidecar。SenseVoice 作為「極速」備選。

**實作成本**:高(換引擎/格式/架構)。**風險**:脫離 whisper.cpp Rust 生態、跨平台與維護複雜度大增、Python 依賴。

**來源**:[Breeze-ASR-25 (GitHub)](https://github.com/mtkresearch/Breeze-ASR-25)、[Breeze-ASR-26 (HF)](https://huggingface.co/MediaTek-Research/Breeze-ASR-26)、[SenseVoice](https://github.com/FunAudioLLM/SenseVoice)、[faster-whisper-Breeze-ASR-25](https://huggingface.co/SoybeanMilk/faster-whisper-Breeze-ASR-25)。

---

## 綜合建議

### 🟢 短期速贏(低成本、高效益,建議優先)
1. **C2 OpenCC 繁體後處理** ⭐ — `ferrous-opencc` + `s2twp`,徹底解決简体痛點(純 Rust,stt 加一行)。
2. **S1 模型升級 + 量化** ⭐ — 預設 `base`→`small-q5_0`,並提供 `large-v3-turbo-q5_0`(中文準度大升,已有下載 UI)。
3. **C3 詞典注入 whisper `initial_prompt`** — 專有名詞在 STT 階段就辨識對(詞典已存在,只需組字串)。
4. **S2 推論參數** — `flash_attn(true)` + `n_threads` + `single_segment`/`no_context`(維持 greedy,**絕不改 beam**)。
5. **S4 預熱修正** — `warm_up` 改讀實際 config 模型(現用 default,使用者改模型後首次仍冷啟動)。

### 🟡 中期
6. **S3 VAD** — 先 RMS 門檻改良切片 → 中期 Silero VAD(`silero-vad-rs`),即時 partial 更自然。
7. **S4 資源設定** — `keep_alive` 與 whisper 閒置釋放做成「高/低記憶體」設定。
8. **C1 中文評測集** — 20–30 句中英混 + CER,當換模型/調參的回歸測試。
9. **C5 保守 LLM 修錯字** — 潤飾 prompt 加保守同音字/專有名詞修正 + few-shot(僅潤飾開啟時輔助)。

### 🔴 長期
10. **C6 Breeze-ASR-25/26** — 台灣華語+中英混微調,最貼場景;但需 CT2/faster-whisper 整合(架構大改),優先找 GGML 版。
11. **S4 多模型** — tiny 即時 partial + base/small 最終。
12. **C4 雙語 token concat** `<|zh|><|en|>` — 中英混重度使用者。
13. **C6 SenseVoice** — 極速備選(15x);自行 fine-tune 不建議。

### ⭐ 最高 CP 推薦組合(一次到位、立即可實作)
> **`large-v3-turbo-q5_0`(或 small-q5_0)+ OpenCC `s2twp` 轉繁 + 詞典 `initial_prompt` + `flash_attn` + 預熱修正**

這個組合一次解決:**中文準度↑、繁體輸出、專有名詞辨識、推論加速、消除首次延遲** —— 全部低成本、留在 whisper.cpp Rust 生態、不需換引擎。建議作為下一階段「辨識品質」開發的主軸(對應更新 `05-speedup.md` 或新開實作 spec)。

## 進度日誌
- **2026-06-15**:建立提案框架,列出速度 4 + 正確性 6 共 10 個待研究主題。
- **2026-06-15**:研究 loop 完成全部 10 主題(S1–S4 速度、C1–C6 正確性)+ 綜合建議。最高 CP 組合:large-v3-turbo-q5_0 + OpenCC s2twp + 詞典 initial_prompt + flash_attn + 預熱修正。研究結束。
