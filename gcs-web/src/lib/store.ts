// Estado da estação: conexão com a ponte, telemetria, contagem, plano e o que a interface
// lembra. As telas assinam canais e só redesenham quando o canal delas muda.

import { useSyncExternalStore } from 'react'
import { describeLink, desktop, isDesktop, MINE, saveLink, savedLink, type LinkConfig, type LinkStatus } from './desktop'
import { fmtDist, tPlus } from './format'
import type { Sample } from './export'
import { getLang, setLang, t as tr, type Lang } from './i18n'
import { bridgeError, cmdName, eventLevel, eventName, holdReason, reasonName, resultName } from './labels'
import { setupTiles } from './tiles'
import type { AscentMsg, Flight, FlightEvent, Hello, LatLon, LaunchMsg, OnboardMsg, OrbitMsg, ParamDef, Patch, Plan, ReplayState, ServerMessage, SimMsg, StationMsg, Telemetry, TrackPoint } from '../types'

export type View = 'launch' | 'fly' | 'plan' | 'orbit' | 'pilot' | 'setup' | 'analyze'
export type Level = 'info' | 'ok' | 'warn' | 'error'
export interface LogEntry { t: number; level: Level; text: string }

export interface Settings {
  bridgeUrl: string
  tileUrl: string
  tileAttribution: string
  keepTiles: boolean
  lang: Lang
  theme: 'dark' | 'light'
  /** Fala a contagem e os eventos em voz alta. */
  voice: boolean
  /** Como a tela Órbita mostra o mundo. */
  world: 'space' | 'globe' | 'flat'
}

const DEFAULTS: Settings = {
  bridgeUrl: `ws://${location.hostname || '127.0.0.1'}:8775`,
  tileUrl: 'https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}',
  tileAttribution: 'Imagens © Esri, Maxar, Earthstar Geographics',
  keepTiles: true, lang: getLang(), theme: 'dark', voice: false, world: 'space',
}
const KEY = 'boitata.settings'

function applyLook(s: Settings) {
  setLang(s.lang)
  document.documentElement.dataset.theme = s.theme
}

function loadSettings(): Settings {
  let s = { ...DEFAULTS }
  try {
    s = { ...s, ...JSON.parse(localStorage.getItem(KEY) ?? '{}') }
  } catch {
    /* sem armazenamento: valores de fábrica */
  }
  // ?ponte=ws://host:8775/?token=... serve para abrir no tablet.
  const q = new URLSearchParams(location.search).get('ponte')
  if (q) s.bridgeUrl = q
  if (isDesktop) s.bridgeUrl = 'ws://127.0.0.1:8775'
  applyLook(s)
  return s
}

export type Channel = 'conn' | 'telemetry' | 'ui' | 'log' | 'station' | 'launch' | 'events' | 'track' | 'plan' | 'orbit' | 'flights' | 'params' | 'replay' | 'link' | 'onboard' | 'mission' | 'clock' | 'sim' | 'ascent'
const versions: Partial<Record<Channel, number>> = {}
const listeners = new Map<Channel, Set<() => void>>()

/** Redesenha o componente quando um destes canais muda. */
export function useChannels(...chs: Channel[]) {
  const key = chs.join()
  useSyncExternalStore(
    (cb) => {
      const list = key.split(',') as Channel[]
      list.forEach((c) => (listeners.get(c) ?? listeners.set(c, new Set()).get(c)!).add(cb))
      return () => list.forEach((c) => listeners.get(c)?.delete(cb))
    },
    () => (key.split(',') as Channel[]).reduce((a, c) => a + (versions[c] ?? 0), 0),
  )
}

/** Assina um canal fora do React; devolve como cancelar. */
export function listen(chs: Channel[], cb: () => void) {
  chs.forEach((c) => (listeners.get(c) ?? listeners.set(c, new Set()).get(c)!).add(cb))
  return () => chs.forEach((c) => listeners.get(c)?.delete(cb))
}

export interface MapApi {
  bounds: () => { west: number; south: number; east: number; north: number }
  zoom: () => number
  zoomBy: (d: number) => void
  flyTo: (p: LatLon, zoom?: number) => void
  fit: (pts: LatLon[]) => void
}

/** Cenário que já começa com a nave perto do porto, e os que começam com ela para pilotar. */
export const DOCKING = 'acoplagem'
const PILOTED = [DOCKING, 'acoplagem_falhas', 'volta', 'pouso_lua']
const MAX_SAMPLES = 60_000

class Station {
  settings = loadSettings()
  view: View = 'launch'
  conn: 'connecting' | 'open' | 'closed' = 'closed'
  hello: Hello | null = null
  telem: Telemetry | null = null
  station: StationMsg | null = null
  launch: LaunchMsg | null = null
  events: FlightEvent[] = []
  track: TrackPoint[] = []
  plan: Plan | null = null
  planError = ''
  planning = false
  orbit: OrbitMsg | null = null
  flights: Flight[] = []
  /** O simulador do outro lado, quando é um. */
  sim: SimMsg | null = null
  ascent: AscentMsg | null = null
  /** Gravações na memória do veículo. */
  onboard: OnboardMsg | null = null
  params: Record<string, number> = {}
  paramDefs: ParamDef[] = []
  replay: ReplayState | null = null
  samples: Sample[] = []
  log: LogEntry[] = []
  unread = 0
  follow = true
  /** O próximo clique no mapa define o local de lançamento. */
  picking = false
  toast: LogEntry | null = null
  /** Posição de quem está procurando o veículo. */
  me: (LatLon & { acc: number }) | null = null
  mapApi: MapApi | null = null

  link: LinkStatus | null = null
  linkDialog = false
  linkBusy = false
  linkError = ''

  private ws: WebSocket | null = null
  private retry = 0
  private toastTimer = 0
  private poll = 0
  private spoken = 0
  private holdSaid = ''
  private seed: string | null = null
  private geo: number | null = null

  emit(...chs: Channel[]) {
    for (const c of chs) {
      versions[c] = (versions[c] ?? 0) + 1
      listeners.get(c)?.forEach((f) => f())
    }
  }

  get live() {
    return this.conn === 'open' && !!this.telem?.connected
  }
  /** Comandos valem: ligado e não é reprodução. */
  get canCommand() {
    return this.live && !this.hello?.replay
  }

  setView(v: View) {
    this.view = v
    if (v !== 'plan') this.picking = false
    this.emit('ui')
  }
  set<K extends 'follow' | 'picking'>(k: K, v: boolean) {
    this[k] = v
    this.emit('ui')
  }
  markRead() {
    this.unread = 0
    this.emit('log')
  }

  addLog(level: Level, text: string, toast = level === 'error' || level === 'warn') {
    const e = { t: Date.now(), level, text }
    this.log.push(e)
    if (this.log.length > 500) this.log.splice(0, 100)
    this.unread++
    if (toast) {
      this.toast = e
      clearTimeout(this.toastTimer)
      this.toastTimer = window.setTimeout(() => { this.toast = null; this.emit('log') }, 6000)
    }
    this.emit('log')
  }

  saveSettings(patch: Partial<Settings>) {
    const reconnect = patch.bridgeUrl !== undefined && patch.bridgeUrl !== this.settings.bridgeUrl
    const relang = patch.lang !== undefined && patch.lang !== this.settings.lang
    this.settings = { ...this.settings, ...patch }
    applyLook(this.settings)
    setupTiles(this.settings.tileUrl, this.settings.keepTiles)
    try {
      localStorage.setItem(KEY, JSON.stringify(this.settings))
    } catch {
      /* armazenamento indisponível: vale só nesta sessão */
    }
    // Textos montados no carregamento só mudam de língua recarregando.
    if (relang) return location.reload()
    if (reconnect) this.connect()
    this.emit('ui')
  }

  say(text: string) {
    if (!this.settings.voice || typeof speechSynthesis === 'undefined') return
    const u = new SpeechSynthesisUtterance(text)
    u.lang = this.settings.lang === 'pt' ? 'pt-BR' : 'en-US'
    u.rate = 1.15
    speechSynthesis.speak(u)
  }

  // ---------- ponte ----------

  connect() {
    clearTimeout(this.retry)
    this.ws?.close()
    this.conn = 'connecting'
    this.emit('conn')
    let ws: WebSocket
    try {
      ws = new WebSocket(this.settings.bridgeUrl)
    } catch {
      this.conn = 'closed'
      this.addLog('error', tr('Endereço da ponte inválido: {u}', { u: this.settings.bridgeUrl }))
      this.emit('conn')
      return
    }
    this.ws = ws
    ws.onopen = () => {
      this.conn = 'open'
      this.samples = []
      this.addLog('ok', tr('Conectado à ponte'))
      this.emit('conn')
    }
    ws.onclose = () => {
      if (this.ws !== ws) return
      if (this.conn === 'open') this.addLog('error', tr('A conexão com a ponte caiu'))
      this.conn = 'closed'
      this.telem = null
      this.replay = null
      this.sim = null
      this.emit('conn', 'telemetry', 'replay', 'sim')
      this.retry = window.setTimeout(() => this.connect(), 2000)
    }
    ws.onmessage = (ev) => {
      if (this.ws === ws) this.handle(JSON.parse(ev.data as string) as ServerMessage)
    }
  }

  send(cmd: Record<string, unknown>) {
    if (this.ws?.readyState !== WebSocket.OPEN) {
      this.addLog('error', tr('Sem conexão com a ponte: o comando não foi enviado'))
      return
    }
    this.ws.send(JSON.stringify(cmd))
  }
  uplink(name: string, arg?: number) {
    this.send({ cmd: 'uplink', name, arg })
  }
  config(patch: Patch) {
    this.send({ cmd: 'config_set', patch })
  }

  private handle(m: ServerMessage) {
    switch (m.type) {
      case 'hello':
        this.hello = m
        this.seed = this.link?.config?.kind === 'simulator' && !this.link.config.scenario ? this.link.config.preset : null
        this.emit('conn')
        break
      case 'telemetry':
        this.onTelemetry(m)
        break
      case 'station': {
        this.station = m
        if (this.seed) {
          // Simulador do app: a cópia de treino recebe o veículo escolhido e um local.
          const p = this.seed === MINE ? undefined : this.hello?.presets.find((x) => x.id === this.seed)?.profile
          this.seed = null
          const site = m.site ?? { lat: -2.3733, lon: -44.3964, elev: 40 }
          if (p || !m.site) {
            this.config({ site, ...(p ? { profile: p } : {}) })
            break
          }
        }
        if (!m.site && this.view === 'launch') this.view = 'plan'
        this.emit('station', 'ui')
        break
      }
      case 'launch':
        this.onLaunch(m)
        break
      case 'events':
        this.events = m.events
        this.emit('events')
        break
      case 'event': {
        this.events = [...this.events, m.event]
        const name = eventName(m.event.code, m.event.body)
        this.addLog(eventLevel(m.event.code) === 'warn' ? 'warn' : 'ok', m.event.t === null ? name : `${name} · ${tPlus(m.event.t)} · ${fmtDist(m.event.alt)}`)
        this.say(name)
        // Solta em órbita, o que interessa é o espaço.
        if (m.event.code === 'Separation' && this.view === 'fly') this.setView('orbit')
        this.emit('events')
        break
      }
      case 'track_reset':
        this.track = []
        this.samples = []
        this.emit('track')
        break
      case 'track':
        this.track.push(...m.points)
        this.emit('track')
        break
      case 'ack':
        // Um toque no manche por vez: só interessa o que foi recusado.
        if (m.result === 'Ok' && ['Point', 'Turn', 'Spin', 'Translate', 'EngineCut'].includes(m.cmd)) break
        this.addLog(m.result === 'Ok' ? 'ok' : 'error', `${cmdName(m.cmd)}: ${resultName(m.result)}${m.reason !== 'None' ? ` (${reasonName(m.reason)})` : ''}`)
        break
      case 'params':
        this.params = m.values
        this.paramDefs = m.defs
        this.emit('params')
        break
      case 'param':
        this.params = { ...this.params, [m.name]: m.value }
        this.emit('params')
        break
      case 'plan':
        this.plan = m.plan
        this.planError = m.error ?? ''
        this.planning = false
        this.emit('plan')
        break
      case 'orbit':
        this.orbit = m
        this.emit('orbit')
        break
      case 'sim': {
        const was = this.sim
        this.sim = m.sim
        if (was && m.sim && was.run !== m.sim.run) {
          this.addLog('ok', tr('Simulador recomeçado'), true)
          this.setView(PILOTED.includes(m.sim.scenario ?? '') ? 'pilot' : m.sim.mission && m.sim.mission.status !== 'pad' ? 'orbit' : 'launch')
        }
        if (!was && PILOTED.includes(m.sim?.scenario ?? '') && (this.view === 'launch' || this.view === 'plan')) this.setView('pilot')
        if (was?.mission && m.sim?.mission && was.mission.status !== m.sim.mission.status) {
          if (m.sim.mission.status === 'done') this.addLog('ok', tr('Missão cumprida'), true)
          if (m.sim.mission.status === 'failed') this.addLog('error', tr('Missão perdida'))
        }
        if (was?.mission?.autopilot && m.sim?.mission && !m.sim.mission.autopilot) this.addLog('warn', tr('O piloto automático saiu: agora as queimas são as suas'))
        if (was || m.sim) this.emit('sim')
        break
      }
      case 'ascent':
        this.ascent = m
        this.emit('ascent')
        break
      case 'onboard':
        this.onboard = m
        this.emit('onboard')
        break
      case 'flights':
        this.flights = m.flights
        this.emit('flights')
        break
      case 'replay':
        this.replay = m
        this.emit('replay')
        break
      case 'notice':
        if (m.key === 'motors') this.addLog('ok', tr('Motores importados: {n}', { n: m.names.join(', ') }), true)
        if (m.key === 'onboard') this.addLog('ok', tr('Gravação de bordo salva: {n}', { n: m.names.map((x) => x.split(/[\\/]/).pop()).join(', ') }), true)
        break
      case 'error':
        this.planning = false
        this.addLog('error', bridgeError(m.message))
        break
    }
  }

  private onTelemetry(m: Telemetry) {
    this.telem = m
    const last = this.samples.at(-1)
    const t = m.t_ms / 1000
    // Voltou no tempo: reinício do veículo ou salto na reprodução.
    if (last && t < last.t - 1) this.samples = []
    if (m.connected && (!last || t > last.t)) {
      this.samples.push({ t, alt: m.alt, vz: m.vz, speed: m.speed, g: m.g, tilt: m.tilt, batt: m.batt, loss: m.loss, lat: m.lat, lon: m.lon, state: m.state ?? '' })
      // Voo muito longo: metade da resolução, o voo inteiro.
      if (this.samples.length > MAX_SAMPLES) this.samples = this.samples.filter((_, i) => i % 2 === 0)
    }
    this.emit('telemetry')
  }

  private onLaunch(m: LaunchMsg) {
    const was = this.launch
    this.launch = m
    if (m.phase === 'counting') {
      const s = Math.ceil(m.left)
      if (s !== this.spoken && s > 0 && (s <= 10 || s === 30 || s === 60 || s % 300 === 0)) {
        this.say(s <= 10 ? String(s) : s < 60 ? tr('{n} segundos', { n: s }) : tr('{n} minutos', { n: s / 60 }))
      }
      this.spoken = s
      this.holdSaid = ''
    }
    if (m.phase === 'hold' && was?.phase !== 'hold' && this.holdSaid !== m.reason) {
      this.holdSaid = m.reason
      this.addLog('warn', tr('Contagem parada: {r}', { r: holdReason(m.reason) }))
      this.say(tr('Contagem parada'))
    }
    if (m.phase === 'misfire' && was?.phase !== 'misfire') {
      this.addLog('error', tr('Falha de ignição: ninguém se aproxima da rampa'))
      this.say(tr('Falha de ignição'))
    }
    this.emit('launch')
  }

  // ---------- quem procura o veículo ----------

  locate() {
    if (this.geo !== null || !navigator.geolocation) return
    this.geo = navigator.geolocation.watchPosition(
      (p) => {
        this.me = { lat: p.coords.latitude, lon: p.coords.longitude, acc: p.coords.accuracy }
        this.emit('ui')
      },
      () => {
        this.geo = null
        this.addLog('error', tr('Não foi possível obter sua posição'))
      },
      { enableHighAccuracy: true, maximumAge: 2000 },
    )
  }

  // ---------- app desktop ----------

  async initDesktop() {
    this.link = await desktop.status().catch(() => null)
    const last = savedLink()
    if (!this.link?.running && last && last.kind !== 'simulator') await this.startLink(last)
    else if (!this.link?.running) this.openLinkDialog()
    else this.connect()
    clearInterval(this.poll)
    // A ponte pode morrer sozinha (rádio arrancado, porta ocupada).
    this.poll = window.setInterval(async () => {
      const was = this.link?.running
      this.link = await desktop.status().catch(() => this.link)
      if (was && !this.link?.running) {
        this.linkError = this.link?.log.slice(-4).join('\n') ?? ''
        this.openLinkDialog()
      }
      if (this.linkDialog) this.emit('link')
    }, 1500)
  }
  openLinkDialog() {
    this.linkDialog = true
    this.emit('link')
  }
  closeLinkDialog() {
    this.linkDialog = false
    this.emit('link')
  }
  async startLink(c: LinkConfig) {
    this.linkBusy = true
    this.linkError = ''
    this.emit('link')
    try {
      this.link = await desktop.start(c)
      this.settings.bridgeUrl = this.link.bridge_url
      if (c.kind !== 'replay') saveLink(c)
      this.linkDialog = false
      this.addLog('ok', tr('Conexão: {c}', { c: describeLink(c) }))
      this.track = []
      this.events = []
      if (c.kind === 'replay') this.setView('fly')
      this.connect()
    } catch (e) {
      this.linkError = String(e)
      this.linkDialog = true
    } finally {
      this.linkBusy = false
      this.emit('link', 'track', 'events')
    }
  }
  async stopLink() {
    this.link = await desktop.stop().catch(() => this.link)
    clearTimeout(this.retry)
    const ws = this.ws
    this.ws = null
    ws?.close()
    this.conn = 'closed'
    this.telem = null
    this.emit('conn', 'telemetry')
    this.openLinkDialog()
  }
}

export const station = new Station()
