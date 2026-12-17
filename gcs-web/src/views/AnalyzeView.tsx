// Analisar: gráficos do voo atual (ou da reprodução), exportação e diário.

import { useState } from 'react'
import { Chart } from '../components/Chart'
import { Confirm, Stat } from '../components/Fields'
import { Icon } from '../components/Icons'
import { download, toCsv, toKml } from '../lib/export'
import { dateTime, fmtDist, fmtDuration, tPlus, until } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { eventName } from '../lib/labels'
import { station, useChannels } from '../lib/store'
import { liftoffAt } from './FlyView'

export function AnalyzeView() {
  useChannels('ui')
  const [pg, setPg] = useState<'flight' | 'log' | 'onboard'>('flight')
  return (
    <div className="page">
      <nav className="pnav"><div className="ph">{tr('Analisar')}</div>
        <button className={pg === 'flight' ? 'on' : ''} onClick={() => setPg('flight')}>{tr('Este voo')}</button>
        <button className={pg === 'log' ? 'on' : ''} onClick={() => setPg('log')}>{tr('Diário de voos')}</button>
        <button className={pg === 'onboard' ? 'on' : ''} onClick={() => setPg('onboard')}>{tr('Gravação de bordo')}</button>
      </nav>
      <div className="pbody">{pg === 'flight' ? <ThisFlight /> : pg === 'log' ? <Logbook /> : <Onboard />}</div>
    </div>
  )
}

function ThisFlight() {
  useChannels('events', 'track', 'plan')
  const [all, setAll] = useState(false)
  const [table, setTable] = useState(false)
  const t0 = liftoffAt()
  const land = station.events.findLast((e) => e.code === 'Landed')
  const base = t0 ?? 0
  const from = all || t0 === null ? -Infinity : t0 - 3
  const to = all || !land ? Infinity : land.t_ms / 1000 + 5
  const s = station.samples.filter((x) => x.t >= from && x.t <= to)
  // Uma viagem de dias não se lê em segundos.
  const long = (s.at(-1)?.t ?? 0) - (s[0]?.t ?? 0)
  const [k, time] = long > 172_800 ? [86_400, 'd'] : long > 14_400 ? [3600, 'h'] : [1, 's']
  const marks = station.events.map((e) => ({ x: (e.t_ms / 1000 - base) / k, label: eventName(e.code, e.body) }))
  const pick = (f: (x: (typeof s)[number]) => number) => s.map((x) => [(x.t - base) / k, f(x)] as [number, number])
  const name = `${station.station?.profile.name ?? 'voo'}-${new Date().toISOString().slice(0, 16).replaceAll(':', '')}`.replaceAll(/[^\w.-]+/g, '_')
  const t = station.telem
  const pl = station.plan
  const craft = t?.kind === 'launcher' || t?.kind === 'spacecraft'
  const charts = [
    craft ? { title: tr('Altura'), unit: 'km', f: (x: (typeof s)[number]) => x.alt / 1000, d: 0, zero: true } : { title: tr('Altura'), unit: 'm', f: (x: (typeof s)[number]) => x.alt, d: 0, zero: true, plan: true },
    { title: tr('Velocidade vertical'), unit: 'm/s', f: (x: (typeof s)[number]) => x.vz, d: 1 },
    { title: tr('Aceleração medida'), unit: 'g', f: (x: (typeof s)[number]) => x.g, d: 1, zero: true },
    { title: tr('Inclinação'), unit: '°', f: (x: (typeof s)[number]) => x.tilt, d: 0, zero: true },
    { title: tr('Bateria'), unit: 'V', f: (x: (typeof s)[number]) => x.batt, d: 2, span: 1 },
    { title: tr('Pacotes perdidos'), unit: '%', f: (x: (typeof s)[number]) => x.loss, d: 0, zero: true, span: 10 },
  ]
  return (
    <>
      <h2>{tr('Este voo')}</h2>
      <p className="desc">{t0 === null ? tr('Ainda não houve decolagem. Os gráficos mostram o que chegou desde que esta tela abriu.') : tr('Tempo desde a decolagem. As linhas verticais são os eventos.')}</p>
      <div className="brow">
        <button className="btn" disabled={!s.length} onClick={() => download(`${name}.csv`, toCsv(s.map((x) => ({ ...x, t: x.t - base }))), 'text/csv')}><Icon.download />CSV</button>
        <button className="btn" disabled={station.track.length < 2} onClick={() => download(`${name}.kml`, toKml(station.station?.profile.name ?? 'Boitatá', station.track, station.events, station.station?.site?.elev ?? 0, eventName), 'application/vnd.google-earth.kml+xml')}><Icon.download />KML (Google Earth)</button>
        <button className={`btn ${table ? 'on' : ''}`} onClick={() => setTable(!table)}>{tr('Ver em tabela')}</button>
        {t0 !== null && <label className="tog"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} />{tr('Incluir o tempo na rampa')}</label>}
      </div>
      {t0 !== null && (
        <div className="sumgrid">
          {!craft && <><div className="scard"><h4>{tr('Apogeu')}</h4><b>{fmtDist(t?.max_alt ?? 0)}</b>{pl && <small>{tr('previsto {a}', { a: fmtDist(pl.apogee) })}</small>}</div>
          <div className="scard"><h4>{tr('Velocidade máxima')}</h4><b>{num(t?.max_v ?? 0, 0)}<small>m/s</small></b>{pl && pl.max_v > 0 && <small>{tr('previsto {a}', { a: `${num(pl.max_v, 0)} m/s` })}</small>}</div></>}
          <div className="scard"><h4>{tr('Aceleração máxima')}</h4><b>{num(t?.max_g ?? 0, 1)}<small>g</small></b>{!craft && <small>{tr('inclui o tranco do paraquedas')}</small>}</div>
          <div className="scard"><h4>{tr('Duração')}</h4><b>{t?.t_flight != null ? until(t.t_flight * 1000) : '—'}</b>{pl && <small>{tr('previsto {a}', { a: fmtDuration(pl.flight_s) })}</small>}</div>
        </div>
      )}
      {table ? (
        <div className="tblw"><table className="mav"><thead><tr><th>s</th>{charts.map((c) => <th key={c.title}>{c.title}, {c.unit}</th>)}</tr></thead><tbody>
          {s.filter((_, i) => i % Math.max(1, Math.ceil(s.length / 300)) === 0).map((x) => <tr key={x.t}><td>{num(x.t - base, 1)}</td>{charts.map((c) => <td key={c.title}>{num(c.f(x), c.d)}</td>)}</tr>)}
        </tbody></table></div>
      ) : (
        <div className="charts">
          {charts.map((c) => {
            const real = { name: tr('medido'), slot: 1 as const, pts: pick(c.f) }
            const plan = c.plan && t0 !== null && pl ? [{ name: tr('previsto'), slot: 2 as const, pts: pl.track.map((p) => [p.t / k, p.alt] as [number, number]) }] : []
            return <Chart time={time} key={c.title} title={c.title} unit={c.unit} digits={c.d} zero={c.zero} span={c.span} series={[...plan, real]} marks={marks} />
          })}
        </div>
      )}
      {station.events.length > 0 && <div className="evlist">{station.events.map((e) => <div key={`${e.n}-${e.t_ms}`}><span className="t">{e.t === null ? '' : tPlus(e.t)}</span><span /><span>{eventName(e.code, e.body)} · {fmtDist(e.alt)} · {num(e.vz, 0)} m/s</span></div>)}</div>}
    </>
  )
}

function Logbook() {
  useChannels('flights')
  const f = [...station.flights].reverse()
  return (
    <>
      <h2>{tr('Diário de voos')}</h2>
      <p className="desc">{tr('Cada voo entra aqui sozinho quando pousa ou entra em órbita, ou depois de 10 min sem sinal. O arquivo .bvoo guarda tudo o que passou no rádio e pode ser reproduzido.')}</p>
      {!f.length && <p className="hint">{tr('Nenhum voo ainda.')}</p>}
      {f.map((x) => (
        <div key={x.n} className="card flight">
          <h3>{tr('Voo {n}', { n: x.n })} · {x.vehicle} · {dateTime(x.at)} <span className={`tag ${x.outcome === 'lost' ? 'no' : 'go'}`}>{x.outcome === 'landed' ? tr('pousou') : x.outcome === 'orbit' ? tr('em órbita') : x.outcome === 'arrived' ? tr('chegou ao destino') : x.kind === 'launcher' ? tr('perdida') : tr('sinal perdido')}</span></h3>
          <div className="vals four">
            {x.kind !== 'launcher' && <><Stat k={tr('Apogeu')} v={fmtDist(x.max_alt)} u={x.predicted_apogee ? tr('previsto {a}', { a: fmtDist(x.predicted_apogee) }) : ''} />
                            <Stat k={tr('Velocidade máxima')} v={num(x.max_v, 0)} u="m/s" /></>}
            <Stat k={tr('Duração')} v={until(x.duration_s * 1000)} />
            {x.kind === 'launcher' ? <Stat k={tr('Aceleração máxima')} v={num(x.max_g, 1)} u="g" /> : <Stat k={tr('Pousou a')} v={x.landing_dist !== null ? fmtDist(x.landing_dist) : '—'} />}
          </div>
          <textarea className="lines" rows={2} defaultValue={x.notes} placeholder={tr('Anotações do voo')} aria-label={tr('Anotações do voo')} onBlur={(e) => e.target.value !== x.notes && station.send({ cmd: 'flight_note', n: x.n, text: e.target.value })} />
          <div className="brow pad">{x.landing && <code>{x.landing[0].toFixed(6)}, {x.landing[1].toFixed(6)}</code>}{x.log_file && <code title={x.log_file}>{x.log_file.split(/[\\/]/).pop()}</code>}{x.onboard_file && <code title={x.onboard_file}>{tr('de bordo')}: {x.onboard_file.split(/[\\/]/).pop()}</code>}<span className="sp" /><Confirm ask={tr('Apagar mesmo?')} onConfirm={() => station.send({ cmd: 'flight_delete', n: x.n })}>{tr('Apagar do diário')}</Confirm></div>
        </div>
      ))}
    </>
  )
}

const kb = (b: number) => (b >= 1e6 ? `${num(b / 1e6, 1)} MB` : `${num(b / 1e3, 0)} kB`)

/** Voos na memória do veículo: baixa pelo rádio depois do pouso. */
function Onboard() {
  useChannels('onboard', 'telemetry')
  const o = station.onboard
  const on = station.canCommand
  const flying = station.telem?.kind !== 'spacecraft' && !['Ground', 'Landed'].includes(station.telem?.state ?? '')
  const d = o?.download
  return (
    <>
      <h2>{tr('Gravação de bordo')}</h2>
      <p className="desc">{tr('O computador de bordo grava o voo inteiro na memória dele, mesmo com o rádio fora. Depois do pouso, baixe por aqui: o arquivo entra no diário e pode ser reproduzido.')}</p>
      {!o || !o.total ? <p className="hint">{station.live ? tr('Este veículo não tem memória de voo ou ainda não respondeu.') : tr('Sem veículo conectado.')}</p> : (
        <div className="card flight">
          <h3>{tr('{u} de {t} ocupados', { u: kb(o.used), t: kb(o.total) })}</h3>
          <div className="meter"><i style={{ width: `${Math.min(100, (o.used / o.total) * 100)}%` }} /></div>
          {o.used > o.total * 0.7 && <p className="warnbox">{tr('Memória quase cheia: baixe os voos e apague antes do próximo.')}</p>}
          {!o.flights.length && <p className="hint">{tr('Nenhum voo gravado.')}</p>}
          {[...o.flights].reverse().map((f) => (
            <div key={f.n} className="avrow obrow"><span>{tr('Gravação {n}', { n: f.n })}</span><small>{kb(f.bytes)}</small><span className="sp" />
              {d?.n === f.n ? <><progress value={d.done} max={d.total} aria-label={tr('Baixando')} /><small>{num((d.done / Math.max(1, d.total)) * 100, 0)}%</small><button className="btn" onClick={() => station.send({ cmd: 'onboard_cancel' })}>{tr('Parar')}</button></>
                : <button className="btn" disabled={!on || !!d || flying} onClick={() => station.send({ cmd: 'onboard_fetch', n: f.n })}><Icon.download />{tr('Baixar')}</button>}
            </div>
          ))}
          <div className="brow pad"><span className="sp" /><Confirm className="btn danger" disabled={!on || !!d || flying || !o.flights.length} ask={tr('Apagar tudo da memória?')} onConfirm={() => station.send({ cmd: 'onboard_erase' })}>{tr('Apagar a memória do veículo')}</Confirm></div>
          {flying && <p className="hint">{tr('Só no chão e desarmado.')}</p>}
        </div>
      )}
    </>
  )
}
