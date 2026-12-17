// A nave entre uma telemetria e outra. Ela chega cinco vezes por segundo; a tela anda a cada quadro,
// então a posição e a atitude são previstas com as velocidades e alisadas.

import { add, BODY, dominant, kepler, mul, norm, relative, sub, type BodyId, type State, type V3 } from './astro'
import { lvlh, qangle, qmul, qturn, seen, toward, type Angles, type Quat } from './attitude'
import { listen, station } from './store'
import type { CraftNow, DockPort, EntryNow, LanderNow } from '../types'

export interface Live {
  ms: number
  /** Em volta da Terra, km e km/s, e em relação ao astro que manda. */
  state: State; body: BodyId; rel: State
  q: Quat; goal: Quat
  /** Atitude vista do horizonte local. */
  level: Angles
  /** Quanto ela está fora do que foi pedido, ou do alinhamento com o porto. */
  error: Angles
  rate: V3
  craft: CraftNow
  dock: (Pick<DockPort, 'pos' | 'vel' | 'q' | 'state'>) | null
  /** Onde a câmera vê o porto, se não for onde o sensor diz, e se ela tem imagem. */
  camera: { pos: V3; on: boolean } | null
  entry: EntryNow | null
  /** Paraquedas de freio abertos. */
  chute: boolean
  land: LanderNow | null
}

interface At<T> { v: T; at: number }
const TAU = 0.12

class Pilot {
  /** O último quadro desenhado, para os números da tela. */
  view: Live | null = null
  private craft: At<CraftNow> | null = null
  private traj: At<{ ms: number; r: V3; v: V3 }> | null = null
  private port: At<DockPort> | null = null
  private ground: At<LanderNow> | null = null
  private off: [number, number] = [0, 0]
  private q: Quat | null = null
  private pos: V3 | null = null
  private last = 0
  private drawn = 0

  constructor() {
    listen(['telemetry'], () => {
      const t = station.telem, now = performance.now()
      if (!t?.craft || !t.traj) { this.craft = this.traj = this.port = this.ground = this.q = this.pos = this.view = null; return }
      if (this.craft?.v.t_ms !== t.craft.t_ms) this.craft = { v: t.craft, at: now }
      if (this.traj?.v.ms !== t.traj.ms) this.traj = { v: t.traj, at: now }
      if (!t.lander) this.ground = null
      else if (this.ground?.v.t_ms !== t.lander.t_ms) this.ground = { v: t.lander, at: now }
      if (!t.dock) this.port = this.pos = null
      else if (this.port?.v.t_ms !== t.dock.t_ms) this.port = { v: t.dock, at: now }
    })
  }

  /** Como ela deve estar neste quadro. */
  now(at = performance.now()): Live | null {
    const c = this.craft, j = this.traj
    if (!c || !j) return null
    const s = station.sim
    // Sem notícia há um segundo (pausa, sinal perdido), fica onde estava.
    const speed = s?.paused || !station.live ? 0 : s?.rate ?? 1
    const since = (t: number) => Math.min(1, (at - t) / 1000) * speed
    const k = 1 - Math.exp(-Math.min(0.5, (at - this.last) / 1000) / TAU)
    this.last = at
    const dt = since(j.at)
    const state = { r: add(j.v.r, mul(j.v.v, dt)), v: j.v.v }, ms = j.v.ms + dt * 1000
    const body = dominant(state.r, ms), rel = relative(state, body, ms)
    // Acelerado, um passo é uma volta inteira: prever não ajuda.
    const want = speed > 20 ? c.v.q : qmul(c.v.q, qturn(mul(c.v.rate, since(c.at))))
    this.q = this.q && qangle(this.q, want) < 30 ? toward(this.q, want, k) : want
    const q = this.q
    let dock: Live['dock'] = null
    if (this.port) {
      const p = this.port.v, ahead = add(p.pos, mul(p.vel, p.state === 'Docked' ? 0 : -since(this.port.at)))
      this.pos = this.pos && norm(sub(ahead, this.pos)) < 5 ? add(this.pos, mul(sub(ahead, this.pos), k)) : ahead
      dock = { pos: this.pos, vel: p.vel, q: p.q, state: p.state }
    }
    // O desvio entre a câmera e o sensor muda devagar: alisado, não treme com o atraso de um para o outro.
    const cam = dock && s?.mission?.camera
    let camera: Live['camera'] = null
    if (cam && this.port) {
      const p = this.port.v.pos, slow = 1 - Math.exp(-Math.min(0.5, (at - this.drawn) / 1000) / 0.8)
      this.off = this.off.map((v, i) => v + (cam.pos[i + 1] - p[i + 1] - v) * slow) as [number, number]
      if (Math.hypot(...this.off) < 0.04) camera = { pos: dock!.pos, on: cam.on }
      else camera = { pos: add(dock!.pos, [0, ...this.off]), on: cam.on }
    }
    this.drawn = at
    let land: LanderNow | null = null
    if (this.ground) {
      const g = this.ground.v, d = g.contact === 'Flying' ? since(this.ground.at) : 0
      land = { ...g, x: g.x - g.v[0] * d, y: g.y - g.v[1] * d, h: Math.max(0, g.h + g.v[2] * d) }
    }
    const tm = station.telem!
    const chute = tm.state === 'Drogues' && tm.deploy.drogue_ok
    // Na água, o pano já caiu.
    const entry = tm.entry && tm.state === 'Down' ? { ...tm.entry, mains: 0 } : tm.entry
    return { camera, entry, chute, land, ms, state, body, rel, q, goal: c.v.goal, level: seen(land ? land.q : lvlh(rel), q), error: seen(dock ? dock.q : c.v.goal, q), rate: c.v.rate, craft: c.v, dock }
  }
}

/** A estação na hora `ms`, se o simulador contou onde ela está. */
export function stationAt(ms: number): State | null {
  const s = station.sim, at = s?.mission?.station
  return at ? kepler(at, (ms - s.epoch) / 1000, BODY.earth.mu) : null
}

export const pilot = new Pilot()
