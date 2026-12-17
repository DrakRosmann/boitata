// Subida prevista do lançador: hora de lançar, curva, acontecimentos e onde cai cada parte.

import { dateTime, fmtDuration } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { eventName } from '../lib/labels'
import { station, useChannels } from '../lib/store'
import { Chart } from './Chart'
import { Stat } from './Fields'
import { Icon } from './Icons'

const DROP: Record<string, () => string> = { stage: () => tr('Queda do primeiro estágio'), fairing: () => tr('Queda da coifa') }
export const dropName = (k: string) => DROP[k]?.() ?? k

export function AscentPanel() {
  useChannels('ascent', 'station')
  const a = station.ascent
  const s = station.station!
  const c = a?.climb
  if (!a || !c) return <aside className="rp plan"><div className="rp-h static">{tr('Subida prevista')}</div><div className="db"><p className="hint">{s.site ? tr('Calculando…') : tr('Defina o local de lançamento para calcular o voo.')}</p></div></aside>
  const marks = c.marks.map((m) => ({ x: m.t, label: eventName(m.code) }))
  const pts = [s.site!, ...c.points.map((p) => ({ lat: p[3], lon: p[4] })), ...c.drops.map((d) => ({ lat: d[1], lon: d[2] }))]
  return (
    <aside className="rp plan">
      <div className="rp-h static">{tr('Subida prevista')}<span className="sp" /><button className="btn" onClick={() => station.mapApi?.fit(pts)}><Icon.fit />{tr('Ver no mapa')}</button></div>
      <div className="rp-b">
        {!c.ok && <div className="pw crit"><b aria-hidden="true">✕</b><span>{tr('O lançador não chega à órbita pedida com esta nave. Use um lançador maior, uma órbita mais baixa ou menos massa.')}</span></div>}
        {c.ok && c.left_dv < 150 && <div className="pw warn"><b aria-hidden="true">!</b><span>{tr('Chega com pouca folga: um motor a menos e a missão se perde.')}</span></div>}
        <div className="vals">
          <Stat k={tr('Hora de lançar')} v={dateTime(a.window!)} cls="when" /><Stat k={tr('Em órbita em')} v={c.ok ? fmtDuration(c.marks.at(-1)?.t ?? 0) : '—'} />
          <Stat k={tr('Órbita')} v={c.ok ? `${num(c.pe, 0)} × ${num(c.ap, 0)}` : '—'} u="km" /><Stat k={tr('Inclinação da órbita')} v={num(c.inc, 1)} u="°" />
          <Stat k={tr('Massa na rampa')} v={num(c.mass / 1000, 0)} u="t" /><Stat k={tr('Nave')} v={a.payload! >= 1000 ? num(a.payload! / 1000, 1) : num(a.payload!, 0)} u={a.payload! >= 1000 ? 't' : 'kg'} />
          <Stat k={tr('Empuxo/peso')} v={num(c.thrust_weight, 2)} /><Stat k={tr('Aceleração máxima')} v={num(c.max_g, 1)} u="g" />
          <Stat k={tr('Pressão máxima')} v={num(c.max_q / 1000, 0)} u="kPa" /><Stat k={tr('Folga no segundo estágio')} v={num(c.left_dv, 0)} u="m/s" cls={c.left_dv < 150 ? 'crit' : ''} />
        </div>
        <Chart title={tr('Altura')} unit="km" zero height={150} series={[{ name: tr('previsto'), slot: 1, pts: c.points.map((p) => [p[0], p[1]]) }]} marks={marks} />
        <Chart title={tr('Velocidade')} unit="km/s" zero digits={1} height={120} series={[{ name: tr('previsto'), slot: 1, pts: c.points.map((p) => [p[0], p[2]]) }]} marks={marks} />
        <div className="db tight">{c.marks.map((m, i) => <div key={i} className="tl"><i className="done" /><span>{eventName(m.code)}</span><b>T+{fmtDuration(m.t)}</b><b>{num(m.alt, 0)} km</b></div>)}</div>
        <div className="db"><p className="hint">{tr('A hora é a primeira em que o plano da órbita serve à missão. O lançador não para no meio da subida; longe do equador, chegar à órbita geoestacionária custa mais à nave.')}</p></div>
      </div>
    </aside>
  )
}
