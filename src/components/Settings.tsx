import { useEffect, useState } from 'react'
import { listen } from '@tauri-apps/api/event'
import {
  Config,
  OutputMode,
  WhisperModel,
  getConfig,
  setConfig,
  checkOllama,
  listOllamaModels,
  listInputDevices,
  whisperModels,
  downloadWhisperModel,
  dictList,
  dictAdd,
  dictDelete,
  DictEntry,
} from '../lib/tauri'

const LANGUAGES = [
  { code: 'auto', label: '自動偵測' },
  { code: 'zh', label: '中文' },
  { code: 'en', label: 'English' },
  { code: 'ja', label: '日本語' },
  { code: 'ko', label: '한국어' },
]

export function Settings() {
  const [config, setLocalConfig] = useState<Config | null>(null)
  const [ollamaOk, setOllamaOk] = useState<boolean | null>(null)
  const [saved, setSaved] = useState(false)
  const [words, setWords] = useState<DictEntry[]>([])
  const [newWord, setNewWord] = useState('')
  const [models, setModels] = useState<WhisperModel[]>([])
  const [progress, setProgress] = useState<Record<string, number>>({})
  const [ollamaModels, setOllamaModels] = useState<string[]>([])
  const [inputDevices, setInputDevices] = useState<string[]>([])

  useEffect(() => {
    getConfig().then((c) => {
      setLocalConfig(c)
      listOllamaModels(c.ollama_url).then(setOllamaModels)
    })
    dictList().then(setWords)
    whisperModels().then(setModels)
    listInputDevices().then(setInputDevices)
    const un = listen<{ size: string; pct: number; done?: boolean }>(
      'model:download',
      (e) => {
        setProgress((p) => ({ ...p, [e.payload.size]: e.payload.pct }))
        if (e.payload.done) whisperModels().then(setModels)
      }
    )
    return () => {
      un.then((u) => u())
    }
  }, [])

  const download = (size: string) => {
    setProgress((p) => ({ ...p, [size]: 0 }))
    downloadWhisperModel(size)
  }

  if (!config) return <div className="page">載入中…</div>

  const update = (patch: Partial<Config>) => {
    const next = { ...config, ...patch }
    setLocalConfig(next)
    setConfig(next)
    setSaved(true)
    setTimeout(() => setSaved(false), 1200)
  }

  const testOllama = async () => {
    setOllamaOk(await checkOllama(config.ollama_url))
    setOllamaModels(await listOllamaModels(config.ollama_url))
  }

  const addWord = async () => {
    const w = newWord.trim()
    if (!w) return
    await dictAdd(w)
    setNewWord('')
    setWords(await dictList())
  }

  const removeWord = async (id: number) => {
    await dictDelete(id)
    setWords(await dictList())
  }

  return (
    <div className="page">
      <h2>設定 {saved && <span className="saved">已儲存 ✓</span>}</h2>

      <section>
        <label className="field-label">輸出方式</label>
        <div className="segmented">
          {(['clipboard', 'keyboard'] as OutputMode[]).map((m) => (
            <button
              key={m}
              className={config.output_mode === m ? 'active' : ''}
              onClick={() => update({ output_mode: m })}
            >
              {m === 'clipboard' ? '剪貼簿貼上(建議)' : '鍵盤模擬'}
            </button>
          ))}
        </div>
      </section>

      <section>
        <label className="field-label">
          <input
            type="checkbox"
            checked={config.polish_enabled}
            onChange={(e) => update({ polish_enabled: e.target.checked })}
          />
          {' '}啟用 AI 潤飾(本地 Ollama)
        </label>
      </section>

      <section>
        <label className="field-label">輸入裝置(麥克風)</label>
        <select
          value={config.input_device}
          onChange={(e) => update({ input_device: e.target.value })}
        >
          <option value="">系統預設(自動)</option>
          {inputDevices.map((d) => (
            <option key={d} value={d}>
              {d}
            </option>
          ))}
        </select>
        <p className="muted" style={{ fontSize: 12, marginTop: 4 }}>
          收不到音時會自動退回內建麥克風。藍牙耳機麥克風常不穩,建議用內建。
        </p>
      </section>

      <section>
        <label className="field-label">辨識模型 (whisper)</label>
        {models.map((m) => (
          <div key={m.size} className="model-row">
            <label>
              <input
                type="radio"
                name="wmodel"
                checked={config.whisper_model === m.size}
                disabled={!m.downloaded}
                onChange={() => update({ whisper_model: m.size })}
              />{' '}
              {m.size} <span className="muted">{m.mb}MB</span>
            </label>
            {m.downloaded ? (
              <span className="ok">✓ 已下載</span>
            ) : progress[m.size] !== undefined ? (
              <span className="muted">{progress[m.size]}%</span>
            ) : (
              <button onClick={() => download(m.size)}>下載</button>
            )}
          </div>
        ))}
      </section>

      <section>
        <label className="field-label">辨識語言</label>
        <select
          value={config.language}
          onChange={(e) => update({ language: e.target.value })}
        >
          {LANGUAGES.map((l) => (
            <option key={l.code} value={l.code}>
              {l.label}
            </option>
          ))}
        </select>
      </section>

      <section>
        <label className="field-label">Ollama 位址</label>
        <div className="row">
          <input
            value={config.ollama_url}
            onChange={(e) => update({ ollama_url: e.target.value })}
          />
          <button onClick={testOllama}>測試連線</button>
        </div>
        {ollamaOk !== null && (
          <p className={ollamaOk ? 'ok' : 'err'}>
            {ollamaOk ? '✓ Ollama 運行中' : '✗ 無法連線,請確認 Ollama 已啟動'}
          </p>
        )}
      </section>

      <section>
        <label className="field-label">潤飾模型</label>
        {ollamaModels.length > 0 ? (
          <select
            value={config.ollama_model}
            onChange={(e) => update({ ollama_model: e.target.value })}
          >
            {!ollamaModels.includes(config.ollama_model) && (
              <option value={config.ollama_model}>
                {config.ollama_model}(目前)
              </option>
            )}
            {ollamaModels.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
        ) : (
          <input
            value={config.ollama_model}
            onChange={(e) => update({ ollama_model: e.target.value })}
            placeholder="Ollama 未連線,點上方「測試連線」載入清單"
          />
        )}
      </section>

      <section>
        <label className="field-label">個人詞典</label>
        <div className="row">
          <input
            value={newWord}
            placeholder="加入專有名詞…"
            onChange={(e) => setNewWord(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && addWord()}
          />
          <button onClick={addWord}>新增</button>
        </div>
        <ul className="word-list">
          {words.map((w) => (
            <li key={w.id}>
              {w.word}
              <button className="del" onClick={() => removeWord(w.id)}>
                ✕
              </button>
            </li>
          ))}
          {words.length === 0 && <li className="empty">尚無詞彙</li>}
        </ul>
      </section>
    </div>
  )
}
