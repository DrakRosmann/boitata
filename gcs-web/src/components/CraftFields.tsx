// Nave: missão, órbita de partida, massa e motores.

import { budget } from '../lib/astro'
import { num, t as tr, tk } from '../lib/i18n'
import { MISSION } from '../lib/labels'
import { station } from '../lib/store'
import type { Mission, Space, SpaceStage } from '../types'
import { NumField } from './Fields'
import { Icon } from './Icons'

const LAUNCHER = [tk('Leve, 600 kg em órbita baixa'), tk('Médio, 7 t em órbita baixa'), tk('Pesado, 20 t em órbita baixa')]

export function CraftFields({ sp, onChange }: { sp: Space; onChange: (s: Space) => void }) {
  const engines = station.hello?.engines ?? []
  const set = (p: Partial<Space>) => onChange({ ...sp, ...p })
  const park = (p: Partial<Space['parking']>) => {
    const k = { ...sp.parking, ...p }
    set({ parking: { ...k, apogee_km: Math.max(k.apogee_km, k.perigee_km) } })
  }
  const stage = (i: number, p: Partial<SpaceStage>) => set({ stages: sp.stages.map((s, j) => (j === i ? { ...s, ...p } : s)) })
  const b = budget(sp.payload_kg, sp.stages, [])
  const launchers = station.hello?.launchers ?? []
  const real = !!sp.tle1 || station.orbit?.onboard
  return (
    <>
      <label className="nf"><span>{tr('Destino')}</span>
        <select value={sp.mission} onChange={(e) => set({ mission: e.target.value as Mission })}>{Object.entries(MISSION).map(([k, v]) => <option key={k} value={k}>{tr(v)}</option>)}</select></label>
      <label className="nf"><span>{tr('Lançador')}</span>
        <select value={sp.launcher?.name ?? ''} onChange={(e) => set({ launcher: launchers.find((l) => l.name === e.target.value) ?? null, ...(e.target.value && !sp.parking.perigee_km ? { parking: { ...sp.parking, perigee_km: 300, apogee_km: Math.max(300, sp.parking.apogee_km) } } : {}) })}>
          <option value="">{tr('Nenhum: a nave já está em órbita')}</option>
          {sp.launcher && !launchers.some((l) => l.name === sp.launcher!.name) && <option value={sp.launcher.name}>{sp.launcher.name}</option>}
          {launchers.map((l, i) => <option key={l.name} value={l.name}>{LAUNCHER[i] ? tr(LAUNCHER[i]) : l.name}</option>)}
        </select></label>
      <div className="sub">{tr('Órbita de partida')}</div>
      <div className="grid3">
        <NumField label={tr('Perigeu')} hint={tr('0 = sem órbita planejada')} unit="km" min={0} max={400000} value={sp.parking.perigee_km} onCommit={(perigee_km) => park({ perigee_km: perigee_km && Math.max(120, perigee_km) })} />
        <NumField label={tr('Apogeu')} unit="km" min={0} max={400000} value={sp.parking.apogee_km} onCommit={(apogee_km) => park({ apogee_km })} />
        <NumField label={tr('Inclinação da órbita')} unit="°" min={0} max={180} value={sp.parking.inc} onCommit={(inc) => park({ inc })} />
        <NumField label={tr('Nodo ascendente')} unit="°" min={-360} max={360} value={sp.parking.raan} onCommit={(raan) => park({ raan })} />
        <NumField label={tr('Arg. do perigeu')} unit="°" min={-360} max={360} value={sp.parking.argp} onCommit={(argp) => park({ argp })} />
      </div>
      {real && <p className="hint">{tr('A posição está vindo do TLE ou do GPS de bordo; esta órbita só vale sem eles.')}</p>}
      <div className="sub">{tr('Massa e motores')}</div>
      <NumField label={tr('Carga útil, depois de soltar os estágios')} unit="kg" min={0} max={1000000} value={sp.payload_kg} onCommit={(payload_kg) => set({ payload_kg })} />
      {sp.stages.map((s, i) => (
        <div key={i} className="stagebox">
          <div className="sub">{i === sp.stages.length - 1 && sp.stages.length > 1 ? tr('Motor da nave') : tr('Estágio {n}', { n: i + 1 })}<button className="ib" aria-label={tr('Remover estágio')} onClick={() => set({ stages: sp.stages.filter((_, j) => j !== i) })}>✕</button></div>
          <label className="nf"><span>{tr('Motor')}</span>
            <select value={s.engine.name} onChange={(e) => { const x = engines.find((q) => q.name === e.target.value); if (x) stage(i, { engine: x }) }}>
              {!engines.some((e) => e.name === s.engine.name) && <option value={s.engine.name}>{s.engine.name || tr('outro')}</option>}
              {engines.map((e) => <option key={e.name} value={e.name}>{e.name} · {e.isp_s} s</option>)}
            </select></label>
          <div className="grid2">
            <NumField label={tr('Vazio')} unit="kg" min={0} max={1000000} value={s.dry_kg} onCommit={(dry_kg) => stage(i, { dry_kg })} />
            <NumField label={tr('Propelente')} unit="kg" min={0} max={10000000} value={s.prop_kg} onCommit={(prop_kg) => stage(i, { prop_kg })} />
            <NumField label={tr('Empuxo')} unit="N" min={0} max={1e8} value={s.engine.thrust_n} onCommit={(thrust_n) => stage(i, { engine: { ...s.engine, name: tr('Motor próprio'), thrust_n } })} />
            <NumField label={tr('Impulso específico')} unit="s" min={1} max={20000} value={s.engine.isp_s} onCommit={(isp_s) => stage(i, { engine: { ...s.engine, name: tr('Motor próprio'), isp_s } })} />
          </div>
        </div>
      ))}
      {sp.stages.length < 6 && engines.length > 0 && <button className="btn" onClick={() => set({ stages: [...sp.stages, sp.stages.at(-1) ?? { dry_kg: 10, prop_kg: 10, engine: engines[2] }] })}><Icon.plus />{tr('Mais um estágio')}</button>}
      {sp.stages.length > 0 && <div className="kv"><span>{tr('Δv total da nave')}</span><b>{num(b.total, 0)} m/s</b></div>}
      <button className="btn on" onClick={() => station.setView('orbit')}><Icon.orbit />{tr('Planejar as manobras')}</button>
    </>
  )
}
