// Integração com o aplicativo desktop (Tauri). No navegador nada disso roda: a ponte é
// iniciada à mão e a interface só conecta no WebSocket.

import { t } from './i18n'
import { presetName, SCENARIO } from './labels'

/** O simulador voa o perfil que está em Planejar. */
export const MINE = 'meu'

export const isDesktop = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

export const FAILS = ['ignition', 'drogue', 'main', 'baro', 'gps', 'continuity', 'radio', 'reset', 'engine', 'second_stage', 'burn', 'thruster', 'sensor', 'camera'] as const

export type LinkConfig =
  | { kind: 'simulator'; preset: string; scenario?: string; time_scale?: number; fail?: string[] }
  | { kind: 'serial'; port: string; baud: number }
  | { kind: 'udp'; listen: string }
  | { kind: 'tcp'; address: string }
  | { kind: 'replay'; file: string }

export interface LinkStatus { running: boolean; config: LinkConfig | null; exit_code: number | null; bridge_url: string; log: string[] }
export interface FlightLog { name: string; path: string; bytes: number; modified: number }
export interface PortInfo { name: string; description: string }

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import('@tauri-apps/api/core')
  return invoke<T>(cmd, args)
}

export const desktop = {
  serialPorts: () => call<PortInfo[]>('serial_ports'),
  start: (config: LinkConfig) => call<LinkStatus>('start_link', { config }),
  stop: () => call<LinkStatus>('stop_link'),
  status: () => call<LinkStatus>('link_status'),
  logs: () => call<FlightLog[]>('list_logs'),
}

export function describeLink(c: LinkConfig | null): string {
  if (!c) return t('desconectado')
  switch (c.kind) {
    case 'simulator': return `${t('Simulador')} · ${c.scenario ? t(SCENARIO[c.scenario]?.[0] ?? c.scenario) : c.preset === MINE ? t('Meu veículo') : presetName(c.preset)}${c.time_scale && c.time_scale > 1 ? ` · ${c.time_scale}×` : ''}`
    case 'serial': return `${t('Rádio')} ${c.port} · ${c.baud}`
    case 'udp': return `UDP ${c.listen}`
    case 'tcp': return `TCP ${c.address}`
    case 'replay': return `${t('Reprodução')} · ${c.file.split(/[\\/]/).pop()}`
  }
}

const KEY = 'boitata.link'
export function savedLink(): LinkConfig | null {
  try {
    const raw = localStorage.getItem(KEY)
    return raw ? (JSON.parse(raw) as LinkConfig) : null
  } catch {
    return null
  }
}
export function saveLink(c: LinkConfig) {
  try {
    localStorage.setItem(KEY, JSON.stringify(c))
  } catch {
    /* sem armazenamento: só não lembra na próxima vez */
  }
}
