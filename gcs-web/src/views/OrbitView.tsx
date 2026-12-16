// Órbita: TLE, próximas passagens, apontamento, Doppler e os sistemas da nave.

import { useState } from 'react'
import { Confirm, Stat } from '../components/Fields'
import { Polar } from '../components/Polar'
import { cardinal, clock, fmtDuration, opt, shortTime, yes } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { STATE, stateName } from '../lib/labels'
import { station, useChannels } from '../lib/store'
import type { Pass } from '../types'

const MODES: [number, string][] = [[20, 'Detumble'], [21, 'Safe'], [22, 'Nominal'], [23, 'Science'], [24, 'Downlink']]

export function OrbitView() {
  useChannels('orbit', 'telemetry', 'station', 'conn')
  const o = station.orbit
  const t = station.telem
  const s = t?.sat
  const [sel, setSel] = useState<number | null>(null)
  const now = t?.t ?? 0
  const passes = o?.passes.filter((p) => p.los > now) ?? []
  const pass: Pass | null = passes.find((p) => p.aos === sel) ?? passes[0] ?? null
  const up = !!s?.look && s.look.el > 0
  return (
    <>
      <aside className="lp orbit">
        <div className="rp-h static">{o?.name ?? tr('Órbita')}{o?.onboard && <span className="tag">{tr('GPS de bordo')}</span>}</div>
        <div className="rp-b">
          {!o?.name ? <div className="db"><p className="hint">{tr('Nenhuma nave acompanhada. Busque pelo nome ou pelo número do catálogo, ou cole um TLE.')}</p></div> : (
            <>
              <div className={`nextp ${up ? 'up' : ''}`}>
                <span>{up ? tr('Passando agora, some em') : tr('Próxima passagem em')}</span>
                <b>{pass ? fmtDuration(Math.max(0, ((up ? pass.los : pass.aos) - now) / 1000)) : '—'}</b>
                {pass && <small>{tr('máximo de {e}° às {h}', { e: num(pass.max_el, 0), h: clock(pass.tca) })}{pass.sunlit ? ` · ${tr('ao sol')}` : ''}</small>}
              </div>
              <Polar pass={pass} now={s?.look ?? null} />
              <div className="vals">
                <Stat k={tr('Azimute')} v={opt(s?.look?.az, 1)} u={s?.look ? `° ${cardinal(s.look.az)}` : ''} /><Stat k={tr('Elevação')} v={opt(s?.look?.el, 1)} u="°" />
                <Stat k={tr('Distância')} v={opt(s?.look?.range_km, 0)} u="km" /><Stat k={tr('Altitude')} v={opt(s?.alt_km, 0)} u="km" />
                <Stat k="Doppler" v={s?.doppler != null ? `${s.doppler > 0 ? '+' : ''}${num(s.doppler / 1000, 2)}` : '—'} u="kHz" />
                <Stat k={tr('Sintonizar em')} v={s?.doppler != null && s.freq_mhz ? num(s.freq_mhz + s.doppler / 1e6, 4) : '—'} u="MHz" />
              </div>
              {!station.station?.site && <p className="warnbox pad">{tr('Defina o local da estação em Configurar para ver as passagens.')}</p>}
            </>
          )}
          <Tle />
        </div>
      </aside>
      <aside className="rp plan">
        {t?.space && <Craft />}
        <div className="rp-h static">{tr('Passagens em 48 h')}</div>
        <div className="rp-b">
          {passes.map((p) => (
            <button key={p.aos} className={`prow ${p === pass ? 'sel' : ''}`} onClick={() => setSel(p.aos)}>
              <span><b>{shortTime(p.aos)}</b><small>{cardinal(p.az_aos)} → {cardinal(p.az_los)} · {fmtDuration((p.los - p.aos) / 1000)}{p.sunlit ? ` · ${tr('ao sol')}` : ''}</small></span>
              <i style={{ width: `${(p.max_el / 90) * 60}px` }} /><b>{num(p.max_el, 0)}°</b>
            </button>
          ))}
          {!passes.length && <p className="hint pad">{tr('Nenhuma passagem no período.')}</p>}
        </div>
      </aside>
    </>
  )
}

function Craft() {
  const t = station.telem!
  const c = t.space!
  const on = station.canCommand
  return (
    <div className="craft">
      <div className="rp-h static">{tr('Nave')}<span className="sp" /><span className={`tag ${t.state === 'Safe' ? 'no' : 'go'}`}>{stateName(t.state)}</span></div>
      <div className="vals">
        <Stat k={tr('Bateria')} v={c.soc} u={`% · ${num(t.batt, 2)} V`} cls={c.soc < 30 ? 'crit' : ''} />
        <Stat k={tr('Energia')} v={`${c.solar_w - c.load_w >= 0 ? '+' : ''}${num(c.solar_w - c.load_w, 1)}`} u="W" />
        <Stat k={tr('Ao sol')} v={yes(c.sunlit)} /><Stat k={tr('Painéis')} v={c.panel_c} u="°C" />
        <Stat k={tr('Erro de apontamento')} v={num(c.point_err, 1)} u="°" /><Stat k={tr('Giro')} v={num(Math.hypot(...c.rates), 2)} u="°/s" />
        <Stat k={tr('Dados guardados')} v={num(c.stored_kb / 1000, 1)} u="MB" /><Stat k={tr('Já descarregados')} v={num(c.sent_kb / 1000, 1)} u="MB" />
      </div>
      <div className="db">
        <div className="sub">{tr('Modo')}</div>
        <div className="brow">{MODES.map(([n, k]) => t.state === k
          ? <button key={k} className="btn on" disabled>{tr(STATE[k])}</button>
          : <Confirm key={k} disabled={!on} ask={tr('Mudar?')} onConfirm={() => station.uplink('SetMode', n)}>{tr(STATE[k])}</Confirm>)}</div>
        <div className="brow">
          <button className="btn" disabled={!on} onClick={() => station.uplink('Payload', t.payload_on ? 0 : 1)}>{t.payload_on ? tr('Desligar carga útil') : tr('Ligar carga útil')}</button>
          <Confirm className="btn danger" disabled={!on} ask={tr('Reiniciar mesmo?')} onConfirm={() => station.uplink('Reboot')}>{tr('Reiniciar computador')}</Confirm>
        </div>
      </div>
    </div>
  )
}

function Tle() {
  const [q, setQ] = useState('')
  const [text, setText] = useState('')
  const tle = station.orbit?.tle
  return (
    <details className="tle" open={!station.orbit?.name}><summary>{tr('Trocar a nave')}</summary><div className="db">
      <div className="brow nw"><input className="inp" value={q} placeholder={tr('ISS, 25544…')} aria-label={tr('Nome ou número do catálogo')} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && q.trim() && station.send({ cmd: 'tle_fetch', query: q.trim() })} />
        <button className="btn on" disabled={!q.trim()} onClick={() => station.send({ cmd: 'tle_fetch', query: q.trim() })}>{tr('Buscar no CelesTrak')}</button></div>
      <textarea className="json" style={{ height: 70 }} value={text} placeholder={tle?.join('\n') ?? tr('ou cole aqui as linhas do TLE')} aria-label="TLE" onChange={(e) => setText(e.target.value)} />
      <button className="btn" disabled={!text.trim()} onClick={() => { station.send({ cmd: 'tle_text', text }); setText('') }}>{tr('Usar este TLE')}</button>
    </div></details>
  )
}
