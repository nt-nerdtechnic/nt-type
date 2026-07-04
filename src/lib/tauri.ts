import { invoke } from '@tauri-apps/api/core'

export type OutputMode = 'keyboard' | 'clipboard'

export interface Config {
  output_mode: OutputMode
  polish_enabled: boolean
  ollama_url: string
  ollama_model: string
  language: string
  dictionary: string[]
  whisper_model: string
  input_device: string
}

export interface WhisperModel {
  size: string
  downloaded: boolean
  mb: number
}

export interface HistoryEntry {
  id: number
  created_at: string
  raw_text: string
  polished_text: string
  language: string | null
  duration_ms: number | null
}

export interface DictEntry {
  id: number
  word: string
  pronunciation: string | null
}

export interface VersionInfo {
  hash: string
  built_unix: number
}

export const appVersion = () => invoke<VersionInfo>('app_version')

export const checkAccessibility = () => invoke<boolean>('check_accessibility')
export const requestAccessibility = () => invoke('request_accessibility')

export const startRecording = () => invoke('start_recording')
export const stopRecording = () => invoke('stop_recording')
export const getAudioLevel = () => invoke<number>('audio_level')

export const getConfig = () => invoke<Config>('get_config')
export const setConfig = (config: Config) => invoke('set_config', { config })
export const checkOllama = (url: string) => invoke<boolean>('check_ollama', { url })
export const listOllamaModels = (url: string) =>
  invoke<string[]>('list_ollama_models', { url })
export const listInputDevices = () => invoke<string[]>('list_input_devices')
export const enableFnHold = () => invoke('enable_fn_hold')

export const historyList = (limit = 100) =>
  invoke<HistoryEntry[]>('history_list', { limit })
export const historySearch = (query: string) =>
  invoke<HistoryEntry[]>('history_search', { query })
export const historyDelete = (id: number) => invoke('history_delete', { id })

export const whisperModels = () => invoke<WhisperModel[]>('whisper_models')
export const downloadWhisperModel = (size: string) =>
  invoke('download_whisper_model', { size })

export const dictList = () => invoke<DictEntry[]>('dict_list')
export const dictAdd = (word: string, pronunciation?: string) =>
  invoke('dict_add', { word, pronunciation: pronunciation ?? null })
export const dictDelete = (id: number) => invoke('dict_delete', { id })
