import React from 'react'
import ReactDOM from 'react-dom/client'
import { getCurrentWindow } from '@tauri-apps/api/window'
import App from './App'
import { Capsule } from './components/Capsule'
import './styles.css'

const isCapsule = getCurrentWindow().label === 'capsule'

ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
  <React.StrictMode>{isCapsule ? <Capsule /> : <App />}</React.StrictMode>
)
