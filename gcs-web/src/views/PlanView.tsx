// Planejar: local, veículo, motores, vento e o voo previsto com a dispersão do pouso.

import { useRef, useState } from 'react'
import { Chart } from '../components/Chart'
import { AscentPanel } from '../components/Ascent'
import { CraftFields } from '../components/CraftFields'
import { NumField, Stat, TextField } from '../components/Fields'
import { Icon } from '../components/Icons'
import { SiteFields } from '../components/SiteFields'
import { cardinal, dateTime, fmtDist, fmtDuration } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { eventName, presetName, WARNING } from '../lib/labels'
import { station, useChannels } from '../lib/store'
import type { Chute, Motor, Profile, Stage, WindLayer } from '../types'

const Section = ({ title, children, open = false }: { title: string; children: React.ReactNode; open?: boolean }) => (
  <details open={open}><summary>{title}<span className="ch"><Icon.chevron /></span></summary><div className="db">{children}</div></details>
)
const impulse = (m: Motor) => m.curve.reduce((a, p, i) => a + ((p[0] - (i ? m.curve[i - 1][0] : 0)) * (p[1] + (i ? m.curve[i - 1][1] : 0))) / 2, 0)
/** Classe pela soma de impulso: A vai até 2,5 N·s e cada letra dobra. */
export const motorClass = (ns: number) => {
  if (!(ns > 0)) return '—'
  if (ns <= 1.25) return '½A'
  const i = Math.max(0, Math.ceil(Math.log2(ns / 2.5) - 1e-9))
  return i < 26 ? String.fromCharCode(65 + i) : 'AA+'
}

export function PlanView() {
  useChannels('station', 'plan', 'ui', 'conn', 'params')
  const s = station.station
  if (!s) return null
  const p = s.profile
  const set = (patch: Partial<Profile>) => { station.planning = true; station.config({ profile: { ...p, ...patch } }) }
  const rocket = (patch: Partial<Profile['rocket']>) => set({ rocket: { ...p.rocket, ...patch } })
  const chute = (title: string, c: Chute, on: (c: Chute) => void) => (
    <div className="grid2"><NumField label={`${title}, ${tr('diâmetro')}`} unit="m" min={0.05} max={50} value={c.diameter_m} onCommit={(diameter_m) => on({ ...c, diameter_m })} /><NumField label={tr('Coef. de arrasto')} min={0.1} max={4} value={c.cd} onCommit={(cd) => on({ ...c, cd })} /></div>
  )
  return (
    <>
      <aside className="lp">
        <div className="rp-h static">{tr('Preparar o voo')}</div>
        <div className="rp-b">
          <Section title={tr('Local e rampa')} open={!s.site}>
            <SiteFields />
            {p.kind === 'rocket' && (
              <div className="grid3">
                <NumField label={tr('Rampa')} unit="m" min={0.1} max={100} value={s.rail.length_m} onCommit={(length_m) => station.config({ rail: { ...s.rail, length_m } })} />
                <NumField label={tr('Inclinação')} unit="°" min={0} max={45} value={s.rail.tilt} onCommit={(tilt) => station.config({ rail: { ...s.rail, tilt } })} />
                <NumField label={tr('Para o rumo')} unit="°" min={0} max={360} value={s.rail.azimuth} onCommit={(azimuth) => station.config({ rail: { ...s.rail, azimuth } })} />
              </div>
            )}
            {p.kind === 'rocket' && <label className="tog"><input type="checkbox" checked={s.launch.safe_ballistic} onChange={(e) => station.config({ launch: { ...s.launch, safe_ballistic: e.target.checked } })} />{tr('A área vale também para a queda sem paraquedas')}</label>}
            <NumField label={tr('Raio da área de segurança (0 = não conferir)')} unit="m" min={0} max={1e6} value={s.launch.safe_radius} onCommit={(safe_radius) => station.config({ launch: { ...s.launch, safe_radius } })} />
          </Section>
          <Section title={tr('Veículo')} open>
            <label className="nf"><span>{tr('Começar de um modelo pronto')}</span>
              <select value="" onChange={(e) => { const x = station.hello?.presets.find((q) => q.id === e.target.value); if (x) station.config({ profile: x.profile }) }}>
                <option value="">{tr('escolher…')}</option>
                {station.hello?.presets.map((q) => <option key={q.id} value={q.id}>{presetName(q.id)}</option>)}
              </select>
            </label>
            <TextField label={tr('Nome')} value={p.name} onCommit={(name) => set({ name })} />
            <label className="nf"><span>{tr('Tipo')}</span>
              <select value={p.kind} onChange={(e) => set({ kind: e.target.value as Profile['kind'] })}><option value="rocket">{tr('Foguete')}</option><option value="probe">{tr('Sonda em balão')}</option><option value="spacecraft">{tr('Nave espacial')}</option></select>
            </label>
            {p.kind === 'spacecraft' && <CraftFields sp={p.space} onChange={(space) => set({ space })} />}
            {p.kind === 'probe' && (
              <>
                <div className="grid3">
                  <NumField label={tr('Carga')} unit="kg" min={0.01} max={1000} value={p.balloon.payload_kg} onCommit={(payload_kg) => set({ balloon: { ...p.balloon, payload_kg } })} />
                  <NumField label={tr('Subida')} unit="m/s" min={0.5} max={15} value={p.balloon.ascent_rate} onCommit={(ascent_rate) => set({ balloon: { ...p.balloon, ascent_rate } })} />
                  <NumField label={tr('Estouro')} unit="m" min={100} max={45000} value={p.balloon.burst_alt} onCommit={(burst_alt) => set({ balloon: { ...p.balloon, burst_alt } })} />
                </div>
                {chute(tr('Paraquedas'), p.balloon.chute, (c) => set({ balloon: { ...p.balloon, chute: c } }))}
              </>
            )}
            {p.kind === 'rocket' && (
              <>
                {p.rocket.stages.map((st, i) => <StageFields key={i} n={i} st={st} many={p.rocket.stages.length > 1} onChange={(x) => rocket({ stages: p.rocket.stages.map((o, j) => (j === i ? x : o)) })} onRemove={() => rocket({ stages: p.rocket.stages.filter((_, j) => j !== i) })} />)}
                {p.rocket.stages.length < 4 && <button className="btn" onClick={() => rocket({ stages: [...p.rocket.stages, { ...p.rocket.stages[p.rocket.stages.length - 1], delay_s: 2 }] })}><Icon.plus />{tr('Mais um estágio')}</button>}
                <NumField label={tr('Carga útil (desce com o último estágio)')} unit="kg" min={0} max={10000} value={p.rocket.payload_kg} onCommit={(payload_kg) => rocket({ payload_kg })} />
              </>
            )}
          </Section>
          {p.kind === 'rocket' && (
            <Section title={tr('Recuperação')}>
              {chute(tr('Piloto'), p.rocket.drogue, (drogue) => rocket({ drogue }))}
              {chute(tr('Principal'), p.rocket.main, (main) => rocket({ main }))}
              <div className="grid3">
                <NumField label={tr('Principal a')} unit="m" min={0} max={5000} value={p.recovery.main_alt} onCommit={(main_alt) => set({ recovery: { ...p.recovery, main_alt } })} />
                <NumField label={tr('Espera do piloto')} unit="s" min={0} max={30} value={p.recovery.drogue_delay} onCommit={(drogue_delay) => set({ recovery: { ...p.recovery, drogue_delay } })} />
                <NumField label={tr('Piloto abaixo de')} hint={tr('0 = no apogeu')} unit="m" min={0} max={30000} value={p.recovery.drogue_alt} onCommit={(drogue_alt) => set({ recovery: { ...p.recovery, drogue_alt } })} />
              </div>
              <p className="hint">{tr('Estes valores só entram no voo depois de enviados ao computador de bordo.')}</p>
              <PushProfile />
            </Section>
          )}
          {p.kind !== 'spacecraft' && <Section title={tr('Vento')} open={!s.wind.length}><Wind /></Section>}
          {p.kind === 'rocket' && <Section title={tr('Motores')}><Motors /></Section>}
        </div>
      </aside>
      {p.kind !== 'spacecraft' ? <Result /> : p.space.launcher && <AscentPanel />}
    </>
  )
}

function StageFields({ n, st, many, onChange, onRemove }: { n: number; st: Stage; many: boolean; onChange: (s: Stage) => void; onRemove: () => void }) {
  const all = [...(station.station?.motors ?? []), ...(station.hello?.motors ?? [])]
  const known = all.some((m) => m.name === st.motor.name)
  return (
    <div className="stagebox">
      {many && <div className="sub">{tr('Estágio {n}', { n: n + 1 })}<button className="ib" aria-label={tr('Remover estágio')} onClick={onRemove}>✕</button></div>}
      <label className="nf"><span>{tr('Motor')}</span>
        <select value={st.motor.name} onChange={(e) => { const m = all.find((x) => x.name === e.target.value); if (m) onChange({ ...st, motor: m }) }}>
          {!known && <option value={st.motor.name}>{st.motor.name}</option>}
          {all.map((m, i) => <option key={i} value={m.name}>{m.name} · {num(impulse(m), 0)} N·s ({motorClass(impulse(m))})</option>)}
        </select>
      </label>
      <div className="grid3">
        <NumField label={tr('Sem o motor')} unit="kg" min={0.001} max={100000} value={st.dry_kg} onCommit={(dry_kg) => onChange({ ...st, dry_kg })} />
        <NumField label={tr('Diâmetro')} unit="m" min={0.005} max={10} value={st.diameter_m} onCommit={(diameter_m) => onChange({ ...st, diameter_m })} />
        <NumField label={tr('Coef. de arrasto')} min={0.05} max={3} value={st.cd} onCommit={(cd) => onChange({ ...st, cd })} />
      </div>
      {n > 0 && <NumField label={tr('Espera antes de acender')} unit="s" min={0} max={300} value={st.delay_s} onCommit={(delay_s) => onChange({ ...st, delay_s })} />}
    </div>
  )
}

export function PushProfile() {
  useChannels('telemetry')
  const t = station.telem
  return <button className="btn on" disabled={!station.canCommand || t?.tracker || t?.armed} onClick={() => station.send({ cmd: 'push_profile' })}><Icon.upload />{tr('Enviar o perfil ao computador de bordo')}</button>
}

function Wind() {
  const s = station.station!
  const [h, setH] = useState(0)
  const set = (wind: WindLayer[]) => station.config({ wind: [...wind].sort((a, b) => a.alt - b.alt) })
  const edit = (i: number, patch: Partial<WindLayer>) => set(s.wind.map((w, j) => (j === i ? { ...w, ...patch } : w)))
  return (
    <>
      <div className="brow">
        <select className="sel" value={h} onChange={(e) => setH(+e.target.value)} aria-label={tr('Hora da previsão')}>{[0, 1, 2, 3, 6, 12, 24, 48].map((x) => <option key={x} value={x}>{x ? tr('daqui a {h} h', { h: x }) : tr('agora')}</option>)}</select>
        <button className="btn on" disabled={!s.site} onClick={() => station.send({ cmd: 'wind_fetch', hours: h })}><Icon.download />{tr('Buscar previsão')}</button>
      </div>
      {s.wind_source === 'open-meteo' && s.wind_time > 0 && <p className="hint">{tr('Previsão do Open-Meteo para {t}.', { t: dateTime(s.wind_time) })}</p>}
      {s.wind.length > 0 && (
        <table className="wt"><thead><tr><th>{tr('Altura, m')}</th><th>m/s</th><th>{tr('Vem de')}</th><th /></tr></thead><tbody>
          {s.wind.map((w, i) => (
            <tr key={i}>
              <td><NumField label="" value={+w.alt.toFixed(0)} min={0} max={50000} onCommit={(alt) => edit(i, { alt })} /></td>
              <td><NumField label="" value={+w.speed.toFixed(1)} min={0} max={150} onCommit={(speed) => edit(i, { speed })} /></td>
              <td><NumField label="" value={+w.from.toFixed(0)} min={0} max={360} unit={cardinal(w.from)} onCommit={(from) => edit(i, { from })} /></td>
              <td><button className="ib" aria-label={tr('Remover camada')} onClick={() => set(s.wind.filter((_, j) => j !== i))}>✕</button></td>
            </tr>
          ))}
        </tbody></table>
      )}
      <button className="btn" onClick={() => set([...s.wind, { alt: s.wind.length ? Math.round(s.wind[s.wind.length - 1].alt * 2) : 10, speed: s.wind.at(-1)?.speed ?? 3, from: s.wind.at(-1)?.from ?? 90 }])}><Icon.plus />{tr('Mais uma camada')}</button>
    </>
  )
}

function Motors() {
  const file = useRef<HTMLInputElement>(null)
  const s = station.station!
  return (
    <>
      <p className="hint">{tr('Os motores que vêm com o programa são genéricos. Para o seu voo, importe o arquivo .eng do fabricante (o ThrustCurve.org tem quase todos).')}</p>
      <input ref={file} type="file" accept=".eng,text/plain" multiple hidden onChange={async (e) => {
        for (const f of e.target.files ?? []) station.send({ cmd: 'motors_import', text: await f.text() })
        e.target.value = ''
      }} />
      <button className="btn" onClick={() => file.current?.click()}><Icon.upload />{tr('Importar .eng')}</button>
      {s.motors.map((m) => <div key={m.name} className="kv"><span>{m.name}</span><b>{num(impulse(m), 0)} N·s · {motorClass(impulse(m))}<button className="ib" aria-label={tr('Remover motor')} onClick={() => station.send({ cmd: 'motor_delete', name: m.name })}>✕</button></b></div>)}
    </>
  )
}

function Result() {
  const p = station.plan
  const s = station.station!
  const rocket = s.profile.kind === 'rocket'
  if (!p) return <aside className="rp plan"><div className="rp-h static">{tr('Voo previsto')}</div><div className="db"><p className="hint">{station.planError || (s.site ? tr('Calculando…') : tr('Defina o local de lançamento para calcular o voo.'))}</p></div></aside>
  const pts = [s.site!, ...p.points.map(([lat, lon]) => ({ lat, lon })), { lat: p.landing[0], lon: p.landing[1] }, ...(p.ballistic?.points.map(([lat, lon]) => ({ lat, lon })) ?? [])]
  return (
    <aside className="rp plan">
      <div className="rp-h static">{tr('Voo previsto')}<span className="sp" /><button className="btn" onClick={() => station.mapApi?.fit(pts)}><Icon.fit />{tr('Ver no mapa')}</button></div>
      <div className="rp-b">
        {p.warnings.map((w) => <div key={w.id} className={`pw ${w.level}`}><b aria-hidden="true">{w.level === 'crit' ? '✕' : '!'}</b><span>{tr(WARNING[w.id] ?? w.id, { v: num(w.value, 1), l: num(w.limit, w.limit % 1 ? 1 : 0) })}</span></div>)}
        <div className="vals">
          <Stat k={tr('Apogeu')} v={fmtDist(p.apogee)} /><Stat k={tr('Duração')} v={fmtDuration(p.flight_s)} />
          {rocket && <><Stat k={tr('Velocidade máxima')} v={num(p.max_v, 0)} u={`m/s · M ${num(p.max_mach, 2)}`} /><Stat k={tr('Aceleração máxima')} v={num(p.max_g, 1)} u="g" />
            <Stat k={tr('Saída da rampa')} v={num(p.rail_speed, 1)} u="m/s" /><Stat k={tr('Empuxo/peso')} v={num(p.twr, 1)} />
            <Stat k={tr('Massa na rampa')} v={num(p.mass, p.mass < 10 ? 2 : 0)} u="kg" /><Stat k={tr('Impulso')} v={num(p.impulse, 0)} u={`N·s · ${p.motor_class}`} /></>}
          <Stat k={tr('Pouso a')} v={fmtDist(p.landing_dist)} u={cardinal(p.landing_bearing)} /><Stat k={tr('Velocidade no pouso')} v={num(p.touchdown_v, 1)} u="m/s" />
          <Stat k={tr('Metade dos pousos em')} v={fmtDist(p.r50)} /><Stat k={tr('95% dos pousos em')} v={fmtDist(p.r95)} />
        </div>
        {p.ballistic && <>
          <div className="rp-h static"><i className="xmark" aria-hidden="true">✕</i>{tr('Se nada abrir')}</div>
          <div className="vals">
            <Stat k={tr('Cai a')} v={fmtDist(p.ballistic.dist)} u={cardinal(p.ballistic.bearing)} /><Stat k={tr('Velocidade na queda')} v={num(p.ballistic.v, 0)} u="m/s" />
            <Stat k={tr('Energia do impacto')} v={p.ballistic.energy_kj >= 1000 ? num(p.ballistic.energy_kj / 1000, 1) : num(p.ballistic.energy_kj, p.ballistic.energy_kj < 10 ? 2 : 0)} u={p.ballistic.energy_kj >= 1000 ? 'MJ' : 'kJ'} /><Stat k={tr('95% das quedas em')} v={fmtDist(p.ballistic.r95)} />
            <Stat k={tr('Mais longe da rampa')} v={fmtDist(p.ballistic.max_range)} cls={s.launch.safe_radius > 0 && p.ballistic.max_range > s.launch.safe_radius ? 'crit' : ''} /><Stat k={tr('Duração')} v={fmtDuration(p.ballistic.flight_s)} />
          </div>
        </>}
        <Chart title={tr('Altura')} unit="m" zero height={150} series={[{ name: tr('previsto'), slot: 1, pts: p.track.map((q) => [q.t, q.alt]) }]} marks={p.events.map((e) => ({ x: e.t, label: eventName(e.code) }))} />
        {rocket && <Chart title={tr('Velocidade')} unit="m/s" zero height={120} series={[{ name: tr('previsto'), slot: 1, pts: p.track.map((q) => [q.t, q.v]) }]} marks={p.events.map((e) => ({ x: e.t, label: eventName(e.code) }))} />}
        <div className="db tight">{p.events.map((e) => <div key={e.code + e.t} className="tl"><i className="done" /><span>{eventName(e.code)}</span><b>T+{num(e.t, 1)}</b><b>{fmtDist(e.alt)}</b></div>)}</div>
        <div className="db"><p className="hint">{tr('{n} voos sorteados, com variação de motor, arrasto, vento e ângulo da rampa. O cálculo não confere a estabilidade do foguete: faça isso no OpenRocket.', { n: p.points.length })}</p>
          <button className="btn" onClick={() => station.send({ cmd: 'plan', runs: 1000 })}>{tr('Refazer com 1000 voos')}</button></div>
      </div>
    </aside>
  )
}
