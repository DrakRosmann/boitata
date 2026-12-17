// A nave entre uma telemetria e outra. Ela chega cinco vezes por segundo; a tela anda a cada quadro,
// então a posição e a atitude são previstas com as velocidades e alisadas.

import { add, dominant, mul, norm, relative, sub, type BodyId, type State, type V3 } from './astro'
import { lvlh, qangle, qmul, qturn, seen, toward, type Angles, type Quat } from './attitude'
import { listen, station } from './store'
import type { CraftNow, DockPort } from '../types'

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
}

interface At<T> { v: T; at: number }
const TAU = 0.12

class Pilot {
  /** O último quadro desenhado, para os números da tela. */
  view: Live | null = null
  private craft: At<CraftNow> | null = null
  private traj: At<{ ms: number; r: V3; v: V3 }> | null = null
  private port: At<DockPort> | null = null
  private q: Quat | null = null
  private pos: V3 | null = null
  private last = 0

  constructor() {
    listen(['telemetry'], () => {
      const t = station.telem, now = performance.now()
      if (!t?.craft || !t.traj) { this.craft = this.traj = this.port = this.q = this.pos = this.view = null; return }
      if (this.craft?.v.t_ms !== t.craft.t_ms) this.craft = { v: t.craft, at: now }
      if (this.traj?.v.ms !== t.traj.ms) this.traj = { v: t.traj, at: now }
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
    return { ms, state, body, rel, q, goal: c.v.goal, level: seen(lvlh(rel), q), error: seen(dock ? dock.q : c.v.goal, q), rate: c.v.rate, craft: c.v, dock }
  }
}

export const pilot = new Pilot()
