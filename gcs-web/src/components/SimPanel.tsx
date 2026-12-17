// Controles do treino: relógio do mundo simulado, falhas, vento, piloto automático e cenário.

import { useState } from 'react'
import { FAIL_NAME, SCENARIO } from '../lib/labels'
import { dateTime, until } from '../lib/format'
import { num, t as tr, tk } from '../lib/i18n'
import { station, useChannels } from '../lib/store'
import type { SimMsg } from '../types'
import { Confirm, NumField, Stat } from './Fields'
import { Icon } from './Icons'
import { ScenarioList } from './Scenarios'

const STATUS: Record<string, string> = { pad: tk('Na rampa'), climb: tk('Subindo'), cruise: tk('A caminho'), done: tk('Missão cumprida'), failed: tk('Missão perdida') }

/** 60×, 10 min/s, 1 d/s. */
export const speedName = (r: number) =>
  r < 100 ? `${num(r, r % 1 && r < 10 ? 1 : 0)}×` : r < 3600 ? tr('{n} min/s', { n: num(r / 60, 0) }) : r < 86_400 ? tr('{n} h/s', { n: num(r / 3600, 0) }) : tr('{n} d/s', { n: num(r / 86_400, 0) })

const send = (action: unknown) => station.send({ cmd: 'sim', do: action })

export function SimPill({ open, onClick }: { open: boolean; onClick: () => void }) {
  useChannels('sim')
  const s = station.sim
  if (!s) return null
  return (
    <>
      <button className="tb simplay" title={s.paused ? tr('Continuar') : tr('Pausar')} aria-label={s.paused ? tr('Continuar') : tr('Pausar')} onClick={() => send({ pause: !s.paused })}>{s.paused ? <Icon.play /> : <Icon.pause />}</button>
      <button className={`pill sim ${s.paused ? 'paused' : ''}`} aria-haspopup="true" aria-expanded={open} title={tr('Controles do simulador')} onClick={onClick}><span className="simn">{tr('Simulador')} ·</span> {s.paused ? tr('pausado') : speedName(s.rate)}<Icon.chevron /></button>
    </>
  )
}

export function SimPanel({ close }: { close: () => void }) {
  useChannels('sim', 'station')
  const [pick, setPick] = useState(false)
  const s = station.sim
  if (!s) return null
  if (pick) {
    return (
      <div className="menu simpanel wide" style={{ top: 48, right: 130 }}>
        <h4>{tr('Trocar de cenário')}<span className="sp" /><button className="btn" onClick={() => setPick(false)}>{tr('Voltar')}</button></h4>
        <ScenarioList list={station.hello?.scenarios ?? []} value={s.scenario} onPick={(id) => { send({ restart: id }); close() }} />
      </div>
    )
  }
  const m = s.mission
  const speeds = m ? [0, 1, 10, 60, 600, 3600, 86_400] : [1, 2, 5, 10, 20, 60]
  const known = s.scenario ? SCENARIO[s.scenario] : undefined
  const surprise = (s.scenario === 'surpresa' || s.scenario === 'acoplagem_falhas') && !s.fails.length
  return (
    <div className="menu simpanel" style={{ top: 48, right: 130 }}>
      <h4>{known ? tr(known[0]) : tr('Simulador')}</h4>
      {known && <p className="hint">{tr(known[1])}</p>}
      <div className="vals">
        <Stat k={tr('Hora no simulador')} v={dateTime(s.epoch)} cls="when" /><Stat k={tr('Velocidade do tempo')} v={s.paused ? tr('pausado') : speedName(s.rate)} />
        {m && <><Stat k={tr('Missão')} v={tr(STATUS[m.status] ?? m.status)} cls={m.status === 'failed' ? 'crit' : ''} /><Stat k={tr('Δv que sobra')} v={num(m.dv, 0)} u="m/s" /></>}
      </div>
      {m && m.status === 'cruise' && <div className="kv"><span>{m.burning ? tr('Motor aceso') : tr('Próxima queima')}</span><b>{m.burning ? '' : m.next ? tr('em {t}', { t: until(m.next - s.epoch) }) : tr('nenhuma')}</b></div>}
      {m && m.status !== 'pad' && !m.contact && <p className="warnbox">{tr('Nave fora de visada: os dados voltam quando ela reaparecer.')}</p>}
      <div className="sub">{tr('Velocidade do tempo')}</div>
      <div className="seg" role="group" aria-label={tr('Velocidade do tempo')}>{speeds.map((x) => <button key={x} aria-pressed={s.speed === x} onClick={() => send({ speed: x })}>{x ? speedName(x) : tr('Auto')}</button>)}</div>
      {m && <p className="hint">{tr('No automático, o tempo corre na viagem e volta ao normal nas queimas. Na subida e nas queimas há um limite.')}</p>}
      <div className="brow">
        <button className="btn" onClick={() => send({ pause: !s.paused })}>{s.paused ? tr('Continuar') : tr('Pausar')}</button>
        {m?.status === 'cruise' && <button className="btn on" onClick={() => send('skip')}>{tr('Ir até o próximo acontecimento')}</button>}
      </div>
      {m && <div className="togs">
        <label className="tog"><input type="checkbox" checked={m.autopilot} onChange={(e) => send({ autopilot: e.target.checked })} />{tr('Piloto automático planeja as queimas')}</label>
        <label className="tog"><input type="checkbox" checked={m.network} onChange={(e) => send({ network: e.target.checked })} />{tr('Antenas em volta da Terra')}</label>
      </div>}
      <Fails s={s} surprise={surprise} />
      {station.station?.profile.kind !== 'spacecraft' && <div className="grid2">
        <NumField label={tr('Vento')} unit="m/s" min={0} max={40} value={+s.wind[1].toFixed(1)} onCommit={(v) => send({ wind: [s.wind[0], v] })} />
        <NumField label={tr('Vem de')} unit="°" min={0} max={360} value={+s.wind[0].toFixed(0)} onCommit={(v) => send({ wind: [v, s.wind[1]] })} />
      </div>}
      <div className="brow foot">
        <Confirm ask={tr('Recomeçar mesmo?')} onConfirm={() => send({ restart: null })}>{tr('Recomeçar')}</Confirm>
        <span className="sp" /><button className="btn" onClick={() => setPick(true)}>{tr('Trocar de cenário')}</button>
      </div>
    </div>
  )
}

function Fails({ s, surprise }: { s: SimMsg; surprise: boolean }) {
  const p = station.station?.profile
  if (!p) return null
  const list = p.kind === 'rocket' ? ['ignition', 'continuity', 'drogue', 'main', 'baro', 'gps', 'radio', 'reset']
    : p.kind === 'probe' ? ['baro', 'gps', 'radio', 'reset']
      : p.space.capsule ? ['ignition', 'continuity', 'radio', 'engine', 'second_stage', 'burn', 'thruster', 'sensor', 'camera', 'drogue', 'main']
        : p.space.launcher ? ['ignition', 'continuity', 'radio', 'engine', 'second_stage', 'burn'] : (p.space.stages[0]?.engine.thrust_n ?? 0) > 20_000 ? [] : ['burn']
  if (!list.length) return null
  return (
    <>
      <div className="sub">{tr('Falhas')}</div>
      {surprise && <p className="hint">{tr('Uma falha foi sorteada. Mexer aqui troca a sorteada pelas escolhidas.')}</p>}
      <div className="chips">{list.map((f) => <button key={f} type="button" aria-pressed={s.fails.includes(f)} className={`chip ${s.fails.includes(f) ? 'on' : ''}`} onClick={() => send({ fails: s.fails.includes(f) ? s.fails.filter((x) => x !== f) : [...s.fails, f] })}>{tr(FAIL_NAME[f])}</button>)}</div>
    </>
  )
}
