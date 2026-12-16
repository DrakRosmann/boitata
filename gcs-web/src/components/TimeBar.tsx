// Relógio da vista 3D: agora, ou qualquer instante do plano.

import { DAY } from '../lib/astro'
import { clock, dateTime } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { BODY_NAME } from '../lib/labels'
import { mission, RATES } from '../lib/mission'
import { useChannels } from '../lib/store'

const rateName = (r: number) => (r === 1 ? '1×' : r < 3600 ? tr('{n} min/s', { n: r / 60 }) : r < 86_400 ? tr('{n} h/s', { n: r / 3600 }) : tr('{n} d/s', { n: r / 86_400 }))

export function TimeBar() {
  useChannels('mission', 'clock', 'telemetry')
  if (!mission.ready || !mission.traj) return null
  const a = Math.min(mission.t0, mission.now), b = Math.max(mission.endTime, a + 60_000), t = Math.max(a, Math.min(b, mission.clock))
  const marks = [
    ...mission.nodes.map((n, i) => ({ t: n.t, l: String(i + 1), title: tr('Queima {n}', { n: i + 1 }), id: n.id })),
    ...mission.traj.approaches.filter((x) => mission.nodes.every((n) => Math.abs(n.t - x.t) > (b - a) / 60)).map((x) => ({ t: x.t, l: '◦', title: tr('Passagem: {b}', { b: BODY_NAME[x.body] }), id: 0 })),
  ]
  const live = mission.time === null
  const faster = RATES[Math.min(RATES.length - 1, RATES.findIndex((r) => r >= (b - a) / 1000 / 40) >>> 0)] ?? RATES[RATES.length - 1]
  return (
    <div className="timebar">
      <button className={`btn ${live ? 'on' : ''}`} onClick={() => mission.setTime(null)}>{tr('Agora')}</button>
      <button className="btn" aria-label={mission.rate ? tr('Pausar') : tr('Rodar o tempo')} onClick={() => mission.setTime(t >= b ? a : t, mission.rate ? 0 : faster)}>{mission.rate ? '❚❚' : '▶'}</button>
      <div className="tl3">
        <input type="range" min={0} max={10_000} value={((t - a) / (b - a)) * 10_000} aria-label={tr('Instante mostrado')} onChange={(e) => mission.setTime(a + (+e.target.value / 10_000) * (b - a))} />
        {marks.map((m, i) => <button key={i} style={{ left: `${((m.t - a) / (b - a)) * 100}%` }} title={m.title} onClick={() => (m.id ? mission.goTo(m.id) : mission.setTime(m.t))}>{m.l}</button>)}
      </div>
      <span className="t3">{Math.abs(t - mission.now) < DAY / 2 ? clock(t) : dateTime(t)}<small>{live ? tr('ao vivo') : `T${t < mission.now ? '−' : '+'}${num(Math.abs(t - mission.now) / DAY, 2)} d`}</small></span>
      <select className="sel" value={mission.rate || faster} aria-label={tr('Velocidade do tempo')} onChange={(e) => mission.setTime(t, +e.target.value)}>{RATES.map((r) => <option key={r} value={r}>{rateName(r)}</option>)}</select>
    </div>
  )
}
