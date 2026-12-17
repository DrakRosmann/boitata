// Instrumentos da tela de lançamento: o veículo com os tanques, os motores, a atitude e os mostradores.

import { useId, type ReactNode } from 'react'
import { cardinal, fmtDuration } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { fmtForce, fmtMass } from '../lib/units'
import type { Attitude as Att, Profile, Propulsion, StageNow } from '../types'

const STATE: Record<StageNow['state'], () => string> = {
  ready: () => tr('pronto'), lit: () => tr('queimando'), empty: () => tr('vazio'), off: () => tr('desligado'), gone: () => tr('solto'),
}

// ---------- mostradores ----------

/** Um número grande, com a parte do máximo previsto que ele já é. */
export function Gauge({ k, v, u, sub, part, want, cls }: {
  k: string; v: string; u?: string; sub?: ReactNode
  /** Fração do máximo previsto, e onde o previsto está agora na mesma régua. */
  part?: number | null; want?: number | null; cls?: string
}) {
  const pos = (x: number) => `${Math.min(1, Math.max(0, x)) * 100}%`
  return (
    <div className={`gauge ${cls ?? ''}`}>
      <span>{k}</span>
      <b>{v}{u && <small>{u}</small>}</b>
      <div className={`gm ${part == null ? 'none' : ''}`} aria-hidden="true">{part != null && Number.isFinite(part) && <i style={{ width: pos(part) }} />}{want != null && Number.isFinite(want) && <em style={{ left: pos(want) }} />}</div>
      <p>{sub ?? ' '}</p>
    </div>
  )
}

// ---------- motores ----------

/** Os motores vistos de baixo: cheio = aceso, vazado = apagado, cruzado = apagou com os outros acesos. */
export function Engines({ n, lit, on }: { n: number; lit: number | null; on: boolean }) {
  const ring = n > 4 ? n - 1 : n
  const r = n === 1 ? 13 : n > 4 ? 4.7 : 8
  const at = (i: number): [number, number] => {
    if (n === 1 || (n > 4 && i === 0)) return [20, 20]
    const a = ((n > 4 ? i - 1 : i) / ring) * 2 * Math.PI - Math.PI / 2
    return [20 + Math.cos(a) * (n > 4 ? 13.8 : 9.5), 20 + Math.sin(a) * (n > 4 ? 13.8 : 9.5)]
  }
  const count = lit ?? (on ? n : 0)
  return (
    <svg className="engines" viewBox="0 0 40 40" role="img" aria-label={tr('{a} de {n} motores acesos', { a: lit === null && on ? '?' : count, n })}>
      {Array.from({ length: n }, (_, i) => {
        const [x, y] = at(i)
        const burning = i < count
        const dead = on && !burning
        return <g key={i} className={burning ? 'lit' : dead ? 'dead' : ''}><circle cx={x} cy={y} r={r} />{dead && <path d={`M${x - 3},${y - 3}l6,6m0,-6l-6,6`} />}</g>
      })}
    </svg>
  )
}

/** Alturas do desenho: o tanque maior ocupa mais, mas o menor ainda se lê. */
function shape(p: Profile) {
  const l = p.space.launcher
  const raw = p.kind === 'spacecraft' && l ? l.stages.map((s) => s.prop_kg) : p.rocket.stages.map((s) => s.motor.total_kg + s.dry_kg)
  const w = p.kind === 'spacecraft' ? raw.map(() => 1) : p.rocket.stages.map((s) => s.diameter_m / Math.max(...p.rocket.stages.map((x) => x.diameter_m)))
  const root = raw.map((x) => Math.sqrt(x))
  const sum = root.reduce((a, b) => a + b, 0) || 1
  return root.map((x, i) => ({ h: 44 + (x / sum) * (270 - 44 * raw.length), w: 46 * Math.max(0.55, w[i]) }))
}

/** O veículo em pé: tanques com o nível do propelente, chama no estágio aceso, o que se soltou apagado. */
export function VehicleArt({ p, profile, fairing }: { p: Propulsion; profile: Profile; fairing: boolean }) {
  const id = useId()
  const launcher = profile.kind === 'spacecraft'
  const st = shape(profile)
  const H = 400, cx = 45
  const parts: ReactNode[] = []
  let y = H - 40
  st.forEach((s, i) => {
    const now = p.stages[i]
    if (!now) return
    const top = y - s.h, gone = now.state === 'gone', x = cx - s.w / 2
    const level = now.full > 0 ? Math.min(1, now.prop / now.full) : 0
    const th = s.h - 14
    parts.push(
      <g key={i} className={`st ${now.state}`}>
        {now.state === 'lit' && <g className="flame"><path d={`M${cx - 9},${y + 7} Q${cx},${y + 46} ${cx + 9},${y + 7}Z`} /><path className="core" d={`M${cx - 4.5},${y + 7} Q${cx},${y + 27} ${cx + 4.5},${y + 7}Z`} /></g>}
        <path className="noz" d={`M${cx - 6},${y - 1}h12l4,8h-20z`} />
        {!launcher && i === 0 && <path className="fin" d={`M${x},${y - 34}l-13,22v12h13zM${x + s.w},${y - 34}l13,22v12h-13z`} />}
        <rect className="hull" x={x} y={top + 1} width={s.w} height={s.h - 2} rx={3} />
        {!gone && <>
          <clipPath id={`${id}${i}`}><rect x={x + 5} y={top + 7} width={s.w - 10} height={th} rx={3} /></clipPath>
          <g clipPath={`url(#${id}${i})`}><rect className="tank" x={x + 5} y={top + 7} width={s.w - 10} height={th} /><rect className="fuel" x={x + 5} y={top + 7 + th * (1 - level)} width={s.w - 10} height={th * level} /></g>
        </>}
      </g>,
    )
    y = top - 2
  })
  const w = st.at(-1)!.w, x = cx - w / 2
  const n = launcher ? 50 : 42
  return (
    <svg className="vehart" viewBox={`0 0 90 ${H}`} role="img" aria-label={tr('Desenho do veículo: estágios, propelente e motores')}>
      {parts}
      {launcher && <path className="sat" d={`M${cx - 8},${y - 24}h16v18h-16z M${cx - 19},${y - 20}h9v10h-9z M${cx + 10},${y - 20}h9v10h-9z`} />}
      {(!launcher || fairing) && <path className={launcher ? 'hull fair' : 'hull'} d={`M${x},${y} v${-n * 0.45} Q${x + 1},${y - n * 0.95} ${cx},${y - n - 12} Q${x + w - 1},${y - n * 0.95} ${x + w},${y - n * 0.45} V${y}Z`} />}
    </svg>
  )
}

export function StageRows({ p }: { p: Propulsion }) {
  return (
    <div className="stages">
      {p.stages.map((s, i) => ({ s, i })).reverse().map(({ s, i }) => {
        const part = s.full > 0 ? s.prop / s.full : 0
        const on = s.state === 'lit'
        return (
          <div key={i} className={`stage ${s.state}`}>
            <header><b>{tr('{n}º estágio', { n: i + 1 })}</b><span className={`tag ${on ? 'go' : ''}`}>{STATE[s.state]()}</span></header>
            {s.state !== 'gone' && <>
              <div className="fuelbar"><div className="gm"><i style={{ width: `${part * 100}%` }} /></div><b>{num(part * 100, 0)}%</b></div>
              <p>{tr('{a} de {b} de propelente', { a: fmtMass(s.prop), b: fmtMass(s.full) })}</p>
              <div className="eng">
                {s.engines ? <Engines n={s.engines} lit={s.lit} on={on} /> : null}
                <div>
                  <b>{on ? fmtForce(s.thrust) : fmtForce(0)}</b>
                  <small>{s.engines === 1 ? tr('1 motor') : s.engines ? (s.lit === null && on ? tr('{n} motores', { n: s.engines }) : tr('{a} de {n} acesos', { a: s.lit ?? 0, n: s.engines })) : tr('até {f}', { f: fmtForce(s.max) })}</small>
                  <small>{on && s.left_s !== null ? tr('acaba em {t}', { t: fmtDuration(s.left_s) }) : tr('até {f}', { f: fmtForce(s.max) })}</small>
                </div>
              </div>
            </>}
          </div>
        )
      })}
    </div>
  )
}

// ---------- atitude ----------

const K = 1.7
const norm180 = (d: number) => ((((d + 180) % 360) + 360) % 360) - 180

/** Horizonte artificial com a escala de arfagem, a marca de para onde ele vai e a fita de rumo. */
export function Horizon({ a }: { a: Att | null }) {
  const id = useId()
  const R = 84
  // Passou da vertical ou do chão: o desenho para na borda, e o número continua certo.
  const p = a ? Math.max(-90, Math.min(90, a.pitch)) : 0
  const lines = a ? Array.from({ length: 19 }, (_, i) => -90 + i * 10).filter((d) => Math.abs(d - p) < 46) : []
  // Quase na vertical o rumo não diz nada, e a marca só sobe e desce.
  const flat = a ? Math.cos((p * Math.PI) / 180) : 0
  const go = a && a.path !== null ? { x: a.track === null ? 0 : norm180(a.track - a.heading) * flat * K, y: (p - a.path) * K } : null
  const far = go ? Math.hypot(go.x, go.y) : 0
  const k = far > R - 12 ? (R - 12) / far : 1
  const ticks = a ? Array.from({ length: 13 }, (_, i) => Math.round(a.heading / 10) * 10 + (i - 6) * 10) : []
  return (
    <svg className={`horizon ${a ? '' : 'off'}`} viewBox="-100 -90 200 214" role="img" aria-label={a ? tr('Arfagem {p}°, rumo {h}°', { p: num(a.pitch, 0), h: num(a.heading, 0) }) : tr('Sem atitude')}>
      <clipPath id={id}><circle r={R} /></clipPath>
      <clipPath id={`${id}t`}><rect x={-84} y={92} width={168} height={28} rx={4} /></clipPath>
      <g clipPath={`url(#${id})`}>
        <rect className="sky" x={-R} y={-R} width={2 * R} height={2 * R} />
        <rect className="gnd" x={-R} y={p * K} width={2 * R} height={4 * R} />
        {a && <line className="hz" x1={-R} x2={R} y1={p * K} y2={p * K} />}
        {lines.filter((d) => d !== 0).map((d) => {
          const w = d % 30 === 0 ? 34 : 16
          return <g key={d}><line className="ld" x1={-w} x2={w} y1={(p - d) * K} y2={(p - d) * K} />{d % 30 === 0 && <text x={w + 4} y={(p - d) * K + 3.5}>{d}</text>}</g>
        })}
        {go && <g className="go" transform={`translate(${(go.x * k).toFixed(1)},${(go.y * k).toFixed(1)})`}><circle r={6} /><path d="M-13,0h7M6,0h7M0,-13v7" /></g>}
      </g>
      <circle className="rim" r={R} />
      <path className="wings" d="M-40,0h22l6,7M40,0h-22l-6,7M0,-1v2" />
      <g clipPath={`url(#${id}t)`}>
        <rect className="tape" x={-84} y={92} width={168} height={28} />
        {ticks.map((d) => {
          const x = (d - a!.heading) * 2, n = ((d % 360) + 360) % 360
          return <g key={d}><line className="ld" x1={x} x2={x} y1={92} y2={n % 30 ? 97 : 100} />{n % 30 === 0 && <text x={x} y={113} textAnchor="middle">{n % 90 ? n : cardinal(n)}</text>}</g>
        })}
      </g>
      {a && <path className="nowhdg" d="M0,100l-5,-8h10z" />}
    </svg>
  )
}

export function AttitudeCard({ a, known }: { a: Att | null; known: boolean }) {
  // Em pé, para qual lado ele aponta não existe.
  const up = !!a && a.pitch > 88
  if (!a && known) return <section className="card attitude"><h3>{tr('Atitude')}</h3><p className="hint">{tr('Pendurado no paraquedas, pousado ou já em órbita, a atitude medida na subida não vale.')}</p></section>
  return (
    <section className="card attitude">
      <h3>{tr('Atitude')}</h3>
      <div className="attbox">
        <Horizon a={a} />
        <dl>
          <dt>{tr('Arfagem')}</dt><dd>{a ? `${num(a.pitch, 1)}°` : '—'}</dd>
          <dt>{tr('Rumo do nariz')}</dt><dd>{a ? (up ? tr('na vertical') : `${num(a.heading, 0)}° ${cardinal(a.heading)}`) : '—'}</dd>
          <dt>{tr('Giro')}</dt><dd>{a ? `${num(a.roll_rate, 0)} °/s` : '—'}</dd>
          <dt>{tr('Subida da trajetória')}</dt><dd>{a?.path == null ? '—' : `${num(a.path, 1)}°`}</dd>
          <dt>{tr('Rumo da trajetória')}</dt><dd>{a?.track == null ? '—' : `${num(a.track, 0)}° ${cardinal(a.track)}`}</dd>
          <dt>{tr('Nariz fora da trajetória')}</dt><dd>{a?.off == null ? '—' : `${num(a.off, 1)}°`}</dd>
        </dl>
      </div>
    </section>
  )
}
