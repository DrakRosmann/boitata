// Pilotar: controle fino da nave. Para onde apontar, girar e empurrar um pouco de cada vez, e tudo
// que ajuda a chegar a um porto. A disposição lembra a das telas da Crew Dragon.

import { useEffect, useRef, useState } from 'react'
import { Confirm } from '../components/Fields'
import { Arc, Ball, CraftArt, drawBall, drawHud, PADICON, Ring, speedLimit, Stick, type Key } from '../components/Pilot'
import { BODY, elements, norm } from '../lib/astro'
import { dockChecks, qinv, rotate } from '../lib/attitude'
import { fmtDuration } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { BODY_NAME, POINTING, stateName } from '../lib/labels'
import { pilot } from '../lib/pilot'
import type { PilotScene } from '../lib/pilot-view'
import { DOCKING, station, useChannels } from '../lib/store'
import { fmtForce, fmtKm, fmtMass } from '../lib/units'
import type { Pointing } from '../types'

const FOV = 44
const send = (cmd: string, args: Record<string, unknown> = {}) => station.send({ cmd, ...args })

export function PilotView() {
  useChannels('conn', 'station')
  useCraft()
  return <main className="pilot" data-theme="dark">{station.telem?.craft ? <Deck /> : <Nothing />}</main>
}
/** Redesenha só quando a nave aparece ou some. */
function useCraft() {
  const [, again] = useState(false)
  useChannels('telemetry')
  const on = !!station.telem?.craft
  useEffect(() => again(on), [on])
}

function Nothing() {
  useChannels('sim')
  const t = station.telem, sim = station.sim
  const why = !t?.known ? tr('Nenhuma nave na escuta.')
    : t.kind === 'launcher' && t.state && !t.space ? tr('A nave ainda está em cima do lançador. Os manches aparecem quando ela se solta.')
      : t.kind === 'launcher' || t.kind === 'spacecraft' ? tr('Esta nave não manda a atitude dela: o controle de atitude de bordo precisa mandar o pacote Attitude (veja o protocolo).')
        : tr('Este veículo não é uma nave: só uma nave em órbita aceita estes comandos.')
  return (
    <div className="nocraft">
      <h2>{tr('Pilotar')}</h2>
      <p>{why}</p>
      {sim && <button className="btn on" onClick={() => send('sim', { do: { restart: DOCKING } })}>{tr('Treinar a acoplagem na estação')}</button>}
      {!sim && <p className="hint">{tr('Para treinar, escolha no simulador o cenário Acoplar na estação.')}</p>}
    </div>
  )
}

function Deck() {
  return (
    <>
      <div className="pcol left"><Aim /><section className="pc"><h4>{tr('Horizonte local')}</h4><BallBox /></section><Engine /></div>
      <Scene />
      <div className="pcol right"><Systems /><Contact /><Orbit /></div>
      <Foot />
    </>
  )
}

// ---------- vista e anel ----------

const ballRef: { current: HTMLCanvasElement | null } = { current: null }
const BallBox = () => <Ball canvas={ballRef} />

const TURNS = [0.1, 1, 10], SPINS = [0.05, 0.2, 1], PUSHES = [0.01, 0.05, 0.2]

function Scene() {
  const view = useRef<HTMLDivElement>(null), svg = useRef<SVGSVGElement>(null)
  const [size, setSize] = useState({ w: 900, h: 760 })
  const [flat, setFlat] = useState(false)
  useEffect(() => {
    const o = new ResizeObserver(() => setSize({ w: svg.current!.clientWidth, h: svg.current!.clientHeight }))
    o.observe(svg.current!)
    return () => o.disconnect()
  }, [])
  useEffect(() => {
    let scene: PilotScene | null = null, gone = false, raf = 0
    import('../lib/pilot-view').then((m) => { if (!gone) scene = new m.PilotScene(view.current!) }).catch(() => setFlat(true))
    const loop = () => {
      raf = requestAnimationFrame(loop)
      const l = pilot.now()
      if (!l) return
      pilot.view = l
      scene?.render(l)
      if (svg.current) drawHud(svg.current, l, FOV)
      if (ballRef.current) drawBall(ballRef.current, l)
    }
    raf = requestAnimationFrame(loop)
    return () => { gone = true; cancelAnimationFrame(raf); scene?.dispose() }
  }, [])
  const { w, h } = size
  const r = Math.round(Math.max(110, Math.min(w * (w < 500 ? 0.44 : 0.36), h * (w < 500 ? 0.42 : 0.36), 290)))
  return (
    <div className="pscene">
      <div className="pview" ref={view} role="img" aria-label={tr('Vista do nariz da nave, desenhada a partir da telemetria')} />
      <svg ref={svg} className={`ahud ${r < 170 ? 'small' : ''}`} viewBox={`${-w / 2} ${-h / 2} ${w} ${h}`} data-r={r}><Ring r={r} /></svg>
      {flat && <p className="pnote">{tr('Vista 3D indisponível: este computador está sem WebGL. Os instrumentos funcionam assim mesmo.')}</p>}
      <Warp />
      <Sticks />
    </div>
  )
}

/** Com o tempo acelerado, um toque no manche passa voando. */
function Warp() {
  useChannels('sim', 'telemetry')
  const s = station.sim
  const d = station.telem?.dock
  if (s && !s.paused && s.rate > 5 && !(d && s.mission?.autopilot) && d?.state !== 'Docked') return <div className="pwarn"><span>{tr('Tempo a {n}×: devagar dá para pilotar.', { n: num(s.rate, 0) })}</span><button className="btn" onClick={() => send('sim', { do: { speed: 1 } })}>{tr('Voltar a 1×')}</button></div>
  if (!station.live) return <div className="pwarn bad">{tr('Sem sinal da nave: os números são os últimos recebidos.')}</div>
  return null
}

function Sticks() {
  useChannels('telemetry', 'replay')
  const [way, setWay] = useState<'turn' | 'spin'>('turn')
  const [deg, setDeg] = useState(1), [rate, setRate] = useState(0.2), [push, setPush] = useState(0.05)
  const docked = station.telem?.dock?.state === 'Docked'
  const off = !station.canCommand || docked || station.telem?.state === 'Detumble'
  const turn = (axis: number, sign: number) => (way === 'turn' ? send('turn', { axis, deg: sign * deg }) : send('spin', { axis, rate: sign * rate }))
  const go = (x: number, y: number, z: number) => send('translate', { v: [x * push, y * push, z * push] })
  const stop = () => {
    const l = pilot.view
    // Perto do porto, parar é parar em relação a ele.
    if (l?.dock) send('translate', { v: rotate(qinv(l.q), rotate(l.dock.q, l.dock.vel)).map((v) => -v) })
    else station.uplink('EngineCut')
  }
  const move: Key[] = [
    { id: 't-aft', key: 'q', hint: 'Q', label: tr('Para trás'), at: 'a', icon: PADICON.aft, go: () => go(-1, 0, 0) },
    { id: 't-up', key: 'w', hint: 'W', label: tr('Para cima'), at: 'n', icon: PADICON.up, go: () => go(0, 0, -1) },
    { id: 't-fore', key: 'e', hint: 'E', label: tr('Para a frente'), at: 'b', icon: PADICON.fore, go: () => go(1, 0, 0) },
    { id: 't-left', key: 'a', hint: 'A', label: tr('Para a esquerda'), at: 'w', icon: PADICON.left, go: () => go(0, -1, 0) },
    { id: 't-stop', key: 'x', hint: 'X', label: station.telem?.dock ? tr('Parar em relação ao porto') : tr('Parar de empurrar'), at: 'c', icon: PADICON.stop, go: stop },
    { id: 't-right', key: 'd', hint: 'D', label: tr('Para a direita'), at: 'e', icon: PADICON.right, go: () => go(0, 1, 0) },
    { id: 't-down', key: 's', hint: 'S', label: tr('Para baixo'), at: 's', icon: PADICON.down, go: () => go(0, 0, 1) },
  ]
  const spin: Key[] = [
    { id: 'r-left', key: ',', hint: ',', label: tr('Rolar para a esquerda'), at: 'a', icon: PADICON.rollL, go: () => turn(0, -1) },
    { id: 'r-up', key: 'arrowup', hint: '↑', label: tr('Nariz para cima'), at: 'n', icon: PADICON.up, go: () => turn(1, 1) },
    { id: 'r-right', key: '.', hint: '.', label: tr('Rolar para a direita'), at: 'b', icon: PADICON.rollR, go: () => turn(0, 1) },
    { id: 'r-yl', key: 'arrowleft', hint: '←', label: tr('Nariz para a esquerda'), at: 'w', icon: PADICON.left, go: () => turn(2, -1) },
    { id: 'r-stop', key: 'z', hint: 'Z', label: tr('Parar o giro'), at: 'c', icon: PADICON.stop, go: () => send('point', { mode: 'Manual' }) },
    { id: 'r-yr', key: 'arrowright', hint: '→', label: tr('Nariz para a direita'), at: 'e', icon: PADICON.right, go: () => turn(2, 1) },
    { id: 'r-down', key: 'arrowdown', hint: '↓', label: tr('Nariz para baixo'), at: 's', icon: PADICON.down, go: () => turn(1, -1) },
  ]
  return (
    <div className="sticks">
      <Stick title={tr('Empurrar')} keys={move} disabled={off || station.telem?.state === 'Safe'} step={push} onStep={setPush} steps={PUSHES.map((v) => ({ v, label: `${num(v * 100, 0)} cm/s` }))} />
      <Stick title={tr('Girar')} keys={spin} disabled={off} step={way === 'turn' ? deg : rate} onStep={way === 'turn' ? setDeg : setRate} steps={(way === 'turn' ? TURNS : SPINS).map((v) => ({ v, label: way === 'turn' ? `${num(v, v < 1 ? 1 : 0)}°` : `${num(v, v < 0.1 ? 2 : v < 1 ? 1 : 0)}°/s` }))}>
        <div className="seg way2" role="group" aria-label={tr('O que cada toque muda')}><button aria-pressed={way === 'turn'} onClick={() => setWay('turn')}>{tr('Ângulo')}</button><button aria-pressed={way === 'spin'} onClick={() => setWay('spin')}>{tr('Velocidade')}</button></div>
      </Stick>
    </div>
  )
}

// ---------- apontar ----------

const MODES: [Pointing, () => string][] = [
  ['Prograde', () => tr('Nariz para onde ela vai')], ['Retrograde', () => tr('Nariz para trás: freia')],
  ['Normal', () => tr('De lado, para o norte da órbita')], ['Antinormal', () => tr('De lado, para o sul da órbita')],
  ['RadialOut', () => tr('Para longe do astro')], ['Nadir', () => tr('Para o astro embaixo dela')],
  ['Sun', () => tr('Nariz no Sol')], ['Earth', () => tr('Nariz na Terra')],
  ['Dock', () => tr('Alinhada com o porto')], ['Burn', () => tr('Direção da próxima queima')],
  ['Manual', () => tr('Fica como está, acompanhando o horizonte')], ['Hold', () => tr('Fica como está, em relação às estrelas')],
]

function Aim() {
  useChannels('telemetry', 'replay')
  const t = station.telem!, c = t.craft!
  const off = !station.canCommand || t.state === 'Detumble' || t.dock?.state === 'Docked'
  const node = !station.sim || !!station.sim.mission?.plan?.nodes.length
  return (
    <section className="pc">
      <h4>{tr('Apontar')}<span className="tag">{c.mode ? tr(POINTING[c.mode]) : '—'}</span></h4>
      <div className="modes">
        {MODES.filter(([m]) => m !== 'Dock' || t.dock).map(([m, why]) => (
          <button key={m} className={c.mode === m ? 'on' : ''} aria-pressed={c.mode === m} title={why()} disabled={off || (m === 'Burn' && !node)} onClick={() => send('point', { mode: m })}>{tr(POINTING[m])}</button>
        ))}
      </div>
      <p className="hint">{tr('Fora do alvo: {e}°', { e: num(t.space?.point_err ?? 0, 2) })}</p>
    </section>
  )
}

function Engine() {
  useChannels('telemetry', 'station', 'replay')
  const [text, setText] = useState('10')
  const t = station.telem!, j = t.traj!
  const s = station.station?.profile.space.stages[j.stage - 1]
  const dv = Number(text.replace(',', '.'))
  const ok = Number.isFinite(dv) && dv > 0 && dv <= 20_000
  const lit = j.thrust > 0
  const secs = s && s.engine.thrust_n > 0 && ok ? (dv * j.mass) / s.engine.thrust_n : null
  const docked = t.dock?.state === 'Docked'
  return (
    <section className="pc">
      <h4>{tr('Motor principal')}<span className={`tag ${lit ? 'go' : ''}`}>{lit ? fmtForce(j.thrust) : tr('desligado')}</span></h4>
      <div className="burnrow">
        <label><input inputMode="decimal" value={text} aria-label={tr('Quanto mudar a velocidade, m/s')} aria-invalid={!ok} onChange={(e) => setText(e.target.value)} /><small>m/s</small></label>
        {lit ? <button className="btn danger" disabled={!station.canCommand} onClick={() => station.uplink('EngineCut')}>{tr('Apagar')}</button>
          : <Confirm className="btn" disabled={!station.canCommand || !ok || docked || t.state === 'Safe' || t.state === 'Detumble'} ask={tr('Acender mesmo?')} onConfirm={() => send('burn', { dv })}>{tr('Acender')}</Confirm>}
      </div>
      <p className="hint">{secs !== null ? tr('Empurra para o lado do nariz, uns {s}.', { s: fmtDuration(secs) }) : tr('Empurra para o lado do nariz.')}</p>
    </section>
  )
}

// ---------- sistemas, porto e órbita ----------

function Systems() {
  useChannels('telemetry', 'station', 'sim')
  const t = station.telem!, j = t.traj!, sp = t.space, p = station.station?.profile.space
  const left = p?.stages.slice(j.stage - 1) ?? []
  const full = left.reduce((a, s) => a + s.prop_kg, 0)
  const part = full > 0 ? j.prop / full : null
  const isp = left[0]?.engine.isp_s
  const dv = station.sim?.mission?.dv ?? (isp ? isp * 9.80665 * Math.log(j.mass / Math.max(1e-3, j.mass - j.prop)) : null)
  const net = sp ? sp.solar_w - sp.load_w : 0
  const low = (v: number | null, a: number, b: number) => (v === null ? '' : v < a ? 'crit' : v < b ? 'warn' : '')
  return (
    <section className="pc">
      <h4>{tr('Sistemas')}<span className={`tag ${t.state === 'Safe' ? 'no' : ''}`}>{stateName(t.state)}</span></h4>
      <div className="sys">
        <Arc k={tr('Bateria')} v={sp ? num(sp.soc, 0) : '—'} u="%" part={sp ? sp.soc / 100 : null} cls={low(sp?.soc ?? null, 20, 35)} />
        <CraftArt jets={t.craft!.jets} engine={j.thrust > 0} capsule={(p?.payload_kg ?? 0) > 3000 && p?.mission === 'earth'} />
        <Arc k={tr('Propelente')} v={part === null ? '—' : num(part * 100, part > 0.995 ? 0 : 1)} u="%" part={part} cls={low(part, 0.1, 0.25)} />
        <Arc k={sp?.sunlit ? tr('Ao sol') : tr('Na sombra')} v={sp ? `${net >= 0 ? '+' : '−'}${num(Math.abs(net), 1)}` : '—'} u="W" part={sp ? sp.solar_w / Math.max(1e-6, sp.solar_w + sp.load_w) : null} />
        <div className="sysn"><b>{fmtMass(j.prop)}</b><span>{tr('nos tanques')}</span><b>{dv === null ? '—' : `${num(dv, dv < 100 ? 1 : 0)} m/s`}</b><span>{tr('ainda dá')}</span></div>
        <Arc k={tr('Painéis')} v={sp ? num(sp.panel_c, 0) : '—'} u="°C" part={sp ? (sp.panel_c + 100) / 200 : null} />
      </div>
    </section>
  )
}

const CHECK: Record<string, [() => string, string, number]> = {
  side: [() => tr('Fora do eixo'), 'm', 2], closing: [() => tr('Chegando a'), 'm/s', 2], drift: [() => tr('De lado'), 'm/s', 2], tilt: [() => tr('Nariz torto'), '°', 1], roll: [() => tr('Rolada'), '°', 1],
}
/** O que falta para o porto aceitar a nave. */
function Contact() {
  useChannels('telemetry', 'sim')
  const l = pilot.view, d = l?.dock
  if (!l || !d) return null
  const auto = station.sim?.mission?.autopilot
  const rows = dockChecks({ pos: d.pos, vel: d.vel, angles: l.error })
  const go = rows.every((r) => r.ok)
  const fast = d.vel[0] > speedLimit(d.pos[0])
  return (
    <section className="pc">
      <h4>{tr('Porto')}<span className={`tag ${d.state === 'Docked' || (go && d.state === 'Free') ? 'go' : d.state === 'Free' ? '' : 'no'}`}>{d.state === 'Docked' ? tr('acoplada') : d.state === 'Bounced' ? tr('encostou torto') : d.state === 'Crashed' ? tr('bateu') : go ? tr('pode encostar') : tr('ainda não')}</span></h4>
      {d.state === 'Docked'
        ? <><p className="hint">{tr('Presa e selada. Para sair, solte as travas: as molas afastam a nave.')}</p><Confirm className="btn" disabled={!station.canCommand} ask={tr('Soltar mesmo?')} onConfirm={() => station.uplink('Undock')}>{tr('Soltar do porto')}</Confirm></>
        : <>
          <table className="checks"><tbody>{rows.map((r) => <tr key={r.id} className={r.ok ? 'ok' : ''}><td aria-label={r.ok ? tr('dentro do limite') : tr('fora do limite')}>{r.ok ? '✓' : '·'}</td><th>{CHECK[r.id][0]()}</th><td>{num(r.value, CHECK[r.id][2]).replace('-', '−')}{CHECK[r.id][1] === '°' ? '' : ' '}{CHECK[r.id][1]}</td><td>≤ {num(r.limit, CHECK[r.id][2])}</td></tr>)}</tbody></table>
          {fast && <p className="warnbox">{tr('Depressa demais para esta distância. Freie até {v} m/s.', { v: num(speedLimit(d.pos[0]), 2) })}</p>}
          {station.sim?.mission && d.state !== 'Crashed' && <button className={`btn ${auto ? 'on' : ''}`} aria-pressed={!!auto} onClick={() => send('sim', { do: { autopilot: !auto } })}>{auto ? tr('Piloto automático chegando: assumir') : tr('Deixar o piloto automático chegar')}</button>}
          {d.state === 'Crashed' && <button className="btn on" onClick={() => send('sim', { do: { restart: null } })}>{tr('Tentar de novo')}</button>}
        </>}
    </section>
  )
}

function Orbit() {
  useChannels('telemetry')
  const l = pilot.view
  if (!l) return null
  const e = elements(l.rel, l.body)
  const row = (k: string, v: string) => <div className="kv"><span>{k}</span><b>{v}</b></div>
  return (
    <section className="pc">
      <h4>{tr('Órbita')}<span className="tag">{BODY_NAME[l.body]}</span></h4>
      {row(tr('Velocidade'), `${num(norm(l.rel.v), 3)} km/s`)}
      {row(tr('Altura'), fmtKm(norm(l.rel.r) - BODY[l.body].radius))}
      {row(tr('Apogeu'), Number.isFinite(e.ap) ? fmtKm(e.ap) : tr('fuga'))}
      {row(tr('Perigeu'), fmtKm(e.pe))}
      {row(tr('Inclinação da órbita'), `${num(e.inc, 2)}°`)}
      {row(tr('Uma volta'), Number.isFinite(e.period) ? fmtDuration(e.period) : '—')}
    </section>
  )
}

// ---------- rodapé ----------

function Foot() {
  useChannels('telemetry', 'sim', 'replay')
  const t = station.telem!, c = t.craft!, d = t.dock
  const now = d?.state === 'Docked' ? tr('Acoplada na estação') : d ? tr('Aproximação, a {d} m do porto', { d: num(Math.hypot(...d.pos), 0) }) : stateName(t.state)
  const acts = [(c.jets >> 6) && tr('empurrando'), (c.jets & 63) && tr('girando'), t.traj!.thrust > 0 && tr('motor principal aceso')].filter(Boolean).join(', ')
  return (
    <footer className="pfoot">
      <div><span>{tr('Agora')}</span><b>{now}</b></div>
      <div><span>{tr('Modo de apontar')}</span><b>{c.mode ? tr(POINTING[c.mode]) : '—'}</b></div>
      <div><span>{tr('Propulsores')}</span><b>{acts || tr('apagados')}</b></div>
      <div><span>{tr('Contato')}</span><b className={station.live ? '' : 'crit'}>{station.live ? tr('com sinal') : tr('sem sinal')}</b></div>
      <button className="btn danger" disabled={!station.canCommand} title={tr('Apaga os motores e para o giro')} onClick={() => { station.uplink('EngineCut'); send('point', { mode: 'Manual' }) }}>{tr('Parar tudo')}</button>
    </footer>
  )
}
