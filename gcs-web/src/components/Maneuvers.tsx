// Planejador de manobras: missão, manobras prontas, lista de queimas e os detalhes da escolhida.

import { useEffect, useMemo, useState } from 'react'
import * as A from '../lib/astro'
import { download } from '../lib/export'
import { clock, dateTime, fmtDuration, until } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { BODY_NAME, MISSION } from '../lib/labels'
import { fmtKm } from '../lib/units'
import { mission, setSpace } from '../lib/mission'
import { station, useChannels } from '../lib/store'
import type { Mission, Space } from '../types'
import { Confirm, NumField, Stat } from './Fields'
import { Icon } from './Icons'
import { Porkchop } from './Porkchop'

const { DAY, norm } = A
const last = <T,>(a: T[]) => a[a.length - 1]
const total = () => mission.nodes.reduce((m, n) => m + norm(n.dv), 0)

export function ManeuverPanel() {
  useChannels('mission', 'station', 'conn', 'sim')
  const sp = station.station?.profile.space
  if (!sp) return null
  if (!mission.ready) return <div className="db"><p className="hint">{tr('Sem órbita de partida. Escolha uma nave em Planejar ou busque um TLE em Rastrear.')}</p></div>
  return (
    <>
      {station.sim?.mission?.autopilot && <p className="hint pad">{tr('O piloto automático do simulador cuida das queimas. Se você mexer nelas, ele sai e a nave segue o seu plano.')}</p>}
      <div className="db first">
        <label className="nf"><span>{tr('Destino')}</span>
          <select value={sp.mission} onChange={(e) => setSpace({ mission: e.target.value as Mission })}>{Object.entries(MISSION).map(([k, v]) => <option key={k} value={k}>{tr(v)}</option>)}</select></label>
        {sp.mission === 'geo' && <><button className="btn on" disabled={mission.busy} onClick={() => mission.append((s) => A.toGeo(s, s.t))}>{tr('Levar à órbita geoestacionária')}</button>
          <p className="hint">{tr('Sai da última órbita do plano. A longitude de chegada não é escolhida.')}</p></>}
        {sp.mission === 'moon' && <Moon sp={sp} />}
        {sp.mission === 'station' && <p className="hint">{tr('No simulador, o piloto automático alcança a estação, espera a hora de voltar e freia para cair numa das áreas de pouso.')}</p>}
        {(sp.mission === 'mars' || sp.mission === 'venus') && <Planet key={sp.mission} sp={sp} body={sp.mission} />}
        {mission.busy && <p className="hint" role="status">{tr('Calculando…')}</p>}
        {mission.note && <p className="warnbox" role="status">{mission.note}</p>}
      </div>
      <details open={sp.mission === 'earth' || sp.mission === 'station'}><summary>{tr('Manobras prontas')}<span className="ch"><Icon.chevron /></span></summary><div className="db"><Tools /></div></details>
      <div className="rp-h static">{tr('Queimas')}<span className="sp" />{mission.nodes.length > 0 && <Confirm ask={tr('Apagar todas?')} onConfirm={() => mission.clear()}>{tr('Limpar')}</Confirm>}</div>
      <NodeList />
    </>
  )
}

function CaptureFields({ sp }: { sp: Space }) {
  const c = sp.capture
  return (
    <div className="grid2">
      <NumField label={tr('Altura na passagem')} unit="km" min={10} max={500000} value={c.pe} onCommit={(pe) => setSpace({ capture: { ...c, pe } })} />
      {c.ap === null ? <span /> : <NumField label={tr('Ponto mais alto')} unit="km" min={10} max={500000} value={c.ap} onCommit={(ap) => setSpace({ capture: { ...c, ap } })} />}
      <label className="tog wide"><input type="checkbox" checked={c.ap !== null} onChange={(e) => setSpace({ capture: { ...c, ap: e.target.checked ? (sp.mission === 'moon' ? c.pe : 40_000) : null } })} />{tr('Frear e ficar em órbita')}</label>
    </div>
  )
}

function Moon({ sp }: { sp: Space }) {
  const [free, setFree] = useState(false)
  const go = () => mission.run(() => {
    const s = mission.state(mission.now)
    const from: A.Parking | null = free ? { alt: sp.parking.perigee_km || 200, inc: sp.parking.inc || 28.5, t: mission.now } : s && { state: s, t: s.t }
    return from && (A.toMoon(from, sp.capture)?.plan ?? null)
  })
  return (
    <>
      <CaptureFields sp={sp} />
      <label className="tog"><input type="radio" name="from" checked={!free} onChange={() => setFree(false)} />{tr('Sair da órbita em que a nave está')}</label>
      <label className="tog"><input type="radio" name="from" checked={free} onChange={() => setFree(true)} />{tr('Escolher o plano da órbita de partida')}</label>
      <p className="hint">{free ? tr('Como se o lançamento fosse marcado para o plano apontar para a Lua: sai logo, de {a} km e {i}°.', { a: num(sp.parking.perigee_km || 200, 0), i: num(sp.parking.inc || 28.5, 1) }) : tr('Procura nos próximos 28 dias a hora em que o plano da órbita aponta para a Lua.')}</p>
      <button className="btn on" disabled={mission.busy} onClick={go}>{tr('Calcular a ida à Lua')}</button>
    </>
  )
}

function Planet({ sp, body }: { sp: Space; body: 'mars' | 'venus' }) {
  const [grid, setGrid] = useState<{ rows: A.Window[]; best: A.Window } | null>(null)
  const [w, setW] = useState<A.Window | null>(null)
  const [busy, setBusy] = useState(false)
  const alt = Math.max(160, sp.parking.perigee_km || 300)
  const { pe, ap } = sp.capture
  useEffect(() => { setGrid(null); setW(null) }, [alt, pe, ap])
  const search = () => {
    setBusy(true)
    setTimeout(() => {
      const g = A.porkchop(body, mission.now + DAY, alt, sp.capture)
      if (g.best) { setGrid({ rows: g.rows, best: g.best }); setW(g.best) }
      setBusy(false)
    }, 30)
  }
  return (
    <>
      <CaptureFields sp={sp} />
      {!grid ? <button className="btn on" disabled={busy} onClick={search}>{busy ? tr('Calculando…') : tr('Procurar janelas de lançamento')}</button> : (
        <>
          <Porkchop rows={grid.rows} best={grid.best} value={w} onPick={setW} />
          <button className="btn on" disabled={mission.busy || !w} onClick={() => mission.run(() => A.toPlanet(body, w!, alt, sp.parking.inc || 28.5, sp.capture)?.plan ?? null)}>{tr('Usar esta janela')}</button>
        </>
      )}
      <p className="hint">{tr('Parte de uma órbita de {a} km com o plano certo para a data, e não da órbita em que a nave está hoje.', { a: num(alt, 0) })}</p>
    </>
  )
}

function Tools() {
  const l = mission.lastLeg
  const [alt, setAlt] = useState(1000)
  const [inc, setInc] = useState(0)
  const [circ, setCirc] = useState(800)
  const t = mission.target
  if (!l) return null
  if (l.start.e >= 1) {
    const a = t && mission.traj?.approaches.find((x) => x.body === t)
    return a ? <button className="btn" onClick={() => mission.append(() => { const n = A.brake(mission.plan, t, station.station!.profile.space.capture.ap ?? a.alt); return n && [n] })}>{tr('Frear na passagem ({b})', { b: BODY_NAME[t] })}</button>
      : <p className="hint">{tr('A nave escapa depois da última queima. Para voltar a ter uma órbita, mude as queimas.')}</p>
  }
  const at = (where: 'pe' | 'ap', f: (p: A.State, b: A.BodyId) => A.V3) => mission.append((s, b) => {
    const p = A.nextAt(s, s.t, where, b)
    return [{ t: p.t, dv: f(A.relative(p, b, p.t), b) }]
  })
  const earth = l.body === 'earth'
  return (
    <>
      <div className="sub">{tr('Tornar a órbita circular')}</div>
      <div className="brow"><button className="btn" onClick={() => at('ap', A.circularize)}>{tr('No ponto mais alto')}</button><button className="btn" onClick={() => at('pe', A.circularize)}>{tr('No ponto mais baixo')}</button></div>
      <div className="sub">{tr('Mudar a altura do outro lado')}</div>
      <div className="toolrow"><NumField label="" unit="km" min={-5000} max={1000000} value={alt} onCommit={setAlt} /><button className="btn" onClick={() => at('pe', (p, b) => A.raise(p, alt, b))}>{tr('Queimando embaixo')}</button><button className="btn" onClick={() => at('ap', (p, b) => A.raise(p, alt, b))}>{tr('Em cima')}</button></div>
      {earth && <>
        <div className="sub">{tr('Outra órbita circular (Hohmann)')}</div>
        <div className="toolrow"><NumField label="" unit="km" min={150} max={400000} value={circ} onCommit={setCirc} /><button className="btn" onClick={() => mission.append((s) => A.hohmann(s, s.t, circ))}>{tr('Duas queimas')}</button></div>
        <div className="sub">{tr('Mudar a inclinação')}</div>
        <div className="toolrow"><NumField label="" unit="°" min={0} max={180} value={inc} onCommit={setInc} /><button className="btn" onClick={() => mission.append((s) => { const p = A.nextAt(s, s.t, 'node'); return [{ t: p.t, dv: A.plane(p, inc) }] })}>{tr('No equador')}</button></div>
      </>}
      <p className="hint">{tr('Cada uma entra depois da última queima. Para criar uma à mão, clique na trajetória.')}</p>
    </>
  )
}

function NodeList() {
  useChannels('telemetry')
  const now = mission.now
  return (
    <div className="nlist">
      {mission.nodes.map((n, i) => (
        <button key={n.id} className={`wrow ${n.id === mission.sel ? 'sel' : ''}`} onClick={() => mission.goTo(n.id)}>
          <i className="nd3">{i + 1}</i><span>{n.t > now ? tr('em {t}', { t: until(n.t - now) }) : tr('já passou')}</span><b>{num(norm(n.dv), 1)} m/s</b>
        </button>
      ))}
      {!mission.nodes.length && <p className="hint pad">{tr('Nenhuma. Clique na trajetória ou use uma manobra pronta.')}</p>}
    </div>
  )
}

/** Painel direito: a queima escolhida, a órbita que fica e o propelente. */
export function ManeuverDetails() {
  useChannels('mission', 'telemetry', 'station', 'sim')
  const sp = station.station?.profile.space
  const tj = mission.traj
  const burns = mission.nodes.map((n) => norm(n.dv)), key = burns.join()
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const b = useMemo(() => A.budget(sp?.payload_kg ?? 0, sp?.stages ?? [], burns), [sp, key])
  if (!sp || !tj) return null
  const i = mission.nodes.findIndex((n) => n.id === mission.sel)
  const info = i >= 0 ? tj.nodes.find((n) => n.node === mission.nodes[i]) : undefined
  const end = last(tj.legs), shown = info ? { el: info.after, body: info.body } : { el: end.start, body: end.body }
  const drift = mission.drift
  const short = b.spent.find((s) => s.short > 0)
  // No simulador o tanque é o de agora, não o da partida.
  const sim = station.sim?.mission, live = sim && sim.status !== 'pad' && sim.status !== 'climb'
  const ahead = mission.nodes.reduce((m, n) => (n.t > mission.now ? m + norm(n.dv) : m), 0)
  const left = live ? sim.dv - ahead : b.left
  return (
    <div className="rp-b">
      {drift !== null && drift > 100 && <div className="pw warn"><b aria-hidden="true">!</b><span>{tr('A nave está a {d} de onde o plano previa.', { d: fmtKm(drift) })} <button className="btn" onClick={() => mission.rebase()}>{tr('Refazer a partir de agora')}</button></span></div>}
      {i >= 0 && <NodeCard key={mission.sel} i={i} info={info} spent={b.spent[i]} />}
      <div className="rp-h static">{info ? tr('Órbita depois da queima {n}', { n: i + 1 }) : mission.nodes.length ? tr('Órbita final') : station.orbit?.planned ? tr('Órbita de partida') : tr('Órbita atual')}<span className="sp" /><span className="tag">{BODY_NAME[shown.body]}</span></div>
      <div className="vals">
        <Stat k={tr('Ponto mais baixo')} v={fmtKm(shown.el.pe)} cls={shown.el.pe < A.BODY[shown.body].air ? 'crit' : ''} /><Stat k={tr('Ponto mais alto')} v={shown.el.e < 1 ? fmtKm(shown.el.ap) : tr('escapa')} />
        {shown.body === 'earth' && shown.el.e < 1 ? <Stat k={tr('Inclinação da órbita')} v={num(shown.el.inc, 2)} u="°" /> : <Stat k={tr('Excentricidade')} v={num(shown.el.e, 3)} />}
        {shown.el.e < 1 ? <Stat k={tr('Uma volta em')} v={until(shown.el.period * 1000)} /> : <Stat k={tr('Velocidade no infinito')} v={num(shown.el.vinf, 2)} u="km/s" />}
      </div>
      {(tj.approaches.length > 0 || tj.end) && <div className="db tight top-line">
        {tj.approaches.map((a) => <div key={a.body} className="kv"><span>{a.alt > 0 ? tr('Passagem: {b}', { b: BODY_NAME[a.body] }) : tr('Impacto: {b}', { b: BODY_NAME[a.body] })}</span><b>{a.alt > 0 ? `${fmtKm(a.alt)} · ` : ''}{dateTime(a.t)}</b></div>)}
        {tj.end && <div className="pw crit"><b aria-hidden="true">✕</b><span>{tr('Fim da trajetória: {b}, {t}, a {v} km/s.', { b: BODY_NAME[tj.end.body], t: dateTime(tj.end.t), v: num(tj.end.v, 1) })}</span></div>}
      </div>}
      <div className="rp-h static">{tr('Propelente')}</div>
      {sp.stages.length ? (
        <>
          <div className="vals"><Stat k={tr('Δv do plano')} v={num(live ? ahead : total(), 0)} u="m/s" /><Stat k={tr('Δv que sobra')} v={num(Math.max(0, left), 0)} u={tr('de {t} m/s', { t: num(b.total, 0) })} cls={live ? (left < 0 ? 'crit' : '') : short ? 'crit' : ''} /></div>
          {live && left < 0 && <div className="pw crit"><b aria-hidden="true">✕</b><span>{tr('Falta propelente para o plano: {v} m/s.', { v: num(-left, 0) })}</span></div>}
          {short && !live && <div className="pw crit"><b aria-hidden="true">✕</b><span>{tr('Falta propelente: a queima {n} fica devendo {v} m/s.', { n: b.spent.indexOf(short) + 1, v: num(short.short, 0) })}</span></div>}
        </>
      ) : <div className="db"><div className="kv"><span>{tr('Δv do plano')}</span><b>{num(total(), 0)} m/s</b></div><p className="hint">{tr('Informe a massa e os motores da nave em Planejar para saber se o propelente dá.')}</p></div>}
      {mission.nodes.length > 0 && <div className="db"><button className="btn" onClick={() => exportBurns(b.spent)}><Icon.download />{tr('Baixar a lista de queimas')}</button></div>}
      <p className="hint pad">{tr('Para planejar e entender, não para navegar: as queimas contam como instantâneas, sem arrasto nem pressão da luz, e as posições dos astros erram até uns minutos de arco.')}</p>
    </div>
  )
}

function NodeCard({ i, info, spent }: { i: number; info?: A.NodeInfo; spent: A.Spent }) {
  const n = mission.nodes[i]
  const sp = station.station!.profile.space
  const site = station.station?.site
  const t = mission.target
  const P = info && info.before.e < 1 ? info.before.period * 1000 : 0
  const set = (k: 0 | 1 | 2) => (v: number) => { const dv: A.V3 = [...n.dv]; dv[k] = v; mission.setNode(n.id, { dv }) }
  const shift = (d: number) => mission.setNode(n.id, { t: n.t + d })
  const look = site && info && A.lookAt(site, info.state.r, n.t)
  const local = new Date(n.t - new Date(n.t).getTimezoneOffset() * 60_000).toISOString().slice(0, 19)
  // Quanto da volta ela dura: acima de uns 25° a conta instantânea engana.
  const rel = info && A.relative(info.state, info.body, info.state.t)
  const long = rel && spent.seconds * (norm(A.cross(rel.r, rel.v)) / A.dot(rel.r, rel.r)) > 0.45
  const aim = () => {
    const dv = A.correct(mission.plan, i, t!, sp.capture.pe)
    if (dv) mission.setNode(n.id, { dv })
    else mission.fail(tr('Daqui a correção não converge. Aproxime a trajetória do destino à mão primeiro.'))
  }
  return (
    <div className="ncard">
      <div className="rp-h static"><i className="nd3">{i + 1}</i>{tr('Queima')}<span className="sp" /><b>{num(norm(n.dv), 1)} m/s</b><button className="ib" aria-label={tr('Apagar a queima')} title={tr('Apagar a queima')} onClick={() => mission.removeNode(n.id)}>✕</button></div>
      <div className="db">
        <div className="grid3">
          <NumField label={tr('Progrado')} unit="m/s" min={-20000} max={20000} value={+n.dv[0].toFixed(2)} onCommit={set(0)} />
          <NumField label={tr('Normal')} unit="m/s" min={-20000} max={20000} value={+n.dv[1].toFixed(2)} onCommit={set(1)} />
          <NumField label={tr('Radial')} unit="m/s" min={-20000} max={20000} value={+n.dv[2].toFixed(2)} onCommit={set(2)} />
        </div>
        <label className="nf"><span>{tr('Hora do meio da queima')}</span><input type="datetime-local" step={1} value={local} onChange={(e) => { const v = new Date(e.target.value).getTime(); if (Number.isFinite(v)) mission.setNode(n.id, { t: v }) }} /></label>
        <div className="brow">
          {P > 0 && <button className="btn" onClick={() => shift(-P)}>{tr('−1 volta')}</button>}
          <button className="btn" onClick={() => shift(-60_000)}>−1 min</button><button className="btn" onClick={() => shift(-5000)}>−5 s</button><button className="btn" onClick={() => shift(5000)}>+5 s</button><button className="btn" onClick={() => shift(60_000)}>+1 min</button>
          {P > 0 && <button className="btn" onClick={() => shift(P)}>{tr('+1 volta')}</button>}
        </div>
        {t && info && info.body !== t && <button className="btn" onClick={aim}><Icon.target />{tr('Acertar a mira: {b} a {d}', { b: BODY_NAME[t], d: fmtKm(sp.capture.pe) })}</button>}
        {sp.stages.length > 0 && isFinite(spent.seconds) && norm(n.dv) > 0 && <>
          <div className="kv"><span>{tr('Acender às')}</span><b>{clock(n.t - spent.seconds * 500)} · {tr('por {d}', { d: fmtDuration(spent.seconds) })}</b></div>
          <div className="kv"><span>{tr('Gasta')}</span><b>{num(spent.used, spent.used < 10 ? 2 : 0)} kg · {sp.stages[spent.stage]?.engine.name}</b></div>
        </>}
        {long && <p className="warnbox">{tr('Queima longa demais para contar como instantânea: na prática gasta mais. Divida em várias voltas ou use um motor mais forte.')}</p>}
        {look && <div className="kv"><span>{tr('Da estação')}</span><b>{look.el > 0 ? tr('visível a {e}°, {d}', { e: num(look.el, 0), d: fmtKm(look.range) }) : tr('abaixo do horizonte')}</b></div>}
      </div>
    </div>
  )
}

function exportBurns(spent: A.Spent[]) {
  const row = (n: A.Node, i: number) => [i + 1, new Date(n.t).toISOString(), ...n.dv.map((x) => x.toFixed(3)), norm(n.dv).toFixed(3), isFinite(spent[i].seconds) ? spent[i].seconds.toFixed(1) : '', spent[i].used.toFixed(3), spent[i].mass.toFixed(3)].join(',')
  download('queimas.csv', ['n,utc,progrado_ms,normal_ms,radial_ms,dv_ms,duracao_s,propelente_kg,massa_depois_kg', ...mission.nodes.map(row)].join('\n') + '\n', 'text/csv')
}
