// Planejador de manobras: o plano em edição, a trajetória que ele dá e o relógio da vista 3D.
// O plano fica guardado no perfil, na ponte; aqui mora a cópia que a pessoa está mexendo.

import * as A from './astro'
import { t as tr } from './i18n'
import { station } from './store'
import type { Profile, SavedPlan } from '../types'

export interface MNode extends A.Node { id: number }
/** Segundos simulados por segundo. */
export const RATES = [1, 60, 600, 3600, 86_400, 864_000]
const REBASE_MS = 30_000

/** O mesmo plano, a menos do arredondamento na ida e volta pela ponte. */
export function samePlan(a: SavedPlan | null, b: SavedPlan | null) {
  if (!a || !b) return !a === !b
  return Math.abs(a.t0 - b.t0) < 1 && a.nodes.length === b.nodes.length && a.r.every((x, i) => Math.abs(x - b.r[i]) < 1e-3)
    && a.nodes.every((n, i) => Math.abs(n.t - b.nodes[i].t) < 1 && n.dv.every((x, k) => Math.abs(x - b.nodes[i].dv[k]) < 1e-4))
}

class Mission {
  t0 = 0
  r: A.V3 = [0, 0, 0]
  v: A.V3 = [0, 0, 0]
  nodes: MNode[] = []
  traj: A.Trajectory | null = null
  sel: number | null = null
  focus: A.BodyId = 'earth'
  /** Instante mostrado; `null` = agora, ao vivo. */
  time: number | null = null
  rate = 0
  busy = false
  note = ''
  /** Pede à vista para enquadrar a trajetória. */
  fit = 0
  /** Enquadra só a queima escolhida. */
  near = false
  private ids = 1
  private saved: SavedPlan | null = null
  private who = ''
  private saving = 0
  private raf = 0
  private sent = 0
  private based = 0
  private body: A.BodyId | null = null
  private lit = false

  get ready() { return this.t0 > 0 }
  get now() { return station.telem?.t ?? Date.now() }
  get clock() { return this.time ?? this.now }
  get space() { return station.station?.profile.space ?? null }
  get target(): A.BodyId | null {
    const m = this.space?.mission
    return m === 'moon' || m === 'mars' || m === 'venus' ? m : null
  }
  get plan(): A.FlightPlan { return { t0: this.t0, r: this.r, v: this.v, nodes: this.nodes } }
  get selected() { return this.nodes.find((n) => n.id === this.sel) ?? null }
  /** A última órbita ainda dá uma volta: as manobras prontas saem dela. */
  get lastLeg() { return this.traj?.legs.at(-1) ?? null }
  get endTime() { return this.traj?.legs.at(-1)?.points.at(-1)?.t ?? this.now }

  /** Acompanha o perfil e a posição da nave. Chamado a cada telemetria e a cada mudança da estação. */
  sync() {
    const p = station.station?.profile
    const s = station.telem?.sat
    if (!p) return
    const who = [p.name, p.space.mission, p.space.name, station.orbit?.onboard ? 'gps' : p.space.tle1, p.space.parking.perigee_km, p.space.parking.apogee_km, p.space.parking.inc, p.space.parking.epoch_ms].join('|')
    const remote = p.space.plan ?? null
    const other = who !== this.who
    if (other || (!samePlan(remote, this.saved) && !this.saving && Date.now() - this.sent > 2000)) {
      if (other) { this.time = null; this.rate = 0; this.sel = null; this.note = ''; this.focus = 'earth'; this.fit++ }
      this.who = who
      this.saved = remote
      if (p.space.plan) {
        this.t0 = p.space.plan.t0; this.r = p.space.plan.r; this.v = p.space.plan.v
        this.nodes = p.space.plan.nodes.map((n) => ({ ...n, id: this.ids++ }))
        this.refresh()
      } else if (other || this.nodes.length) {
        this.nodes = []
        this.t0 = 0
        this.traj = null
        // A queima acabou: enquadra a órbita nova.
        if (this.time === null) { this.near = false; this.fit++ }
        station.emit('mission')
      }
    }
    // Ao vivo, a vista acompanha a nave de um astro para o outro.
    if (s?.r && s.body !== this.body) {
      if (this.body && this.focus === this.body && this.time === null) { this.focus = s.body; this.near = false; this.fit++ }
      this.body = s.body
    }
    const lit = !!station.sim?.mission?.burning
    if (this.lit && !lit && !this.nodes.length && s?.r) {
      // Motor apagado: mostra a órbita que ficou.
      if (this.time === null) { this.near = false; this.fit++ }
      this.rebase()
    }
    this.lit = lit
    if (!s || this.nodes.length || this.busy) return
    // Sem manobras, o ponto de partida é onde a nave está. Se ela mudou de órbita, atualiza já.
    const now = this.now
    const drift = this.t0 && Math.abs(now - this.t0) < REBASE_MS * 1.5 ? A.norm(A.sub(A.kepler({ r: this.r, v: this.v }, (now - this.t0) / 1000, A.BODY.earth.mu).r, s.r)) : Infinity
    // Com o tempo acelerado ou o motor aceso, no máximo uma conta por segundo.
    if (Date.now() - this.based > 1000 && (Math.abs(now - this.t0) > REBASE_MS || drift > (station.sim?.mission?.burning ? 1 : 100))) this.rebase()
  }

  /** Recomeça o plano de onde a nave está agora; as queimas que já passaram saem. */
  rebase() {
    const s = station.telem?.sat
    if (!s?.r) return
    this.based = Date.now()
    this.t0 = this.now; this.r = s.r; this.v = s.v
    this.nodes = this.nodes.filter((n) => n.t > this.t0)
    this.changed(this.nodes.length > 0)
  }

  /** Distância entre a nave e o ponto em que o plano a põe agora, km. */
  get drift(): number | null {
    const s = station.telem?.sat, l = this.traj?.legs
    if (!s?.r || !l || !this.nodes.length || this.now < this.t0) return null
    const leg = l.findLast((x) => x.points[0].t <= this.now) ?? l[0]
    return this.now > leg.points.at(-1)!.t ? null : A.norm(A.sub(A.at(leg.points, this.now).r, s.r))
  }

  state(ms: number): A.Point | null {
    const l = this.traj?.legs
    return l?.length ? A.at((l.findLast((x) => x.points[0].t <= ms) ?? l[0]).points, ms) : null
  }

  private refresh() {
    this.traj = this.t0 ? A.fly(this.plan, this.target) : null
    station.emit('mission')
  }

  private changed(save = true) {
    this.nodes.sort((a, b) => a.t - b.t)
    this.refresh()
    if (!save) return
    clearTimeout(this.saving)
    this.saving = window.setTimeout(() => {
      this.saving = 0
      const p = station.station?.profile
      if (!p) return
      const plan = this.nodes.length ? { t0: this.t0, r: this.r, v: this.v, nodes: this.nodes.map(({ t, dv }) => ({ t, dv })) } : null
      this.saved = plan
      this.sent = Date.now()
      station.config({ profile: { ...p, space: { ...p.space, plan } } })
    }, 500)
  }

  addNode(t: number, dv: A.V3 = [0, 0, 0]) {
    if (!this.ready || this.nodes.length >= 40) return
    const n = { id: this.ids++, t: Math.max(t, this.t0 + 1000), dv }
    this.nodes = [...this.nodes, n]
    this.sel = n.id
    this.changed()
  }
  setNode(id: number, patch: Partial<A.Node>) {
    const i = this.nodes.findIndex((n) => n.id === id)
    if (i < 0) return
    const n = { ...this.nodes[i], ...patch }
    // Uma queima não passa por cima da vizinha.
    const lo = (this.nodes[i - 1]?.t ?? this.t0) + 1000, hi = (this.nodes[i + 1]?.t ?? Infinity) - 1000
    n.t = Math.max(lo, Math.min(hi, n.t))
    n.dv = n.dv.map((x) => (Number.isFinite(x) ? Math.max(-20_000, Math.min(20_000, x)) : 0)) as A.V3
    this.nodes = this.nodes.map((x) => (x.id === id ? n : x))
    // Ao arrastar, no máximo uma conta por quadro.
    if (!this.raf) this.raf = requestAnimationFrame(() => { this.raf = 0; this.changed() })
  }
  removeNode(id: number) {
    this.nodes = this.nodes.filter((n) => n.id !== id)
    if (this.sel === id) this.sel = null
    this.changed()
  }
  clear() {
    this.nodes = []
    this.sel = null
    this.note = ''
    this.time = null
    this.rate = 0
    this.focus = 'earth'
    this.changed()
    if (station.telem?.sat) this.rebase()
    this.fit++
  }
  select(id: number | null) {
    this.sel = id
    station.emit('mission')
  }
  setFocus(b: A.BodyId) {
    this.focus = b
    this.near = false
    this.fit++
    station.emit('mission')
  }
  setTime(t: number | null, rate = 0) {
    this.time = t
    this.rate = rate
    station.emit('clock')
  }
  /** Mostra a queima de perto, no instante dela. */
  goTo(id: number) {
    const n = this.traj?.nodes.find((x) => (x.node as MNode).id === id)
    this.sel = id
    if (n) { this.focus = n.body; this.time = n.state.t; this.rate = 0; this.near = true; this.fit++ }
    station.emit('mission', 'clock')
  }
  frame() {
    this.near = false
    this.fit++
    station.emit('mission')
  }

  /** Manobras prontas a partir da última órbita do plano. */
  append(f: (s: A.Point, body: A.BodyId) => A.Node[] | null) {
    const l = this.lastLeg
    if (!l) return
    this.note = ''
    // Não começa no passado nem em cima da última queima.
    const from = this.nodes.length ? l.points[0] : A.at(l.points, Math.max(l.points[0].t, this.now))
    const made = f(from, l.body)
    if (!made?.length) return this.fail(tr('Não dá para fazer isso a partir desta órbita.'))
    const add = made.map((n) => ({ ...n, id: this.ids++ }))
    this.nodes = [...this.nodes, ...add]
    this.sel = add[0].id
    this.changed()
  }
  fail(text: string) {
    this.note = text
    station.emit('mission')
  }

  /** Conta pesada: mostra "calculando" antes de prender a tela. */
  run(f: () => A.FlightPlan | null, focus: A.BodyId = 'earth') {
    this.busy = true
    this.note = ''
    station.emit('mission')
    setTimeout(() => {
      let p: A.FlightPlan | null = null
      try { p = f() } catch (e) { console.error(e) }
      this.busy = false
      if (!p) return this.fail(tr('Nenhuma trajetória encontrada com essas condições.'))
      this.t0 = p.t0; this.r = p.r; this.v = p.v
      this.nodes = p.nodes.map((n) => ({ ...n, id: this.ids++ }))
      this.sel = this.nodes[0]?.id ?? null
      this.focus = focus
      this.near = false
      this.time = this.nodes[0]?.t ?? null
      this.rate = 0
      this.fit++
      this.changed()
    }, 30)
  }
}

export const mission = new Mission()

/** Muda um pedaço da nave no perfil. */
export function setSpace(patch: Partial<Profile['space']>) {
  const p = station.station?.profile
  if (p) station.config({ profile: { ...p, space: { ...p.space, ...patch } } })
}
