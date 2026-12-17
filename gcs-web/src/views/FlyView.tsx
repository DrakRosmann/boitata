// Voo: números grandes, sequência do voo, recuperação e busca.

import { useEffect, useMemo, useState } from 'react'
import { Chart } from '../components/Chart'
import { Confirm, Stat } from '../components/Fields'
import { Icon } from '../components/Icons'
import { bearing, distance } from '../lib/geo'
import { cardinal, fmtDist, fmtDuration, opt, tPlus, until } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { BODY_NAME, eventName, stateName } from '../lib/labels'
import { fmtKm } from '../lib/units'
import { station, useChannels } from '../lib/store'

/** Início do voo no relógio de bordo, s. */
export const liftoffAt = () => {
  const e = station.events.findLast((x) => x.code === 'Liftoff')
  return e ? e.t_ms / 1000 : null
}

export function FlyView() {
  useChannels('telemetry', 'ui', 'events', 'plan', 'launch', 'ascent')
  const t = station.telem
  const s = station.station
  const [open, setOpen] = useState(true)
  const craft = t?.kind === 'spacecraft'
  const launcher = t?.kind === 'launcher'
  const c = launcher ? station.ascent?.climb : undefined
  // Solta em órbita: a altura e a velocidade são em relação ao astro que manda ali.
  const sat = launcher && t && ['Detumble', 'Safe', 'Nominal', 'Science', 'Downlink'].includes(t.state ?? '') ? t.sat : null
  const up = launcher && t.t_flight !== null && !sat
  useEffect(() => {
    if (!up || !station.ascent?.climb) return
    station.set('follow', false)
    station.mapApi?.fit(station.ascent.climb.points.map((p) => ({ lat: p[3], lon: p[4] })))
  }, [up])
  const flying = !craft && !launcher && !!t?.state && !['Boot', 'Ground', 'Armed', 'Landed'].includes(t.state)
  const fit = () => {
    const pts = [s?.site, t?.lat != null && t.lon != null ? { lat: t.lat, lon: t.lon } : null, t?.landing].filter((p) => !!p)
    if (c) pts.push(...c.points.map((p) => ({ lat: p[3], lon: p[4] })))
    station.set('follow', false)
    if (pts.length > 1) station.mapApi?.fit(pts)
    else if (pts[0]) station.mapApi?.flyTo(pts[0], 14)
  }
  return (
    <>
      <nav className="rail" aria-label={tr('Mapa')}>
        <div className="rg">
          <button className={`rb ${station.follow ? 'on' : ''}`} onClick={() => station.set('follow', !station.follow)}><Icon.target />{tr('Seguir')}</button>
          <button className="rb" onClick={fit}><Icon.fit />{tr('Tudo')}</button>
        </div>
        <div className="rg">
          <button className="rb" aria-label={tr('Aproximar')} onClick={() => station.mapApi?.zoomBy(1)}><Icon.plus /></button>
          <button className="rb" aria-label={tr('Afastar')} onClick={() => station.mapApi?.zoomBy(-1)}><Icon.minus /></button>
        </div>
      </nav>

      <div className="hud" role="group" aria-label={tr('Voo')}>
        {sat ? <>
          <div><span>{tr('Altura')}</span><b>{fmtKm(sat.height)}</b><small>{BODY_NAME[sat.body]}</small></div>
          <div><span>{tr('Velocidade')}</span><b>{num(sat.rel_speed, 2)} km/s</b><small /></div>
          <div className="mid"><span>{stateName(t?.state)}</span><b>{t?.t_flight != null ? `T+${until(t.t_flight * 1000)}` : '—'}</b><small>{s?.profile.name}</small></div>
        </> : <>
        <div><span>{tr('Altura')}</span><b>{t?.known ? fmtDist(t.alt) : '—'}</b><small>{craft ? '' : `${tr('máx.')} ${fmtDist(Math.max(t?.max_alt ?? 0, t?.alt ?? 0))}`}</small></div>
        <div><span>{tr('Vel. vertical')}</span><b>{t?.known ? `${num(t.vz, 0)} m/s` : '—'}</b><small>{craft ? '' : `${tr('máx.')} ${num(Math.max(t?.max_v ?? 0, t?.vz ?? 0), 0)} m/s`}</small></div>
        <div className="mid"><span>{stateName(t?.state)}</span><b>{t?.t_flight != null ? `T+${fmtDuration(t.t_flight)}` : station.launch && station.launch.phase !== 'idle' ? '…' : '—'}</b><small>{s?.profile.name}</small></div>
        <div><span>Mach</span><b>{opt(t?.mach, 2)}</b><small>{opt(t?.speed, 0)} m/s</small></div>
        <div><span>{tr('Aceleração')}</span><b>{opt(t?.g, 1)} g</b><small>{craft ? '' : `${tr('máx.')} ${num(Math.max(t?.max_g ?? 0, t?.g ?? 0), 1)} g`}</small></div>
        </>}
      </div>

      <aside className={`rp fly ${open ? '' : 'collapsed'}`}>
        <button className="rp-h" onClick={() => setOpen(!open)} aria-expanded={open}>{tr('Acompanhamento')}<span className="sp" /><Icon.chevronUp /></button>
        <div className="rp-b">
          {craft && <div className="db"><p className="hint">{tr('Uma nave em órbita se acompanha na tela Órbita.')}</p><button className="btn on" onClick={() => station.setView('orbit')}>{tr('Abrir Órbita')}</button></div>}
          {sat && <div className="db"><button className="btn on" onClick={() => station.setView('orbit')}><Icon.orbit />{tr('Ver no espaço')}</button></div>}
          {!craft && !sat && <Profile />}
          {!launcher && <Recovery />}
          {flying && !t!.tracker && <Emergency />}
          {!craft && <Timeline />}
          {t?.env && <div className="vals">
            <Stat k={tr('Temperatura externa')} v={opt(t.env.temp, 1)} u="°C" /><Stat k={tr('Umidade')} v={opt(t.env.humidity, 0)} u="%" />
            <Stat k={tr('Índice UV')} v={opt(t.env.uv, 1)} /><Stat k={tr('Radiação')} v={opt(t.env.radiation, 2)} u="µSv/h" />
          </div>}
          <div className="vals">
            <Stat k={tr('Bateria')} v={opt(t?.batt, 1)} u="V" cls={t?.low_batt ? 'crit' : ''} /><Stat k={tr('Perda no rádio')} v={opt(t?.loss, 0)} u="%" />
            <Stat k={tr('Inclinação')} v={opt(t?.tilt, 0)} u="°" /><Stat k={tr('Giro')} v={opt(t?.roll_rate, 0)} u="°/s" />
          </div>
        </div>
      </aside>
    </>
  )
}

/** Altura medida e prevista no mesmo eixo. */
function Profile() {
  useChannels('track', 'plan', 'events', 'ascent')
  const t0 = liftoffAt()
  const n = station.track.length
  const climb = station.telem?.kind === 'launcher' ? station.ascent?.climb : undefined
  const series = useMemo(() => {
    const real = t0 === null ? [] : station.track.filter((p) => p[0] >= t0 - 1).map((p) => [p[0] - t0, p[3]] as [number, number])
    const plan = climb ? climb.points.map((p) => [p[0], p[1] * 1000] as [number, number]) : station.plan?.track.map((p) => [p.t, p.alt] as [number, number]) ?? []
    return [...(plan.length ? [{ name: tr('previsto'), slot: 2 as const, pts: plan }] : []), { name: tr('medido'), slot: 1 as const, pts: real }]
    // `n` muda a cada ponto novo do trajeto, que é guardado no lugar.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [t0, n, station.plan, climb])
  return <Chart title={tr('Altura')} unit="m" series={series} height={150} zero />
}

export function Recovery() {
  const t = station.telem
  const me = station.me
  if (!t || t.kind === 'spacecraft') return null
  const here = t.lat !== null && t.lon !== null ? { lat: t.lat, lon: t.lon } : null
  const target = t.landing ?? here
  const gmaps = target && `https://www.google.com/maps/search/?api=1&query=${target.lat.toFixed(6)},${target.lon.toFixed(6)}`
  return (
    <div className="db top-line">
      <div className="sub">{t.landing ? tr('Pouso previsto') : t.state === 'Landed' ? tr('Onde pousou') : tr('Posição')}</div>
      {target ? (
        <>
          <div className="coords"><code>{target.lat.toFixed(6)}, {target.lon.toFixed(6)}</code>
            <button className="btn" onClick={() => void navigator.clipboard?.writeText(`${target.lat.toFixed(6)}, ${target.lon.toFixed(6)}`).then(() => station.addLog('ok', tr('Coordenadas copiadas'), true))}>{tr('Copiar')}</button>
            <a className="btn" href={gmaps!} target="_blank" rel="noreferrer">{tr('Mapa')}</a></div>
          {t.landing && <div className="kv"><span>{tr('Chega ao chão em')}</span><b>{fmtDuration(t.landing.eta)}</b></div>}
          {t.impact && <div className="kv crit"><span>{tr('Se nada abrir, cai em')}</span><b>{fmtDuration(t.impact.eta)} · {num(t.impact.v, 0)} m/s{t.impact.dist !== null ? ` · ${fmtDist(t.impact.dist)}` : ''}</b></div>}
          <div className="kv"><span>{tr('Da rampa até o veículo')}</span><b>{t.dist !== null ? `${fmtDist(t.dist)} · ${num(t.bearing ?? 0, 0)}° ${cardinal(t.bearing ?? 0)}` : '—'}</b></div>
          {t.look && <div className="kv"><span>{tr('Antena: azimute e elevação')}</span><b>{num(t.look.az, 0)}° · {num(t.look.el, 0)}°</b></div>}
          {me
            ? <div className="find"><svg viewBox="0 0 40 40" style={{ transform: `rotate(${bearing(me, target)}deg)` }} aria-hidden="true"><path d="M20 4l9 26-9-6-9 6z" /></svg><div><b>{fmtDist(distance(me, target))}</b><span>{num(bearing(me, target), 0)}° {cardinal(bearing(me, target))} · {tr('de onde você está')}</span></div></div>
            : <button className="btn" onClick={() => station.locate()}><Icon.target />{tr('Guiar a partir de onde estou')}</button>}
        </>
      ) : <p className="hint">{tr('Sem posição do GPS ainda.')}</p>}
      {t.state === 'Landed' && <button className="btn" disabled={!station.canCommand} onClick={() => station.uplink('Buzzer', t.buzzer ? 0 : 1)}>{t.buzzer ? tr('Calar o apito') : tr('Apitar para achar')}</button>}
    </div>
  )
}

export function Emergency() {
  const t = station.telem!
  const on = station.canCommand
  if (t.kind === 'probe') {
    return t.state === 'Ascent' ? <div className="db top-line"><div className="sub">{tr('Término do voo')}</div><Confirm className="btn danger" disabled={!on} ask={tr('Cortar mesmo?')} onConfirm={() => station.uplink('Cutdown')}>{tr('Cortar a linha do balão')}</Confirm></div> : null
  }
  return (
    <div className="db top-line">
      <div className="sub">{tr('Recuperação à mão')}</div>
      <div className="brow">
        <Confirm className="btn danger" disabled={!on || t.deploy.drogue_cmd} ask={tr('Abrir agora?')} onConfirm={() => station.uplink('Deploy', 0)}>{tr('Abrir piloto')}</Confirm>
        <Confirm className="btn danger" disabled={!on || t.deploy.main_cmd} ask={tr('Abrir agora?')} onConfirm={() => station.uplink('Deploy', 1)}>{tr('Abrir principal')}</Confirm>
      </div>
      <p className="hint">{tr('O computador de bordo abre sozinho. Use só se ele não abrir.')}</p>
    </div>
  )
}

function Timeline() {
  const ev = station.events
  const climb = station.telem?.kind === 'launcher' ? station.ascent?.climb : undefined
  const pl = climb ? climb.marks.map((m) => ({ t: m.t, code: m.code === 'Orbit' ? 'Separation' : m.code, alt: m.alt * 1000 })) : station.plan?.events.filter((e) => e.code !== 'Staging')
  if (!ev.length && !pl) return null
  const seen = new Set(ev.map((e) => e.code))
  const past = station.telem?.t_flight ?? 0
  const next = station.launch?.phase === 'flight' || seen.has('Liftoff') ? pl?.filter((e) => !seen.has(e.code) || (climb && e.t > past + 5)).filter((e) => e.code !== 'MaxQ' || e.t > past) ?? [] : []
  return (
    <div className="db top-line tight">
      <div className="sub">{tr('Sequência')}</div>
      {ev.map((e) => <div key={`${e.n}-${e.t_ms}`} className="tl"><i className="done" /><span>{eventName(e.code, e.body)}{e.code === 'ModeChange' ? `: ${stateName(station.telem?.state)}` : ''}</span><b>{e.t === null ? '' : tPlus(e.t)}</b><b>{e.t === null ? '' : fmtDist(e.alt)}</b></div>)}
      {!seen.has('Landed') && !seen.has('Separation') && next.map((e) => <div key={e.code + e.t} className="tl fut"><i /><span>{eventName(e.code)}</span><b>T+{num(e.t, 0)}</b><b>{fmtDist(e.alt)}</b></div>)}
    </div>
  )
}
