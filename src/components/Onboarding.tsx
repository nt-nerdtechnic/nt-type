import { useEffect, useState } from 'react'
import {
  checkAccessibility,
  requestAccessibility,
  checkOllama,
  getConfig,
} from '../lib/tauri'

const STEPS = ['歡迎', '權限', 'AI 引擎', '完成']

export function Onboarding({ onDone }: { onDone: () => void }) {
  const [step, setStep] = useState(0)
  const [acc, setAcc] = useState<boolean | null>(null)
  const [ollama, setOllama] = useState<boolean | null>(null)

  const recheckAcc = () => checkAccessibility().then(setAcc)

  useEffect(() => {
    if (step === 1) recheckAcc()
    if (step === 2) {
      getConfig().then((c) => checkOllama(c.ollama_url).then(setOllama))
    }
  }, [step])

  return (
    <div className="onboarding">
      <div className="ob-steps">
        {STEPS.map((s, i) => (
          <span key={s} className={i <= step ? 'active' : ''}>
            {s}
          </span>
        ))}
      </div>

      <div className="ob-body">
        {step === 0 && (
          <>
            <h2>歡迎使用 NT-Type</h2>
            <p>本地 AI 語音輸入,隱私優先。</p>
            <p className="muted">語音辨識與潤飾全在本機完成,內容永不離開你的電腦。</p>
          </>
        )}
        {step === 1 && (
          <>
            <h2>授予權限</h2>
            <p>NT-Type 需要「輔助使用」權限,才能把文字輸入到其他 App。</p>
            <p className={acc ? 'ok' : 'err'}>
              {acc === null ? '檢查中…' : acc ? '✓ 已授權' : '✗ 尚未授權'}
            </p>
            {!acc && (
              <button onClick={() => requestAccessibility()}>開啟系統設定</button>
            )}
            <button onClick={recheckAcc}>重新檢查</button>
          </>
        )}
        {step === 2 && (
          <>
            <h2>本地 AI 引擎</h2>
            <p className="ok">語音辨識:whisper(已內建模型)✓</p>
            <p className={ollama ? 'ok' : 'err'}>
              文字潤飾:Ollama{' '}
              {ollama === null
                ? '偵測中…'
                : ollama
                  ? '✓ 運行中'
                  : '未偵測到(可稍後在設定開啟,或關閉潤飾)'}
            </p>
          </>
        )}
        {step === 3 && (
          <>
            <h2>準備就緒 🎉</h2>
            <p>
              按住 <b>fn</b>(地球鍵)說話,放開即輸入。
            </p>
            <p className="muted">
              也可按 ⌘⇧D 切換錄音。潤飾後的文字會自動輸入到游標處。
            </p>
          </>
        )}
      </div>

      <div className="ob-nav">
        {step > 0 && <button onClick={() => setStep(step - 1)}>上一步</button>}
        {step < STEPS.length - 1 ? (
          <button className="primary" onClick={() => setStep(step + 1)}>
            下一步
          </button>
        ) : (
          <button className="primary" onClick={onDone}>
            開始使用
          </button>
        )}
      </div>
    </div>
  )
}
