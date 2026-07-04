import { useEffect, useState } from 'react'
import { HistoryEntry, historyList, historySearch, historyDelete } from '../lib/tauri'

export function History() {
  const [entries, setEntries] = useState<HistoryEntry[]>([])
  const [query, setQuery] = useState('')

  const load = () => historyList().then(setEntries)

  useEffect(() => {
    load()
  }, [])

  useEffect(() => {
    const t = setTimeout(() => {
      if (query.trim()) historySearch(query).then(setEntries)
      else load()
    }, 200)
    return () => clearTimeout(t)
  }, [query])

  const remove = async (id: number) => {
    await historyDelete(id)
    setEntries((es) => es.filter((e) => e.id !== id))
  }

  const copy = (text: string) => navigator.clipboard.writeText(text)

  return (
    <div className="page">
      <h2>歷史紀錄</h2>
      <input
        className="search"
        value={query}
        placeholder="搜尋…"
        onChange={(e) => setQuery(e.target.value)}
      />
      <ul className="history-list">
        {entries.map((e) => (
          <li key={e.id}>
            <p className="polished">{e.polished_text}</p>
            <div className="meta">
              <span>{e.created_at}</span>
              <span className="actions">
                <button onClick={() => copy(e.polished_text)}>複製</button>
                <button onClick={() => remove(e.id)}>刪除</button>
              </span>
            </div>
          </li>
        ))}
        {entries.length === 0 && <li className="empty">尚無紀錄</li>}
      </ul>
    </div>
  )
}
