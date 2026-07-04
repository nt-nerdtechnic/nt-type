import { useEffect, useRef, useState } from 'react'
import { listen } from '@tauri-apps/api/event'
import { getAudioLevel } from '../lib/tauri'

type PipelineState =
  | 'idle'
  | 'recording'
  | 'transcribing'
  | 'polishing'
  | 'outputting'
  | 'error'

const BAR_COUNT = 24

const STATE_TEXT: Record<PipelineState, string> = {
  idle: '',
  recording: '聆聽中…',
  transcribing: '辨識中…',
  polishing: '潤飾中…',
  outputting: '輸入中…',
  error: '發生錯誤',
}

export function Capsule() {
  const [state, setState] = useState<PipelineState>('recording')
  const [bars, setBars] = useState<number[]>(Array(BAR_COUNT).fill(0.05))
  const [stream, setStream] = useState('')
  const [partial, setPartial] = useState('')
  const [errorMsg, setErrorMsg] = useState('')
  const streamRef = useRef('')

  useEffect(() => {
    const unlisteners = [
      listen<PipelineState>('pipeline:state', (e) => {
        setState(e.payload)
        if (e.payload === 'recording' || e.payload === 'idle') {
          streamRef.current = ''
          setStream('')
          setErrorMsg('')
          setPartial('')
        }
      }),
      listen<string>('pipeline:token', (e) => {
        streamRef.current += e.payload
        setStream(streamRef.current.slice(-40))
      }),
      // Live partial transcript while recording.
      listen<string>('pipeline:partial', (e) => setPartial(e.payload)),
      listen<string>('pipeline:error', (e) => setErrorMsg(e.payload)),
    ]
    return () => unlisteners.forEach((p) => p.then((un) => un()))
  }, [])

  // Poll mic level only while recording.
  useEffect(() => {
    if (state !== 'recording') return
    const t = setInterval(async () => {
      try {
        const lv = await getAudioLevel()
        const norm = Math.min(lv / 250, 1)
        setBars((b) => [...b.slice(1), Math.max(norm, 0.05)])
      } catch {
        /* ignore */
      }
    }, 70)
    return () => clearInterval(t)
  }, [state])

  return (
    <div className={`capsule capsule-${state}`}>
      {state === 'recording' ? (
        <div className="capsule-live">
          <div className="waveform">
            {bars.map((h, i) => (
              <span key={i} style={{ height: `${Math.round(h * 100)}%` }} />
            ))}
          </div>
          {partial && <div className="partial">{partial.slice(-24)}</div>}
        </div>
      ) : state === 'error' ? (
        <div className="capsule-status">
          <span>⚠️ {errorMsg || STATE_TEXT.error}</span>
        </div>
      ) : (
        <div className="capsule-status">
          <div className="spinner" />
          <span>{stream || STATE_TEXT[state]}</span>
        </div>
      )}
    </div>
  )
}
