// Lançar: a contagem e, no mesmo lugar, o voo: propelente, motores, atitude, números e sequência.

import { useMemo, type ReactNode } from 'react'
import { Chart, type Mark } from '../components/Chart'
import { AttitudeCard, Gauge, StageRows, VehicleArt } from '../components/Cockpit'
import { Confirm, Stat } from '../components/Fields'
import { Icon } from '../components/Icons'
import { expectedAt, expectedTrack, progress, sequence, type Step } from '../lib/ascent'
import { cardinal, dateTime, fmtCount, fmtDist, fmtDuration, opt, tPlus, until } from '../lib/format'
import { distance } from '../lib/geo'
import { num, t as tr } from '../lib/i18n'
import { BODY_NAME, criterionName, eventName, holdReason, stateName } from '../lib/labels'
import { station, useChannels } from '../lib/store'
import { fmtForce, fmtKm, fmtMass } from '../lib/units'
import type { LaunchMsg, StationMsg, Telemetry } from '../types'
import { Emergency, liftoffAt, Recovery } from './FlyView'

const PHASE = (l: LaunchMsg): string =>
  ({ idle: tr('Contagem parada'), counting: tr('Contando'), hold: tr('Em espera: {r}', { r: holdReason(l.reason) }), ignition: tr('Ignição'), flight: tr('Em voo'), misfire: tr('Falha de ignição') })[l.phase]

const CRAFT = ['Detumble', 'Safe', 'Nominal', 'Science', 'Downlink']

export function LaunchView() {
  useChannels('launch', 'station', 'telemetry', 'conn', 'plan', 'ascent', 'sim', 'events')
  const l = station.launch
  const s = station.station
  const t = station.telem
  if (!l || !s) return <div className="full"><p className="hint">{tr('Aguardando a ponte…')}</p></div>
  const launcher = s.profile.kind === 'spacecraft' && !!s.profile.space.launcher
  if ((s.profile.kind === 'spacecraft' && !launcher) || t?.kind === 'spacecraft') {
    return <div className="full"><div className="card"><h3>{tr('Nave em órbita')}</h3><p className="desc">{tr('Uma nave já em órbita não tem contagem. Para lançá-la, escolha um lançador em Planejar. As passagens e os comandos dela ficam em Órbita.')}</p><div className="brow"><button className="btn on" onClick={() => station.setView('orbit')}>{tr('Abrir Órbita')}</button></div></div></div>
  }
  const balloon = s.profile.kind === 'probe'
  const free = launcher && CRAFT.includes(t?.state ?? '')
  // O voo conta a partir da decolagem, mesmo lançado sem a contagem daqui.
  const flying = t?.t_flight != null
  const steps = sequence(launcher ? station.ascent?.climb : undefined, launcher ? null : station.plan, station.events, passedQ(t))
  return (
    <div className="full launch">
      <Head l={l} s={s} t={t} free={free} flying={flying} balloon={balloon} steps={steps} />
      <div className={`deck ${balloon ? 'two' : ''}`}>
        {!balloon && <div className="stack left"><Vehicle s={s} t={t} />{flying && <Weather launcher={launcher} />}</div>}
        <div className="stack main">
          <Numbers s={s} t={t} free={free} launcher={launcher} />
          <div className="pair">
            {!balloon && <AttitudeCard a={t?.att ?? null} known={!!t?.known && !t.tracker} />}
            <Charts launcher={launcher} balloon={balloon} />
          </div>
          {flying && (balloon || t?.env) && <div className="cols">{t?.env && <Environment t={t} />}{balloon && <Weather launcher={false} />}</div>}
        </div>
        <div className="stack side">
          {flying ? <>
            <Sequence steps={steps} t={t} />
            {launcher && <OrbitNow t={t!} free={free} />}
            {!launcher && <section className="card rec"><h3>{tr('Recuperação')}</h3><Recovery />{t!.state !== 'Landed' && !t!.tracker && <Emergency />}</section>}
            <Systems t={t} free={free} />
          </> : <>
            <Criteria l={l} />
            <Systems t={t}><ArmRow t={t} recovery={!launcher} /></Systems>
          </>}
        </div>
      </div>
      {!flying && <div className="cols">
        <Checklist l={l} s={s} />
        <Votes l={l} s={s} />
        {!balloon && s.launch.ignition === 'pad_box' && <PadBox />}
        {launcher && <Window />}
        <Weather launcher={launcher} />
        {t?.env && <Environment t={t} />}
        <Sequence steps={steps} t={t} />
      </div>}
    </div>
  )
}

/** Lançador apagado e descendo: não vai chegar. */
const falling = (t: Telemetry | null, free: boolean) => t?.kind === 'launcher' && !free && t.t_flight !== null && t.vz < -50 && !t.prop?.thrust

/** A pressão máxima só se sabe depois que ela passa. */
const passedQ = (t: Telemetry | null) => (t?.max_q_t != null && t.max_q > 500 && (t.q ?? 0) < t.max_q * 0.9 ? t.max_q_t : null)

// ---------- cabeçalho: relógio, comandos e linha do voo ----------

function Head({ l, s, t, free, flying, balloon, steps }: { l: LaunchMsg; s: StationMsg; t: Telemetry | null; free: boolean; flying: boolean; balloon: boolean; steps: Step[] }) {
  const cfg = s.launch
  const left = l.phase === 'idle' ? cfg.count_s : l.left
  const landed = t?.state === 'Landed'
  const lost = station.sim?.mission?.status === 'failed'
  const falls = falling(t, free)
  const bad = l.criteria.filter((c) => !c.ok).length
  const phase = flying ? (lost ? tr('Missão perdida') : falls ? tr('Caindo, sem chegar à órbita') : free ? tr('Nave solta em órbita') : stateName(t?.state)) : PHASE(l)
  return (
    <section className={`mission ${flying ? (lost || falls ? 'misfire' : 'flight') : l.phase}`}>
      <div className="mrow">
        <div className="who">
          <b>{s.profile.name}</b>
          <span>{station.sim?.mission && flying ? tr('Simulador, {v}×', { v: num(station.sim.rate, station.sim.rate < 10 && station.sim.rate % 1 ? 1 : 0) }) : s.site ? `${num(Math.abs(s.site.lat), 3)}° ${s.site.lat < 0 ? 'S' : 'N'}, ${num(Math.abs(s.site.lon), 3)}° ${cardinal(s.site.lon < 0 ? 270 : 90)}` : tr('sem local definido')}</span>
          <span className={`link ${t?.connected ? 'ok' : 'bad'}`}><i aria-hidden="true" />{t?.connected ? tr('telemetria chegando') : t?.known ? tr('sem telemetria') : tr('Sem veículo')}</span>
        </div>
        <div className="clk"><span className="ph">{phase}</span><b>{flying ? (t!.t_flight! < 172_800 ? fmtCount(-Math.max(0, t!.t_flight!)) : tPlus(t!.t_flight!)) : fmtCount(left)}</b></div>
        <div className="acts">
          {!flying && <span className={`tag verdict ${bad ? '' : 'go'}`}>{bad ? tr('{n} pendentes', { n: bad }) : 'GO'}</span>}
          <div className="brow">
            {!flying && (l.phase === 'idle' || l.phase === 'misfire') && <button className="btn on big" disabled={!station.canCommand || l.safe_in > 0} onClick={() => station.send({ cmd: 'count_start' })}>{tr('Iniciar contagem')}</button>}
            {l.phase === 'counting' && <button className="btn big hold" onClick={() => station.send({ cmd: 'count_hold' })}>{tr('SEGURAR')}</button>}
            {l.phase === 'hold' && <button className="btn on big" onClick={() => station.send({ cmd: 'count_resume' })}>{tr('Retomar')}</button>}
            {!flying && l.phase !== 'idle' && l.phase !== 'flight' && <Confirm ask={tr('Cancelar mesmo?')} className="btn big" onConfirm={() => station.send({ cmd: 'count_scrub' })}>{tr('Cancelar lançamento')}</Confirm>}
            {flying && (free ? <button className="btn on big" onClick={() => station.setView('orbit')}><Icon.orbit />{tr('Acompanhar no espaço')}</button> : <button className="btn on big" onClick={() => station.setView('fly')}>{tr('Acompanhar no mapa')}</button>)}
            {l.phase === 'flight' && landed && <button className="btn big" onClick={() => station.send({ cmd: 'count_scrub' })}>{tr('Encerrar')}</button>}
          </div>
        </div>
      </div>
      {l.phase === 'misfire' && <p className="crit">{l.safe_in > 0 ? tr('Ninguém se aproxima da rampa por mais {s} s.', { s: Math.ceil(l.safe_in) }) : tr('O tempo de segurança acabou. Aproxime-se pelo lado, com a chave da caixa na mão.')}</p>}
      {t?.default_key && !flying && <p className="warnbox">{tr('O veículo usa a chave de comando de fábrica: qualquer pessoa com um rádio igual pode comandá-lo. Troque a chave antes de voar.')}</p>}
      {steps.length > 1 && <Rail steps={steps} t={t?.t_flight ?? null} />}
      {!flying && <p className="hint">{balloon ? tr('No T−0 solte o balão à mão.') : cfg.ignition === 'pad_box' ? tr('A caixa de ignição é armada em T−10 e acende em T−0. Segurar a contagem desarma a caixa.') : tr('Ignição manual: no T−0 acione o seu próprio sistema de disparo.')}</p>}
    </section>
  )
}

const stepTime = (x: Step) => (x.at !== null ? tPlus(Math.max(0, x.at)) : x.plan !== null ? `T+${x.plan < 100 ? num(x.plan, x.plan && x.plan < 20 ? 1 : 0) : fmtDuration(x.plan)}` : '')

/** A linha do voo: acontecimentos com o mesmo espaço entre eles, e até onde já se foi. */
function Rail({ steps, t }: { steps: Step[]; t: number | null }) {
  const at = progress(steps, t)
  const n = steps.length
  const edge = 50 / n
  return (
    <div className="way" style={{ gridTemplateColumns: `repeat(${n}, minmax(0, 1fr))` }}>
      <div className="track" style={{ left: `${edge}%`, right: `${edge}%` }}><i style={{ width: `${(at / (n - 1)) * 100}%` }} /></div>
      {steps.map((x, i) => <div key={i} className={`wp ${x.at !== null ? 'done' : i === Math.floor(at) + 1 && t !== null ? 'next' : ''}`}><i aria-hidden="true" /><b>{eventName(x.code)}</b><span>{stepTime(x)}</span></div>)}
    </div>
  )
}

// ---------- veículo ----------

function Vehicle({ s, t }: { s: StationMsg; t: Telemetry | null }) {
  const p = t?.prop
  const launcher = s.profile.kind === 'spacecraft'
  const fairing = launcher && !station.events.some((e) => e.code === 'Fairing' || e.code === 'Separation') && !CRAFT.includes(t?.state ?? '')
  const free = launcher && CRAFT.includes(t?.state ?? '')
  return (
    <section className="card vehicle">
      <h3>{tr('Motores e propelente')} {p && <span className="tag">{p.measured ? tr('medido') : launcher ? tr('do perfil') : tr('estimado')}</span>}</h3>
      {p ? <>
        <div className="vbox">
          <VehicleArt p={p} profile={s.profile} fairing={fairing} />
          <div className="vcol">
            {launcher && <div className="stage craft"><header><b>{tr('Nave')}</b><span className={`tag ${free ? 'go' : ''}`}>{free ? tr('solta') : fairing ? tr('na coifa') : tr('coifa solta')}</span></header>
              <p>{free && t?.traj ? tr('{m}, com {p} de propelente', { m: fmtMass(t.traj.mass), p: fmtMass(t.traj.prop) }) : fmtMass(craftMass(s))}</p></div>}
            <StageRows p={p} />
          </div>
        </div>
        <div className="vals">
          <Stat k={tr('Empuxo total')} v={fmtForce(p.thrust)} /><Stat k={tr('Massa agora')} v={fmtMass(p.mass)} />
          <Stat k={tr('Empuxo/peso')} v={num(p.twr, 2)} />
          {p.power !== null || launcher ? <Stat k={tr('Potência')} v={p.power === null ? '—' : num(p.power * 100, 0)} u={p.power === null ? '' : '%'} /> : <Stat k={tr('Classe do motor')} v={station.plan?.motor_class ?? '—'} />}
          {p.dv !== null && <><Stat k={tr('Ainda pode ganhar')} v={num(p.dv, 0)} u="m/s" /><Stat k={tr('Propelente a bordo')} v={fmtMass(p.stages.reduce((a, x) => a + x.prop, 0))} /></>}
        </div>
        {!p.measured && !launcher && <p className="hint">{tr('Estimado pela curva do motor: motor sólido não mede o próprio propelente.')}</p>}
      </> : <p className="hint">{t?.tracker ? tr('Um rastreador GPS só manda a posição: não há dados dos motores.') : tr('Sem dados dos motores.')}</p>}
    </section>
  )
}

const craftMass = (s: StationMsg) => s.profile.space.payload_kg + s.profile.space.stages.reduce((a, x) => a + x.dry_kg + x.prop_kg, 0)

// ---------- números ----------

function Numbers({ s, t, free, launcher }: { s: StationMsg; t: Telemetry | null; free: boolean; launcher: boolean }) {
  const pl = station.plan
  const c = launcher ? station.ascent?.climb : undefined
  const balloon = s.profile.kind === 'probe'
  const track = useMemo(() => expectedTrack(c, launcher ? null : pl), [c, pl, launcher])
  // Na subida: o tranco do paraquedas é bem maior que a força do motor.
  const until0 = launcher ? Infinity : pl?.t_apogee || Infinity
  const top = useMemo(() => track.filter((p) => p.t <= until0).reduce((a, p) => ({ alt: Math.max(a.alt, p.alt), v: Math.max(a.v, p.v), g: Math.max(a.g, p.g) }), { alt: 0, v: 0, g: 0 }), [track, until0])
  const want = free ? null : expectedAt(track, t?.t_flight)
  const on = !!t?.known
  const sat = free ? t?.sat : null
  const speed = (v: number) => (v >= 3000 ? [num(v / 1000, 2), 'km/s'] : [num(v, v < 100 ? 1 : 0), 'm/s'])
  const [v, vu] = speed(on ? t!.speed : 0)
  const maxQ = launcher ? c?.max_q : pl?.max_q
  const ratio = (a: number | undefined | null, b: number | undefined) => (on && a != null && b ? a / b : null)
  const exp = (x: string) => tr('previsto {v}', { v: x })
  const down = t?.lat != null && t.lon != null && s.site ? distance(s.site, { lat: t.lat, lon: t.lon }) : null
  return (
    <section className="gauges" aria-label={tr('Números do voo')}>
      {sat ? <>
        <Gauge k={tr('Altura: {b}', { b: BODY_NAME[sat.body] })} v={fmtKm(sat.height)} />
        <Gauge k={tr('Velocidade')} v={num(sat.rel_speed, 2)} u="km/s" />
      </> : <>
        <Gauge k={tr('Altura')} v={on ? fmtDist(t!.alt) : '—'} part={ratio(t?.alt, top.alt)} want={want && want.alt / top.alt} sub={want ? exp(fmtDist(want.alt)) : top.alt ? tr('vai a {v}', { v: fmtDist(top.alt) }) : null} />
        <Gauge k={tr('Velocidade')} v={on ? v : '—'} u={on ? vu : ''} part={ratio(t?.speed, top.v)} want={want && want.v / top.v} sub={want ? exp(speed(want.v).join(' ')) : top.v ? tr('vai a {v}', { v: speed(top.v).join(' ') }) : null} />
      </>}
      <Gauge k={tr('Vel. vertical')} v={on ? num(t!.vz, Math.abs(t!.vz) < 100 ? 1 : 0) : '—'} u={on ? 'm/s' : ''} sub={on && t!.max_v > 1 ? `${tr('máx.')} ${num(t!.max_v, 0)} m/s` : null} />
      <Gauge k={tr('Aceleração')} v={on ? num(t!.g, 2) : '—'} u={on ? 'g' : ''} part={ratio(t?.g, top.g)} want={want && want.g / top.g} sub={want ? exp(`${num(want.g, 1)} g`) : top.g ? tr('vai a {v}', { v: `${num(top.g, 1)} g` }) : null} />
      {!balloon && <>
        <Gauge k="Mach" v={on ? opt(t!.mach, 2) : '—'} part={pl && !launcher ? ratio(t?.mach, pl.max_mach) : null} sub={t?.mach != null && t.mach >= 0.8 && t.mach <= 1.2 ? tr('passando pelo som') : pl && !launcher ? tr('vai a {v}', { v: num(pl.max_mach, 2) }) : null} />
        <Gauge k={tr('Pressão dinâmica')} v={t?.q != null ? num(t.q / 1000, 1) : '—'} u={t?.q != null ? 'kPa' : ''} part={ratio(t?.q, maxQ)} sub={passedQ(t) !== null ? tr('máx. {v} kPa em {t}', { v: num(t!.max_q / 1000, 1), t: tPlus(t!.max_q_t!) }) : maxQ ? tr('vai a {v}', { v: `${num(maxQ / 1000, maxQ < 1e4 ? 1 : 0)} kPa` }) : null} />
      </>}
      <Gauge k={tr('Distância da rampa')} v={down !== null ? fmtDist(down) : '—'} sub={down !== null && down > 20 && t?.bearing != null ? `${num(t.bearing, 0)}° ${cardinal(t.bearing)}` : null} />
      {launcher ? <Gauge k={tr('Velocidade orbital')} v={t?.traj ? num(t.traj.speed, 2) : '—'} u="km/s" sub={c ? tr('precisa de {v}', { v: `${num(c.points.at(-1)![2], 2)} km/s` }) : null} part={t?.traj && c ? t.traj.speed / c.points.at(-1)![2] : null} />
        : balloon ? <Gauge k={tr('Estouro do balão')} v={fmtDist(s.profile.balloon.burst_alt)} sub={t?.state === 'Ascent' && t.t_flight && t.alt > 50 && t.alt < s.profile.balloon.burst_alt ? tr('em {t}', { t: fmtDuration((s.profile.balloon.burst_alt - t.alt) / (t.alt / t.t_flight)) }) : null} part={ratio(t?.alt, s.profile.balloon.burst_alt)} />
          : <Gauge k={t?.coast?.apogee ? tr('Apogeu, se parar agora') : tr('Apogeu')} v={t?.coast?.apogee ? fmtDist(t.coast.apogee) : t?.t_flight != null ? fmtDist(t.max_alt) : pl ? fmtDist(pl.apogee) : '—'} part={t?.coast?.apogee && pl ? t.coast.apogee / pl.apogee : null} sub={t?.coast?.eta ? tr('em {t}', { t: fmtDuration(t.coast.eta) }) : t?.t_flight != null ? tr('medido') : tr('previsto')} />}
    </section>
  )
}

// ---------- gráficos ----------

function Charts({ launcher, balloon }: { launcher: boolean; balloon: boolean }) {
  useChannels('track')
  const t0 = liftoffAt()
  const c = launcher ? station.ascent?.climb : undefined
  const pl = launcher ? null : station.plan
  const n = t0 === null ? 0 : Math.floor(station.samples.length / 4), m = t0 === null ? 0 : station.track.length
  const site = station.station?.site
  const want = useMemo(() => expectedTrack(c, pl), [c, pl])
  const far = launcher || (pl?.apogee ?? 0) > 20_000, fast = launcher || (pl?.max_v ?? 0) > 3000
  // O tranco do paraquedas esconderia a subida.
  const rise = launcher || balloon || !pl ? Infinity : pl.t_apogee * 1.05
  // Voo de horas se lê em minutos.
  const long = (want.at(-1)?.t ?? 0) > 2400, unit = long ? 'min' : 's'
  const set = useMemo(() => {
    const k = far ? 1000 : 1, kv = fast ? 1000 : 1, kt = long ? 60 : 1
    const real = t0 === null ? [] : station.samples.filter((p) => p.t >= t0 - 0.5 && !CRAFT.includes(p.state))
    const pair = (a: [number, number][], b: [number, number][]) => [...(a.length ? [{ name: tr('previsto'), slot: 2 as const, pts: a }] : []), ...(b.length ? [{ name: tr('medido'), slot: 1 as const, pts: b }] : [])]
    const alt = t0 === null ? [] : station.track.filter((p) => p[0] >= t0 - 0.5).map((p) => [(p[0] - t0) / kt, p[3] / k] as [number, number])
    return {
      alt: pair(want.map((p) => [p.t / kt, p.alt / k]), alt),
      v: pair(want.map((p) => [p.t / kt, p.v / kv]), real.map((p) => [(p.t - t0!) / kt, p.speed / kv])),
      g: pair(want.filter((p) => p.t <= rise).map((p) => [p.t / kt, p.g]), real.filter((p) => p.t - t0! <= rise).map((p) => [(p.t - t0!) / kt, p.g])),
      path: c && site ? pair(c.points.map((p) => [distance(site, { lat: p[3], lon: p[4] }) / 1000, p[1]]), t0 === null ? [] : station.track.filter((p) => p[0] >= t0).map((p) => [distance(site, { lat: p[1], lon: p[2] }) / 1000, p[3] / 1000])) : null,
    }
    // As amostras e o trajeto crescem no lugar: o tamanho deles é que muda.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [want, t0, n, m, c, site, far, fast, rise, long])
  const marks: Mark[] = station.events.filter((e) => e.t !== null && e.t >= 0 && !e.body).map((e) => ({ x: e.t! / (long ? 60 : 1), label: eventName(e.code) }))
  return (
    <div className="graphs">
      <Chart title={tr('Altura')} time={unit} unit={far ? 'km' : 'm'} digits={far ? 1 : 0} zero height={150} series={set.alt} marks={marks} />
      <Chart title={tr('Velocidade')} time={unit} unit={fast ? 'km/s' : 'm/s'} digits={fast ? 2 : 0} zero height={150} series={set.v} marks={marks} />
      <Chart title={Number.isFinite(rise) ? tr('Aceleração na subida') : tr('Aceleração')} time={unit} unit="g" digits={1} zero height={130} span={2} series={set.g} marks={marks} />
      {set.path && <Chart title={tr('Altura pela distância da rampa')} unit="km" time="km" zero height={130} series={set.path} />}
      {balloon && !set.alt.length && <p className="hint">{tr('Defina o local de lançamento para calcular o voo.')}</p>}
    </div>
  )
}

// ---------- coluna do lado ----------

function Criteria({ l }: { l: LaunchMsg }) {
  const bad = l.criteria.filter((c) => !c.ok)
  const now = (f: number) => l.phase === 'idle' ? false : l.left <= f
  return (
    <section className="card">
      <h3>{tr('Critérios')} <span className={`tag ${!bad.length ? 'go' : bad.some((c) => now(c.from)) ? 'no' : ''}`}>{bad.length ? tr('{n} pendentes', { n: bad.length }) : 'GO'}</span></h3>
      {l.criteria.map((c) => (
        <div key={c.id} className={`crow ${c.ok ? 'go' : now(c.from) ? 'no' : 'wait'}`}>
          <i aria-hidden="true">{c.ok ? '✓' : '✕'}</i>
          <span>{criterionName(c.id)}{!c.ok && c.from < 1e6 && l.phase !== 'hold' && <small>{tr('exigido a partir de {t}', { t: fmtCount(c.from) })}</small>}</span>
          <b>{c.value === null ? (c.ok ? 'ok' : tr('não')) : `${num(c.value, c.id === 'wind' || c.id === 'gust' || c.id === 'tilt' ? 1 : 0)} / ${num(c.limit ?? 0, 0)}`}</b>
        </div>
      ))}
    </section>
  )
}

function Sequence({ steps, t }: { steps: Step[]; t: Telemetry | null }) {
  const ev = station.events
  if (!steps.length && !ev.length) return null
  // O que houve, com o que o plano não previa, e o que falta.
  const past = ev.filter((e) => e.t !== null || e.code === 'Armed')
  const over = t?.state === 'Landed' || falling(t, false) || ev.some((e) => e.code === 'Separation')
  const next = over ? [] : steps.filter((x) => x.at === null && (x.plan ?? 0) >= (t?.t_flight ?? 0) - 20)
  const q = steps.find((x) => x.code === 'MaxQ' && x.at !== null)
  const rows = [...past.map((e) => ({ t: e.t, name: eventName(e.code, e.body), alt: e.alt, done: true })), ...(q ? [{ t: q.at, name: eventName('MaxQ'), alt: q.alt ?? 0, done: true }] : [])].sort((a, b) => (a.t ?? -1e9) - (b.t ?? -1e9))
  return (
    <section className="card seq">
      <h3>{tr('Sequência')}{next[0] && t?.t_flight != null && next[0].plan !== null && next[0].plan > t.t_flight && <span className="tag">{tr('{e} em {t}', { e: eventName(next[0].code), t: fmtDuration(next[0].plan - t.t_flight) })}</span>}</h3>
      {rows.map((e, i) => <div key={i} className="tl"><i className="done" /><span>{e.name}</span><b>{e.t === null ? '' : tPlus(Math.max(0, e.t))}</b><b>{e.t === null ? '' : fmtDist(e.alt)}</b></div>)}
      {next.map((x, i) => <div key={`f${i}`} className="tl fut"><i /><span>{eventName(x.code)}</span><b>{stepTime(x)}</b><b>{x.alt === null ? '' : fmtDist(x.alt)}</b></div>)}
    </section>
  )
}

/** A órbita que o lançador já tem se desligar agora, ao lado da que ele quer. */
function OrbitNow({ t, free }: { t: Telemetry; free: boolean }) {
  const c = station.ascent?.climb
  const o = t.coast
  if (!o || o.pe === undefined) return null
  const inside = o.pe < 0
  return (
    <section className="card">
      <h3>{free ? tr('Órbita') : tr('Órbita, se desligar agora')} <span className={`tag ${o.pe > 120 ? 'go' : ''}`}>{o.pe > 120 ? tr('em órbita') : tr('ainda cai')}</span></h3>
      <table className="cmp"><thead><tr><th /><th>{tr('agora')}</th><th>{tr('alvo')}</th></tr></thead><tbody>
        <tr><td>{tr('Apogeu')}</td><td>{o.ap == null ? tr('foge da Terra') : `${num(o.ap, 0)} km`}</td><td>{c ? `${num(c.ap, 0)} km` : '—'}</td></tr>
        <tr><td>{tr('Perigeu')}</td><td>{inside ? tr('dentro da Terra') : `${num(o.pe, 0)} km`}</td><td>{c ? `${num(c.pe, 0)} km` : '—'}</td></tr>
        <tr><td>{tr('Inclinação')}</td><td>{num(o.inc ?? 0, 1)}°</td><td>{c ? `${num(c.inc, 1)}°` : '—'}</td></tr>
      </tbody></table>
    </section>
  )
}

const Lamp = ({ ok, hot, k, v }: { ok?: boolean; hot?: boolean; k: string; v: string }) => <div className={`lamp ${hot ? 'hot' : ok ? 'ok' : ''}`}><i /><span>{k}</span><b>{v}</b></div>

function Systems({ t, free, children }: { t: Telemetry | null; free?: boolean; children?: ReactNode }) {
  // Em órbita os sensores da subida descansam: não é defeito.
  const on = !!t?.known && !t.tracker && !free
  const works = (b?: boolean) => (free ? tr('sem uso em órbita') : !on ? '—' : b ? tr('funcionando') : tr('falhou'))
  return (
    <section className="card">
      <h3>{tr('Sistemas de bordo')} <span className="tag">{stateName(t?.state)}</span></h3>
      <div className="lamps">
        <Lamp k={tr('Sensores de movimento')} ok={on && t.imu} hot={on && !t.imu} v={works(t?.imu)} />
        <Lamp k={tr('Barômetro')} ok={on && t.baro} hot={on && !t.baro} v={on && t.lockout ? tr('ignorado perto do som') : works(t?.baro)} />
        <Lamp k="GPS" ok={on && t.gps} v={!t?.known ? '—' : t.sats ? tr('{n} satélites', { n: t.sats }) : tr('sem posição')} />
        <Lamp k={tr('Gravação a bordo')} ok={on && t.logging} v={!on ? '—' : t.logging ? tr('gravando') : tr('parada')} />
      </div>
      <div className="vals">
        <Stat k={tr('Bateria')} v={opt(t?.batt, 1)} u="V" cls={t?.low_batt ? 'crit' : ''} /><Stat k={tr('Corrente')} v={opt(t?.current, 2)} u="A" />
        <Stat k={tr('Temperatura a bordo')} v={opt(t?.temp, 0)} u="°C" /><Stat k={tr('Pressão do ar lá fora')} v={t?.pressure != null ? num(t.pressure / 100, t.pressure < 10_000 ? 1 : 0) : '—'} u={t?.pressure != null ? 'hPa' : ''} />
        <Stat k={tr('Perda no rádio')} v={opt(t?.loss, 0)} u="%" cls={(t?.loss ?? 0) > 20 ? 'crit' : ''} /><Stat k={tr('Pacotes por segundo')} v={opt(t?.rate, 0)} />
        {t?.look && <><Stat k={tr('Antena: azimute e elevação')} v={`${num(t.look.az, 0)}° · ${num(t.look.el, 0)}°`} /><Stat k={tr('Distância da antena')} v={fmtDist(t.look.range)} /></>}
      </div>
      {children}
    </section>
  )
}

function ArmRow({ t, recovery }: { t: Telemetry | null; recovery: boolean }) {
  return (
    <>
      {recovery && <div className="lamps">
        <Lamp k={tr('Piloto')} ok={t?.deploy.drogue_ready} v={t?.deploy.drogue_ready ? tr('pronto') : '—'} />
        <Lamp k={tr('Principal')} ok={t?.deploy.main_ready} v={t?.deploy.main_ready ? tr('pronto') : '—'} />
      </div>}
      <div className="brow pad">
        <Confirm className="btn danger" ask={t?.armed ? tr('Desarmar mesmo?') : tr('Armar mesmo?')} disabled={!station.canCommand || !!t?.t_flight} onConfirm={() => station.uplink(t?.armed ? 'Disarm' : 'Arm')}>{t?.armed ? tr('Desarmar') : tr('Armar')}</Confirm>
        <button className="btn" disabled={!station.canCommand} onClick={() => station.uplink('Buzzer', t?.buzzer ? 0 : 1)}>{t?.buzzer ? tr('Calar o apito') : tr('Apitar')}</button>
        <button className="btn" disabled={!station.canCommand || t?.armed} onClick={() => station.uplink('Zero')}>{tr('Zerar altitude')}</button>
      </div>
    </>
  )
}

// ---------- preparação ----------

function Checklist({ l, s }: { l: LaunchMsg; s: StationMsg }) {
  const allDone = l.done.every(Boolean) && l.done.length > 0
  return (
    <section className="card">
      <h3>{tr('Lista de verificação')} <span className={`tag ${allDone ? 'go' : ''}`}>{l.done.filter(Boolean).length} / {l.done.length}</span></h3>
      {s.launch.checklist.map((c, i) => (
        <label key={i} className="ck"><input type="checkbox" checked={!!l.done[i]} disabled={station.hello?.replay} onChange={(e) => station.send({ cmd: 'check', index: i, done: e.target.checked })} /><span>{c}</span></label>
      ))}
      {!s.launch.checklist.length && <p className="hint">{tr('Lista vazia. Monte a sua em Configurar, Contagem.')}</p>}
    </section>
  )
}

function Votes({ l, s }: { l: LaunchMsg; s: StationMsg }) {
  if (!s.launch.polls.length) return null
  const go = s.launch.polls.filter((p) => l.votes[p] === true).length
  return (
    <section className="card">
      <h3>{tr('Votação')} <span className={`tag ${go === s.launch.polls.length ? 'go' : ''}`}>{go} / {s.launch.polls.length}</span></h3>
      {s.launch.polls.map((p) => {
        const v = l.votes[p]
        return (
          <div key={p} className="vote"><span>{p}</span>
            <button className={`btn ${v === true ? 'go' : ''}`} aria-pressed={v === true} onClick={() => station.send({ cmd: 'vote', who: p, go: v === true ? null : true })}>GO</button>
            <button className={`btn ${v === false ? 'danger' : ''}`} aria-pressed={v === false} onClick={() => station.send({ cmd: 'vote', who: p, go: v === false ? null : false })}>NO-GO</button>
          </div>
        )
      })}
    </section>
  )
}
function PadBox() {
  const p = station.telem?.pad
  const on = !!p?.connected
  return (
    <section className="card">
      <h3>{tr('Caixa de ignição')} <span className={`tag ${on ? (p.armed ? 'no' : 'go') : ''}`}>{!on ? tr('sem sinal') : p.armed ? tr('ARMADA') : tr('segura')}</span></h3>
      <div className="lamps">
        <Lamp k={tr('Chave física')} ok={on && p.key} v={!on ? '—' : p.key ? tr('ligada') : tr('desligada')} />
        <Lamp k={tr('Ignitor')} ok={on && p.continuity} v={!on ? '—' : p.continuity ? tr('contínuo') : p.fired ? tr('queimado') : tr('aberto')} />
        <Lamp k={tr('Sirene')} hot={on && p.siren} v={!on ? '—' : p.siren ? tr('tocando') : tr('quieta')} />
        <Lamp k={tr('Bateria')} ok={on && p.batt > 11} v={on ? `${num(p.batt, 1)} V` : '—'} />
      </div>
      <div className="brow pad">
        <button className="btn" disabled={!station.canCommand || !on} onClick={() => station.uplink('PadSiren', p?.siren ? 0 : 1)}>{tr('Testar sirene')}</button>
        <button className="btn danger" disabled={!station.canCommand || !on} onClick={() => { station.send({ cmd: 'count_hold' }); station.uplink('PadDisarm') }}>{tr('Desarmar a caixa')}</button>
      </div>
    </section>
  )
}

/** Quando o plano da órbita serve à missão. */
function Window() {
  const a = station.ascent, c = a?.climb
  const now = station.telem?.t ?? Date.now()
  const pad = station.sim?.mission?.status === 'pad'
  return (
    <section className="card">
      <h3>{tr('Hora de lançar')} {c && <span className={`tag ${c.ok ? 'go' : 'no'}`}>{c.ok ? tr('chega à órbita') : tr('não chega')}</span>}</h3>
      {a?.window && c ? <>
        <div className="vals">
          <Stat k={tr('Melhor hora')} v={dateTime(a.window)} cls="when" /><Stat k={tr('Falta')} v={a.window > now ? until(a.window - now) : '—'} />
          <Stat k={tr('Órbita')} v={`${num(c.pe, 0)} × ${num(c.ap, 0)}`} u="km" /><Stat k={tr('Folga no segundo estágio')} v={num(c.left_dv, 0)} u="m/s" />
        </div>
        {pad && <p className="hint">{tr('No simulador, o relógio vai para essa hora quando o motor acende: pode contar sem pressa.')}</p>}
      </> : <p className="hint">{tr('Calculando…')}</p>}
    </section>
  )
}

function Weather({ launcher }: { launcher: boolean }) {
  const p = station.telem?.pad
  const s = station.station!
  const measured = p?.connected && p.wind !== null
  const g = s.wind[0]
  const wind = measured ? p.wind : g?.speed, from = measured ? p.wind_dir : g?.from
  const pl = station.plan
  return (
    <section className="card">
      <h3>{launcher ? tr('Vento') : tr('Vento e pouso')} <span className="tag">{measured ? tr('medido na rampa') : g ? tr('informado') : tr('sem dados')}</span></h3>
      <div className="vals">
        <Stat k={tr('Vento')} v={opt(wind, 1)} u={wind === undefined ? '' : `m/s ${tr('de')} ${cardinal(from ?? 0)}`} />
        <Stat k={tr('Rajada')} v={opt(measured ? p.gust : null, 1)} u="m/s" />
        <Stat k={tr('Temperatura')} v={opt(measured ? p.temp : null, 1)} u="°C" />
        <Stat k={tr('Umidade')} v={measured ? p.humidity : '—'} u="%" />
        {!launcher && <><Stat k={tr('Apogeu previsto')} v={pl ? fmtDist(pl.apogee) : '—'} />
          <Stat k={tr('95% dos pousos até')} v={pl ? fmtDist(pl.landing_dist + pl.r95) : '—'} /></>}
      </div>
    </section>
  )
}

function Environment({ t }: { t: Telemetry }) {
  const e = t.env!
  return (
    <section className="card">
      <h3>{tr('Ar lá fora')}</h3>
      <div className="vals">
        <Stat k={tr('Temperatura externa')} v={opt(e.temp, 1)} u="°C" /><Stat k={tr('Umidade')} v={opt(e.humidity, 0)} u="%" />
        <Stat k={tr('Índice UV')} v={opt(e.uv, 1)} /><Stat k={tr('Radiação')} v={opt(e.radiation, 2)} u="µSv/h" />
      </div>
    </section>
  )
}
