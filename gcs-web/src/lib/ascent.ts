// O voo previsto, para pôr ao lado do medido: valores num instante e a sequência de acontecimentos.

import type { AscentMsg, FlightEvent, Plan } from '../types'

/** Num instante do voo: m, m/s e g. */
export interface Expected { t: number; alt: number; v: number; g: number }

export function expectedTrack(climb: AscentMsg['climb'], plan: Plan | null): Expected[] {
  if (climb) return climb.points.map((p) => ({ t: p[0], alt: p[1] * 1000, v: p[6] * 1000, g: p[5] }))
  return plan?.track ?? []
}

export function expectedAt(track: Expected[], t: number | null | undefined): Expected | null {
  if (t === null || t === undefined || !track.length || t < track[0].t || t > track[track.length - 1].t) return null
  let a = 0, b = track.length - 1
  while (b - a > 1) {
    const m = (a + b) >> 1
    if (track[m].t <= t) a = m
    else b = m
  }
  const [p, q] = [track[a], track[b]]
  const k = q.t > p.t ? (t - p.t) / (q.t - p.t) : 0
  const mix = (x: number, y: number) => x + (y - x) * k
  return { t, alt: mix(p.alt, q.alt), v: mix(p.v, q.v), g: mix(p.g, q.g) }
}

export interface Step { code: string; /** Previsto, s */ plan: number | null; /** Quando foi */ at: number | null; alt: number | null }

/** Acontecimentos previstos, com a hora dos que já foram. A nave solta é a chegada à órbita. */
export function sequence(climb: AscentMsg['climb'], plan: Plan | null, events: FlightEvent[], maxQ: number | null): Step[] {
  const want = climb
    ? climb.marks.map((m) => ({ code: m.code === 'Orbit' ? 'Separation' : m.code, t: m.t, alt: m.alt * 1000 }))
    // A placa percebe a ignição do estágio seguinte, mas não a hora em que o vazio se solta.
    : plan?.events.filter((e) => e.code !== 'Staging') ?? []
  const used = new Map<string, number>()
  const steps: Step[] = want.map((w) => {
    // O segundo fim de queima previsto é o segundo que aconteceu.
    const n = used.get(w.code) ?? 0
    used.set(w.code, n + 1)
    const e = events.filter((x) => x.code === w.code)[n]
    const at = w.code === 'MaxQ' ? maxQ : e ? e.t ?? 0 : null
    return { code: w.code, plan: w.t, at, alt: e?.alt ?? w.alt }
  })
  // O voo previsto já conta a decolagem; o do foguete começa nela.
  if (steps.length && steps[0].code !== 'Liftoff') {
    const e = events.find((x) => x.code === 'Liftoff')
    steps.unshift({ code: 'Liftoff', plan: 0, at: e ? e.t ?? 0 : null, alt: 0 })
  }
  return steps
}

/** Quantos passos já foram, com a fração até o próximo. */
export function progress(steps: Step[], t: number | null): number {
  const last = steps.findLastIndex((s) => s.at !== null)
  if (last < 0 || t === null) return 0
  const next = steps[last + 1]
  if (!next || next.plan === null) return last
  const from = steps[last].at!
  return last + Math.min(0.95, Math.max(0, (t - from) / Math.max(0.1, next.plan - (steps[last].plan ?? from))))
}
