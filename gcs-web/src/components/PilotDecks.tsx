// Painéis da tela Pilotar para cada parte do voo: alcançar a estação, voltar, cair pela atmosfera,
// pousar com motor, contornar falhas, e a nota no fim.

import { useEffect, useRef, useState, type ReactNode } from 'react'
import { cross, dot, elements, norm, sub, unit } from '../lib/astro'
import { airspeed, bank, project, type Eye } from '../lib/chase'
import { fmtDuration } from '../lib/format'
import { bearing, distance } from '../lib/geo'
import { num, t as tr, tk } from '../lib/i18n'
import { ZONE } from '../lib/labels'
import { pilot, stationAt } from '../lib/pilot'
import { rotate } from '../lib/attitude'
import { station, useChannels } from '../lib/store'
import { fmtKm, fmtMass } from '../lib/units'
import type { LatLon, Score as ScoreT } from '../types'
import { Confirm } from './Fields'

const send = (cmd: string, args: Record<string, unknown> = {}) => station.send({ cmd, ...args })
const minus = (s: string) => s.replace('-', '−')
const Row = ({ k, v, cls }: { k: string; v: string; cls?: string }) => <div className="kv"><span>{k}</span><b className={cls}>{v}</b></div>
/** Números grandes por cima da vista. */
const Big = ({ k, v, u, cls }: { k: string; v: string; u?: string; cls?: string }) => <div className={cls}><span>{k}</span><b>{v}{u && <small> {u}</small>}</b></div>

/** Liga e desliga o piloto automático do simulador. */
export function Auto({ on, off }: { on: string; off: string }) {
  useChannels('sim')
  const m = station.sim?.mission
  if (!m || m.status === 'failed') return null
  return <button className={`btn ${m.autopilot ? 'on' : ''}`} aria-pressed={m.autopilot} onClick={() => send('sim', { do: { autopilot: !m.autopilot } })}>{m.autopilot ? on : off}</button>
}

// ---------- encontro em órbita ----------

export function Meet() {
  useChannels('telemetry', 'sim')
  const l = pilot.view, s = station.sim
  if (!l || l.dock || s?.mission?.phase !== 'chase') return null
  const st = stationAt(l.ms)
  if (!st) return null
  const to = sub(st.r, l.state.r), d = norm(to), n = unit(cross(l.state.r, l.state.v))
  const ahead = (Math.atan2(dot(cross(l.state.r, st.r), n), dot(l.state.r, st.r)) * 180) / Math.PI
  const closing = -dot(sub(st.v, l.state.v), unit(to)) * 1000
  const next = s.mission.next, nodes = s.mission.plan?.nodes ?? []
  return (
    <section className="pc">
      <h4>{tr('Estação')}<span className="tag">{s.mission.burning ? tr('queimando') : tr('a caminho')}</span></h4>
      <Row k={tr('Distância')} v={fmtKm(d)} />
      <Row k={ahead >= 0 ? tr('À frente da nave') : tr('Atrás da nave')} v={`${num(Math.abs(ahead), Math.abs(ahead) < 1 ? 2 : 1)}°`} />
      <Row k={tr('Mais alta que a nave')} v={minus(`${num(norm(st.r) - norm(l.state.r), 1)} km`)} />
      <Row k={closing >= 0 ? tr('Chegando a') : tr('Afastando a')} v={`${num(Math.abs(closing), 1)} m/s`} />
      {next && next > l.ms && <Row k={nodes.length ? tr('Próxima queima em') : tr('Próxima conta em')} v={fmtDuration((next - l.ms) / 1000)} />}
      <p className="hint">{tr('Numa órbita mais baixa a nave anda mais depressa e alcança a estação. Quando o ângulo fica certo, ela sobe.')}</p>
      <Auto on={tr('Piloto automático chegando: assumir')} off={tr('Deixar o piloto automático chegar')} />
    </section>
  )
}

// ---------- a volta ----------

export function Home() {
  useChannels('telemetry', 'sim')
  const l = pilot.view, m = station.sim?.mission, sp = station.telem?.splash
  if (!l || l.entry || (m?.phase !== 'home' && !sp) || l.dock?.state === 'Docked') return null
  const b = m?.brake, low = elements(l.rel, l.body).pe < 85
  return (
    <section className="pc">
      <h4>{tr('Volta para casa')}<span className={`tag ${low ? 'go' : ''}`}>{low ? tr('descendo') : tr('em órbita')}</span></h4>
      {!low && m?.zone && <Row k={tr('Área de pouso')} v={tr(ZONE[m.zone] ?? m.zone)} />}
      {!low && b && <><Row k={tr('Frear em')} v={b[0] > l.ms ? fmtDuration((b[0] - l.ms) / 1000) : tr('já passou')} /><Row k={tr('Quanto frear')} v={`${num(b[1], 0)} m/s`} /></>}
      {sp && <><Row k={tr('Cai perto de')} v={tr(ZONE[sp.zone.id] ?? sp.zone.id)} /><Row k={tr('Fora da área')} v={fmtKm(sp.miss)} /><Row k={tr('Força prevista')} v={`${num(sp.max_g, 1)} g`} /></>}
      <p className="hint">{low ? tr('Antes da atmosfera ela larga o módulo de serviço e vira o escudo para a frente.') : tr('À mão: aponte Retrógrado e acenda o motor com essa medida, centrado nessa hora.')}</p>
      <Auto on={tr('Piloto automático voltando: assumir')} off={tr('Deixar o piloto automático voltar')} />
    </section>
  )
}

// ---------- reentrada ----------

export function EntryHud() {
  useChannels('telemetry', 'sim')
  const l = pilot.view, t = station.telem
  if (!l?.entry || !t) return null
  const e = l.entry, h = t.alt_msl, v = Math.hypot(t.vn, t.ve, t.vz), down = t.state === 'Down'
  const left = t.splash ? (t.splash.t - l.ms) / 1000 : null
  const steps: [string, boolean, boolean][] = [
    [tr('Entrada'), true, t.state === 'Entry' && e.flux < 60 && e.g < 1], [tr('Calor e freada'), t.state !== 'Entry' || e.flux > 60 || e.g > 1, t.state === 'Entry' && (e.flux >= 60 || e.g >= 1)],
    [tr('Paraquedas de freio'), ['Drogues', 'Mains', 'Down'].includes(t.state ?? ''), t.state === 'Drogues'], [tr('Principais'), ['Mains', 'Down'].includes(t.state ?? ''), t.state === 'Mains'], [tr('Na água'), down, down],
  ]
  return (
    <>
      <div className="bigs">
        <Big k={tr('Altura')} v={num(Math.max(0, h) / 1000, h < 10_000 ? 2 : 1)} u="km" />
        <Big k={tr('Velocidade')} v={v > 1000 ? num(v / 1000, 2) : num(v, v < 100 ? 1 : 0)} u={v > 1000 ? 'km/s' : 'm/s'} />
        <Big k={tr('Força')} v={num(e.g, 1)} u="g" cls={e.g > 8 ? 'crit' : e.g > 5 ? 'warn' : ''} />
        <Big k={tr('Calor')} v={num(e.flux, 0)} u="kW/m²" cls={e.flux > 700 ? 'crit' : e.flux > 450 ? 'warn' : ''} />
        <Big k={tr('Escudo')} v={num(e.shield, 0)} u="°C" />
        <Big k={down ? tr('Pouso') : tr('Pouso em')} v={down ? tr('na água') : left !== null && left > 0 ? fmtDuration(left) : '—'} />
      </div>
      <ol className="steps">{steps.map(([k, done, now]) => <li key={k} className={now ? 'now' : done ? 'done' : ''} aria-current={now ? 'step' : undefined}>{k}</li>)}</ol>
    </>
  )
}

/** Quanto um lugar passou do outro no rumo do voo, e quanto caiu à direita, km. */
export function offset(want: LatLon, got: LatLon, track: number): [number, number] {
  const d = distance(want, got), a = ((bearing(want, got) - track) * Math.PI) / 180
  return [(d * Math.cos(a)) / 1000, (d * Math.sin(a)) / 1000]
}

export function EntryPanel() {
  useChannels('telemetry', 'sim')
  const track = useRef(0)
  const l = pilot.view, t = station.telem
  if (!l?.entry || !t) return null
  const free = t.state === 'Entry', deg = bank(l.q, l.state)
  return (
    <>
      <section className="pc">
        <h4>{tr('Sustentação')}<span className="tag">{free ? `${num(Math.abs(deg), 0)}° ${Math.abs(deg) < 2 ? '' : deg > 0 ? tr('à direita') : tr('à esquerda')}` : tr('no paraquedas')}</span></h4>
        {free && <Lift deg={deg} />}
        {free && <p className="hint">{tr('Para cima, ela vai mais longe e pesa menos. De lado ou para baixo, cai antes e pesa mais.')}</p>}
        {free && <Auto on={tr('Piloto automático mirando a área: assumir')} off={tr('Deixar o piloto automático mirar a área')} />}
        {free && t.craft?.mode !== 'Entry' && <button className="btn" disabled={!station.canCommand} onClick={() => send('point', { mode: 'Entry' })}>{tr('Escudo na frente')}</button>}
      </section>
      <Target track={track} />
    </>
  )
}

function Lift({ deg }: { deg: number }) {
  const l = pilot.view!
  const v = norm(airspeed(l.state))
  return (
    <svg className="lift" viewBox="-90 -58 180 116" role="img" aria-label={tr('Para que lado a sustentação puxa')}>
      <circle r="44" className="rim" />
      {Array.from({ length: 12 }, (_, i) => <line key={i} y1="-44" y2={i % 3 ? -39 : -35} transform={`rotate(${i * 30})`} className="rim" />)}
      <text y="-48">{tr('longe')}</text><text y="56">{tr('perto')}</text>
      <g transform={`rotate(${deg})`}><path d="M0,14V-28M-6,-21l6,-9 6,9" className="arrow" /><path d="M-15,9Q0,20 15,9L9,-4H-9z" className="body" /></g>
      {v < 1 && <text y="4" className="mute">{tr('pouco ar ou devagar')}</text>}
    </svg>
  )
}

function Target({ track }: { track: { current: number } }) {
  const t = station.telem!, sp = t.splash, m = station.sim?.mission
  if (Math.hypot(t.ve, t.vn) > 120) track.current = (Math.atan2(t.ve, t.vn) * 180) / Math.PI
  // Na água, o lugar é onde ela está.
  const got = t.state === 'Down' && t.lat !== null ? { lat: t.lat, lon: t.lon! } : sp
  const zone = useRef<(LatLon & { id: string }) | null>(null)
  if (sp && (!zone.current || sp.zone.id === m?.zone || !m?.zone)) zone.current = sp.zone
  const z = zone.current ?? sp?.zone
  if (!got || !z) return null
  const [long, side] = offset(z, got, track.current), miss = Math.hypot(long, side)
  // Raiz quadrada: cabe longe e ainda mostra os últimos quilômetros.
  const k = (d: number) => Math.sqrt(Math.min(d, 400) / 400) * 62, f = miss ? k(miss) / miss : 0
  return (
    <section className="pc">
      <h4>{tr('Onde cai')}<span className={`tag ${miss < 10 ? 'go' : miss > 100 ? 'no' : ''}`}>{fmtKm(miss)}</span></h4>
      <svg className="zone" viewBox="-90 -70 180 140" role="img" aria-label={tr('Pouso previsto em relação ao centro da área')}>
        {[10, 50, 150, 400].map((d) => <g key={d}><circle r={k(d)} className={d === 10 ? 'in' : 'rim'} /><text x={k(d) * 0.71 + 2} y={k(d) * 0.71 + 4} className="mute left">{num(d, 0)}</text></g>)}
        <path d="M0-5V5M-5 0H5" className="cross" /><path d="M-74,30V-18M-79,-11l5,-8 5,8" className="rim" /><text x="-74" y="44" className="mute">{tr('voo')}</text>
        <circle cx={side * f} cy={-long * f} r="5" className="dot" />
      </svg>
      <Row k={tr('Área de pouso')} v={tr(ZONE[z.id] ?? z.id)} />
      <Row k={long >= 0 ? tr('Passa do centro') : tr('Falta para o centro')} v={fmtKm(Math.abs(long))} />
      <Row k={side >= 0 ? tr('À direita') : tr('À esquerda')} v={fmtKm(Math.abs(side))} />
    </section>
  )
}

export function Chutes() {
  useChannels('telemetry', 'replay')
  const t = station.telem, e = t?.entry
  if (!t || !e) return null
  const d = t.deploy, can = station.canCommand && ['Entry', 'Drogues', 'Mains'].includes(t.state ?? '') && t.alt_msl < 9000
  const row = (name: string, ok: boolean, cmd: boolean, at: string, ch: number, info?: string) => (
    <div className="chute"><span className={`dotl ${ok ? 'go' : cmd ? 'warn' : ''}`} /><div><b>{name}</b><small>{ok ? info ?? tr('abertos') : cmd ? tr('comandados') : at}</small></div>
      {!ok && <Confirm className="btn" disabled={!can} ask={tr('Abrir mesmo?')} onConfirm={() => station.uplink('Deploy', ch)}>{tr('Abrir')}</Confirm>}</div>
  )
  const r = station.station?.profile.recovery
  return (
    <section className="pc">
      <h4>{tr('Paraquedas')}</h4>
      {row(tr('De freio'), d.drogue_ok, d.drogue_cmd, tr('abrem a {a} m', { a: num(r?.drogue_alt ?? 0, 0) }), 0)}
      {row(tr('Principais'), d.main_ok && e.mains > 0, d.main_cmd, tr('abrem a {a} m', { a: num(r?.main_alt ?? 0, 0) }), 1, tr('{n} de {m} abertos', { n: e.mains, m: e.fitted }))}
      <p className="hint">{tr('O computador de bordo abre sozinho, pela altura. À mão, só abaixo de 9 km: mais alto, o ar rasga o pano.')}</p>
    </section>
  )
}

// ---------- pouso na Lua ----------

/** Quanto tempo o propelente segura a nave parada no ar. */
function hover() {
  const j = station.telem?.traj, s = station.station?.profile.space.stages[(j?.stage ?? 1) - 1]
  return j && s ? (j.prop * s.engine.isp_s * 9.80665) / (j.mass * 1.62) : null
}
/** Descida máxima que ainda dá para frear com folga dessa altura, m/s. */
export const sinkLimit = (h: number) => Math.max(1.5, Math.sqrt(2 * 0.9 * Math.max(0, h - 2)))

export function LandHud({ eye, fov, size }: { eye: { current: Eye | null }; fov: number; size: { w: number; h: number } }) {
  useChannels('telemetry', 'sim')
  const l = pilot.view, t = station.telem
  if (!l?.land || !t) return null
  const g = l.land, [f, r, up] = g.v, flat = Math.hypot(f, r), far = Math.hypot(g.x, g.y), secs = hover(), big = g.h > 2000
  const down = g.contact !== 'Flying'
  // Alvo e ponto para onde a nave vai, projetados no chão.
  const on = (p: [number, number, number] | null) => p && eye.current && project(eye.current, rotate(g.q, p), fov, size.h)
  const clamp = (p: [number, number] | null) => p && Math.abs(p[0]) < size.w / 2 - 20 && p[1] < size.h / 2 - 30 && p[1] > (size.w < 900 ? 160 : 96) - size.h / 2 ? p : null
  const goal = clamp(on([g.x, g.y, g.h + 3])), fall = up < -0.3 && g.h > 1 ? clamp(on([(f * g.h) / -up, (r * g.h) / -up, g.h + 3])) : null
  return (
    <>
      <div className="bigs">
        <Big k={tr('Altura')} v={big ? num(g.h / 1000, 2) : num(g.h, g.h < 100 ? 1 : 0)} u={big ? 'km' : 'm'} />
        <Big k={up > 0.05 ? tr('Subindo') : tr('Descendo')} v={num(Math.abs(up), 1)} u="m/s" cls={!down && -up > sinkLimit(g.h) ? 'crit' : ''} />
        <Big k={tr('De lado')} v={num(flat, flat < 100 ? 1 : 0)} u="m/s" cls={!down && g.h < 15 && flat > 1.5 ? 'crit' : ''} />
        <Big k={tr('Até o alvo')} v={far > 2000 ? num(far / 1000, 1) : num(far, 0)} u={far > 2000 ? 'km' : 'm'} />
        <Big k={tr('Propelente')} v={fmtMass(t.traj!.prop)} cls={secs !== null && secs < 45 && !down ? 'crit' : ''} />
        <Big k={tr('Dá para ficar no ar')} v={secs === null ? '—' : fmtDuration(secs)} cls={secs !== null && secs < 45 && !down ? 'crit' : ''} />
      </div>
      <svg className="ahud" viewBox={`${-size.w / 2} ${-size.h / 2} ${size.w} ${size.h}`}>
        {goal && far > 25 && <g transform={`translate(${goal[0]},${goal[1]})`} className="amk goal"><path d="M0-12L12 0 0 12-12 0zM0-3v6M-3 0h6" /><text y="28">{tr('alvo')}</text></g>}
        {fall && <g transform={`translate(${fall[0]},${fall[1]})`} className="amk path"><circle r="7" /><path d="M0-7v-6M-7 0h-6M7 0h6" /><text y="-18">{tr('para onde vai')}</text></g>}
      </svg>
    </>
  )
}

export function LandPanel() {
  useChannels('telemetry', 'sim', 'replay')
  const l = pilot.view
  if (!l?.land) return null
  const g = l.land, auto = station.sim?.mission?.autopilot, flying = g.contact === 'Flying'
  const [f, r, up] = g.v, side = Math.hypot(f, r)
  const ask = (k: string, v: number, w: number) => <tr><th>{k}</th><td>{minus(num(v, 1))}</td><td>{minus(num(w, 1))}</td></tr>
  const check = (k: string, v: number, lim: number) => <tr className={v <= lim ? 'ok' : ''}><td>{v <= lim ? '✓' : '·'}</td><th>{k}</th><td>{num(v, 1)} m/s</td><td>≤ {num(lim, 1)}</td></tr>
  return (
    <>
      <section className="pc">
        <h4>{tr('Velocidade')}<span className="tag">{auto ? tr('automático') : tr('À mão')}</span></h4>
        <table className="want"><thead><tr><th /><th>{tr('agora')}</th><th>{tr('pedida')}</th></tr></thead><tbody>{ask(tr('Para a frente'), f, g.want[0])}{ask(tr('Para a direita'), r, g.want[1])}{ask(tr('Para cima'), up, g.want[2])}</tbody></table>
        <p className="hint">{tr('Cada toque muda a velocidade pedida. O computador inclina a nave e regula o motor para chegar nela.')}</p>
        {flying && <Auto on={tr('Piloto automático pousando: assumir')} off={tr('Deixar o piloto automático pousar')} />}
      </section>
      <section className="pc">
        <h4>{tr('Toque')}<span className={`tag ${g.contact === 'Down' ? 'go' : g.contact === 'Crashed' ? 'no' : ''}`}>{g.contact === 'Down' ? tr('pousada') : g.contact === 'Crashed' ? tr('bateu') : tr('voando')}</span></h4>
        {flying ? <table className="checks"><tbody>{check(tr('Descendo'), Math.max(0, -up), 3)}{check(tr('De lado'), side, 1.5)}</tbody></table>
          : <p className="hint">{g.contact === 'Down' ? tr('Motor apagado e trem de pouso firme.') : tr('O trem de pouso não aguentou: ele só suporta 3 m/s descendo, 1,5 m/s de lado e 12° de inclinação.')}</p>}
      </section>
    </>
  )
}

export function LandMap() {
  useChannels('telemetry')
  const l = pilot.view
  if (!l?.land) return null
  const g = l.land, d = Math.hypot(g.x, g.y), v = Math.hypot(g.v[0], g.v[1])
  const full = [50, 200, 1000, 5000, 20_000, 100_000, 700_000].find((x) => d < x * 0.92) ?? 700_000, k = 62 / full
  const tip = Math.min(1, v / Math.max(8, full / 25)) * 34
  return (
    <section className="pc">
      <h4>{tr('Visto de cima')}<span className="tag">{full >= 1000 ? `${num(full / 1000, 0)} km` : `${full} m`}</span></h4>
      <svg className="zone" viewBox="-90 -70 180 140" role="img" aria-label={tr('A nave e o alvo vistos de cima, com a frente para o alto')}>
        {[0.25, 0.5, 1].map((f) => <circle key={f} r={62 * f} className="rim" />)}
        <path d="M0-4L-3 4 0 2 3 4z" className="ship" />
        {v > 0.1 && <line x2={(g.v[1] / v) * tip} y2={(-g.v[0] / v) * tip} className="vel" />}
        <g transform={`translate(${g.y * k},${-g.x * k})`}><circle r="5" className="in" /><circle r="1.5" className="dot" /></g>
      </svg>
      <Row k={g.x >= 0 ? tr('Alvo à frente') : tr('Alvo atrás')} v={Math.abs(g.x) > 2000 ? fmtKm(Math.abs(g.x) / 1000) : `${num(Math.abs(g.x), 0)} m`} />
      <Row k={g.y >= 0 ? tr('Alvo à direita') : tr('Alvo à esquerda')} v={Math.abs(g.y) > 2000 ? fmtKm(Math.abs(g.y) / 1000) : `${num(Math.abs(g.y), 0)} m`} />
    </section>
  )
}

// ---------- falhas ----------

export function Gear() {
  useChannels('telemetry', 'sim', 'replay')
  const m = station.sim?.mission, t = station.telem
  const [sent, setSent] = useState<{ closed: number; reserve: boolean }>({ closed: 0, reserve: false })
  if (!t?.dock || t.dock.state === 'Docked' || !station.station?.profile.space.capsule) return null
  // O simulador conta o que está em uso; com um rádio de verdade, vale o último pedido.
  const closed = m ? m.closed : sent.closed, reserve = m ? m.reserve : sent.reserve
  const jets = (to: number) => { setSent({ closed: to, reserve }); send('switch', { what: 'thrusters', to }) }
  const sensor = (to: boolean) => { setSent({ closed, reserve: to }); send('switch', { what: 'sensor', to: +to }) }
  const seg = (label: string, list: [string, boolean, () => void][]) => <><div className="sub">{label}</div><div className="seg" role="group" aria-label={label}>{list.map(([k, on, go]) => <button key={k} aria-pressed={on} disabled={!station.canCommand} onClick={go}>{k}</button>)}</div></>
  return (
    <section className="pc gear">
      <h4>{tr('Se algo falhar')}</h4>
      {seg(tr('Propulsores'), [[tr('Os dois'), closed === 0, () => jets(0)], [tr('Só B'), closed === 1, () => jets(1)], [tr('Só A'), closed === 2, () => jets(2)]])}
      {seg(tr('Sensor de aproximação'), [[tr('Principal'), !reserve, () => sensor(false)], [tr('Reserva'), reserve, () => sensor(true)]])}
      <p className="hint">{tr('Jato aceso sem ninguém pedir: feche o grupo dele. Câmera e números discordando: troque o sensor.')}</p>
    </section>
  )
}

// ---------- nota ----------

const ITEM: Record<string, [string, number, string]> = {
  off: [tk('Fora do eixo'), 1, 'cm'], closing: [tk('Velocidade no toque'), 1, 'cm/s'], drift: [tk('De lado no toque'), 1, 'cm/s'], tilt: [tk('Nariz ou rolagem torta'), 1, '°'], hits: [tk('Toques fora dos limites'), 0, ''],
  minutes: [tk('Tempo'), 1, 'min'], spent: [tk('Propelente gasto'), 0, 'kg'], miss_km: [tk('Distância do centro da área'), 1, 'km'], max_g: [tk('Maior força'), 1, 'g'], water: [tk('Velocidade na água'), 1, 'm/s'],
  miss_m: [tk('Distância do alvo'), 0, 'm'], sink: [tk('Descida no toque'), 1, 'm/s'], slide: [tk('De lado no toque'), 1, 'm/s'], left: [tk('Propelente que sobrou'), 0, '%'],
}
const KIND: Record<ScoreT['kind'], string> = { dock: tk('Acoplagem'), splash: tk('Volta e pouso'), moon: tk('Pouso na Lua') }
const BEST = 'boitata.best'
const bests = (): Record<string, number> => { try { return JSON.parse(localStorage.getItem(BEST) ?? '{}') } catch { return {} } }

export function ScoreCard() {
  useChannels('sim')
  const s = station.sim, score = s?.mission?.score ?? null
  const id = score && s ? `${s.run}:${score.kind}` : null
  const [closed, setClosed] = useState<string | null>(null)
  const [best, setBest] = useState<number | null>(null)
  useEffect(() => {
    if (!score) return
    const all = bests(), old = all[score.kind] ?? null
    setBest(old)
    // Só conta o que a pessoa fez sozinha.
    if (!score.auto && (old === null || score.total > old)) localStorage.setItem(BEST, JSON.stringify({ ...all, [score.kind]: score.total }))
  }, [id]) // eslint-disable-line react-hooks/exhaustive-deps
  if (!score || !id || closed === id) return null
  const record = !score.auto && (best === null || score.total > best)
  return (
    <section className="score" role="status">
      <header><div><span>{tr(KIND[score.kind])}</span><b>{num(score.total, 0)}<small> / 100</small></b></div>
        <p>{score.auto ? tr('Com o piloto automático: não conta para o seu recorde.') : record ? tr('Seu melhor resultado até agora.') : tr('Seu recorde: {n}.', { n: num(best ?? 0, 0) })}</p></header>
      <table><tbody>{score.items.map((i) => { const [k, d, u] = ITEM[i.id] ?? [i.id, 1, '']; return <tr key={i.id}><th>{tr(k)}</th><td>{num(i.value, d)}{u === '°' ? '' : ' '}{u}</td><td><i><em style={{ width: `${(i.points / i.max) * 100}%` }} /></i></td><td>{num(i.points, 0)}/{num(i.max, 0)}</td></tr> })}</tbody></table>
      <div className="brow"><button className="btn on" onClick={() => send('sim', { do: { restart: null } })}>{tr('Tentar de novo')}</button><button className="btn" onClick={() => setClosed(id)}>{tr('Fechar')}</button></div>
    </section>
  )
}

/** Missão perdida durante a pilotagem: diz por quê e deixa recomeçar. */
export function Lost() {
  useChannels('telemetry', 'sim')
  const t = station.telem, m = station.sim?.mission
  if (m?.status !== 'failed' || !t || t.dock?.state === 'Crashed') return null
  const why: ReactNode = t.lander?.contact === 'Crashed' ? tr('Bateu no chão da Lua.')
    : t.entry ? (t.state === 'Entry' ? tr('O calor passou pelo lado que o escudo não cobre.') : tr('Bateu na água depressa demais.')) : tr('A nave se perdeu.')
  return <div className="pwarn bad"><span>{why}</span><button className="btn" onClick={() => send('sim', { do: { restart: null } })}>{tr('Tentar de novo')}</button></div>
}
