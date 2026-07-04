import { useEffect, useState } from 'react'
import { listen } from '@tauri-apps/api/event'
import {
  checkAccessibility,
  requestAccessibility,
  enableFnHold,
  appVersion,
  type VersionInfo,
} from './lib/tauri'
import { Settings } from './components/Settings'
import { History } from './components/History'
import { Onboarding } from './components/Onboarding'

type Tab = 'home' | 'settings' | 'history'

type PipelineState =
  | 'idle'
  | 'recording'
  | 'transcribing'
  | 'polishing'
  | 'outputting'
  | 'error'

const STATE_LABEL: Record<PipelineState, string> = {
  idle: '閒置',
  recording: '錄音中',
  transcribing: '辨識中',
  polishing: '潤飾中',
  outputting: '輸入中',
  error: '錯誤',
}

function Home() {
  const [state, setState] = useState<PipelineState>('idle')
  const [lastText, setLastText] = useState('')
  const [accessibility, setAccessibility] = useState<boolean | null>(null)
  const [warning, setWarning] = useState('')

  useEffect(() => {
    checkAccessibility().then(setAccessibility).catch(() => {})
    enableFnHold() // ensure the fn-hold tap is running once permission exists
    const unlisteners = [
      listen<PipelineState>('pipeline:state', (e) => {
        setState(e.payload)
        if (e.payload === 'recording') setWarning('')
      }),
      listen<string>('pipeline:result', (e) => setLastText(e.payload)),
      listen<string>('pipeline:error', (e) => setWarning(e.payload)),
    ]
    return () => {
      unlisteners.forEach((p) => p.then((un) => un()))
    }
  }, [])

  return (
    <div className="page home">
      <p className="subtitle">本地 AI 語音輸入 · 隱私優先</p>
      <div className={`status status-${state}`}>{STATE_LABEL[state]}</div>

      {accessibility === false && (
        <div className="banner">
          <p>尚未授予輔助使用權限,無法輸入文字到其他 App。</p>
          <button onClick={() => requestAccessibility()}>開啟系統設定</button>
        </div>
      )}

      {warning && (
        <div className="banner">
          <p>⚠️ {warning}</p>
        </div>
      )}

      {lastText && (
        <div className="result">
          <label>最後輸出</label>
          <p>{lastText}</p>
        </div>
      )}

      <p className="hint">按住 fn(地球鍵)說話,放開即輸入。也可按 ⌘⇧D 切換。</p>
    </div>
  )
}

const TABS: { id: Tab; label: string }[] = [
  { id: 'home', label: '首頁' },
  { id: 'settings', label: '設定' },
  { id: 'history', label: '歷史' },
]

function App() {
  const [tab, setTab] = useState<Tab>('home')
  const [version, setVersion] = useState<VersionInfo | null>(null)
  const [onboarded, setOnboarded] = useState(
    () => localStorage.getItem('onboarding_done') === '1'
  )

  useEffect(() => {
    appVersion().then(setVersion).catch(() => {})
  }, [])

  if (!onboarded) {
    return (
      <main className="app">
        <Onboarding
          onDone={() => {
            localStorage.setItem('onboarding_done', '1')
            setOnboarded(true)
          }}
        />
      </main>
    )
  }

  return (
    <main className="app">
      <header className="app-header">
        <h1>
          NT-Type
          {version && (
            <span className="build-tag">
              {version.hash} · 建置 {new Date(version.built_unix * 1000).toLocaleString()}
            </span>
          )}
        </h1>
        <nav className="tabs">
          {TABS.map((t) => (
            <button
              key={t.id}
              className={tab === t.id ? 'active' : ''}
              onClick={() => setTab(t.id)}
            >
              {t.label}
            </button>
          ))}
        </nav>
      </header>

      {tab === 'home' && <Home />}
      {tab === 'settings' && <Settings />}
      {tab === 'history' && <History />}
    </main>
  )
}

export default App
