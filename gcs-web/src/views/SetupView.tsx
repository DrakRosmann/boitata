import { useState } from 'react'
import { NumField, TextField } from '../components/Fields'
import { OfflineMap } from '../components/OfflineMap'
import { SiteFields } from '../components/SiteFields'
import { num, t as tr, tk } from '../lib/i18n'
import { PARAM } from '../lib/labels'
import { station, useChannels } from '../lib/store'
import type { LaunchConfig } from '../types'
import { PushProfile } from './PlanView'

const PAGES = [['site', tk('Estação')], ['count', tk('Contagem')], ['vehicle', tk('Computador de bordo')], ['map', tk('Mapa offline')], ['look', tk('Aparência e voz')]] as const

export function SetupView() {
  useChannels('station', 'params', 'conn', 'ui')
  const [pg, setPg] = useState<(typeof PAGES)[number][0]>('site')
  return (
    <div className="page">
      <nav className="pnav"><div className="ph">{tr('Configurar')}</div>{PAGES.map(([id, l]) => <button key={id} className={pg === id ? 'on' : ''} onClick={() => setPg(id)}>{tr(l)}</button>)}</nav>
      <div className="pbody">
        {pg === 'site' && <StationPage />}
        {pg === 'count' && <CountPage />}
        {pg === 'vehicle' && <VehiclePage />}
        {pg === 'map' && <><h2>{tr('Mapa offline')}</h2><OfflineMap /></>}
        {pg === 'look' && <LookPage />}
      </div>
    </div>
  )
}

const Wait = () => <p className="hint">{tr('Aguardando a ponte…')}</p>

function StationPage() {
  const s = station.station
  const [key, setKey] = useState('')
  if (!s) return <Wait />
  return (
    <>
      <h2>{tr('Estação')}</h2>
      <p className="desc">{tr('Onde a estação está, a frequência do veículo e o rotor da antena.')}</p>
      <div className="card"><h3>{tr('Local')}</h3><SiteFields /><div style={{ height: 10 }} />
        <NumField label={tr('Frequência da descida')} unit="MHz" min={0} max={100000} value={s.profile.freq_mhz} onCommit={(freq_mhz) => station.config({ profile: { ...s.profile, freq_mhz } })} /></div>
      <div className="card"><h3>{tr('Chave de comando')} <span className={`tag ${s.has_key ? 'go' : 'no'}`}>{s.has_key ? tr('própria') : tr('de fábrica')}</span></h3>
        <p className="desc">{tr('Todo comando vai assinado com esta frase. Ela precisa ser a mesma que foi gravada no veículo e na caixa de ignição. A telemetria não é cifrada: qualquer um pode ouvir.')}</p>
        <form className="brow nw" onSubmit={(e) => { e.preventDefault(); station.config({ key }); setKey('') }}>
          <input className="inp" type="password" autoComplete="new-password" value={key} placeholder={tr('frase nova')} aria-label={tr('Chave de comando')} onChange={(e) => setKey(e.target.value)} />
          <button className="btn on" disabled={!key.trim()}>{tr('Guardar')}</button>
          {s.has_key && <button type="button" className="btn" onClick={() => station.config({ key: '' })}>{tr('Voltar à de fábrica')}</button>}
        </form></div>
      <div className="card"><h3>{tr('Rotor da antena')}</h3>
        <p className="desc">{tr('Aponta a antena para o veículo pelo rotctld do Hamlib, uma vez por segundo.')}</p>
        <label className="tog"><input type="checkbox" checked={s.rotator.on} onChange={(e) => station.config({ rotator: { ...s.rotator, on: e.target.checked } })} />{tr('Apontar sozinho')}</label>
        <TextField label={tr('Endereço do rotctld')} value={s.rotator.addr} onCommit={(addr) => station.config({ rotator: { ...s.rotator, addr } })} /></div>
    </>
  )
}

function CountPage() {
  const s = station.station
  if (!s) return <Wait />
  const c = s.launch
  const set = (p: Partial<LaunchConfig>) => station.config({ launch: { ...c, ...p } })
  const lines = (v: string) => v.split('\n').map((x) => x.trim()).filter(Boolean)
  return (
    <>
      <h2>{tr('Contagem')}</h2>
      <p className="desc">{tr('A contagem para sozinha quando um critério falha. Estes ajustes só mudam com ela parada.')}</p>
      <div className="card"><h3>{tr('Ignição')}</h3>
        <label className="tog"><input type="radio" name="ign" checked={c.ignition === 'pad_box'} onChange={() => set({ ignition: 'pad_box' })} />{tr('Pela caixa de ignição, com chave física na rampa')}</label>
        <label className="tog" style={{ marginTop: 6 }}><input type="radio" name="ign" checked={c.ignition === 'manual'} onChange={() => set({ ignition: 'manual' })} />{tr('À mão: a estação só conta, outro sistema dispara')}</label>
        <div style={{ height: 10 }} /></div>
      <div className="card"><h3>{tr('Tempos e limites')}</h3>
        <div className="grid3">
          <NumField label={tr('Duração da contagem')} unit="s" min={10} max={86400} value={c.count_s} onCommit={(count_s) => set({ count_s })} />
          <NumField label={tr('Satélites de GPS, no mínimo')} min={0} max={30} value={c.min_sats} onCommit={(v) => set({ min_sats: Math.round(v) })} />
          <NumField label={tr('Raio da área de segurança')} unit="m" min={0} max={1e6} value={c.safe_radius} onCommit={(safe_radius) => set({ safe_radius })} />
          <NumField label={tr('Vento máximo')} unit="m/s" min={0} max={60} value={c.max_wind} onCommit={(max_wind) => set({ max_wind })} />
          <NumField label={tr('Rajada máxima')} unit="m/s" min={0} max={60} value={c.max_gust} onCommit={(max_gust) => set({ max_gust })} />
          <TextField label={tr('Esperas programadas, em s antes do T−0')} value={c.holds.join(', ')} placeholder="60, 30" onCommit={(v) => set({ holds: v.split(/[,;\s]+/).map(Number).filter((x) => x > 0 && Number.isFinite(x)).map(Math.round) })} />
          <label className="chk"><input type="checkbox" checked={c.require_log} onChange={(e) => set({ require_log: e.target.checked })} /> {tr('Exigir gravação a bordo')}</label>
        </div></div>
      <div className="card"><h3>{tr('Lista de verificação')}</h3><p className="desc">{tr('Um item por linha.')}</p><Lines key={c.checklist.join('|')} value={c.checklist} rows={10} onCommit={(v) => set({ checklist: lines(v) })} /></div>
      <div className="card"><h3>{tr('Quem vota GO ou NO-GO')}</h3><p className="desc">{tr('Uma função por linha. Todas precisam dizer GO antes de T−1 min.')}</p><Lines key={c.polls.join('|')} value={c.polls} rows={4} onCommit={(v) => set({ polls: lines(v) })} /></div>
    </>
  )
}

function Lines({ value, rows, onCommit }: { value: string[]; rows: number; onCommit: (v: string) => void }) {
  const [t, setT] = useState(value.join('\n'))
  const dirty = t !== value.join('\n')
  return <><textarea className="lines" rows={rows} value={t} onChange={(e) => setT(e.target.value)} /><div className="brow pad"><button className="btn on" disabled={!dirty} onClick={() => onCommit(t)}>{tr('Guardar')}</button></div></>
}

function VehiclePage() {
  const t = station.telem
  const locked = !station.canCommand || !!t?.armed || !!t?.tracker
  return (
    <>
      <h2>{tr('Computador de bordo')}</h2>
      <p className="desc">{tr('Os parâmetros são lidos do veículo e gravados um a um. Com o veículo armado ou em voo eles não mudam.')}</p>
      <div className="brow"><PushProfile /><button className="btn" disabled={!station.canCommand} onClick={() => station.uplink('ParamList')}>{tr('Ler de novo')}</button></div>
      <div className="card">
        {station.paramDefs.map((d) => (
          <div key={d.name} className={`field ${d.name in station.params ? '' : 'missing'}`}>
            <label>{tr(PARAM[d.name] ?? d.name)}<small><code>{d.name}</code> · {tr('de {a} a {b}, de fábrica {c}', { a: num(d.min, d.min % 1 ? 1 : 0), b: num(d.max, 0), c: num(d.default, d.default % 1 ? 1 : 0) })}</small></label>
            <NumField label="" value={station.params[d.name] ?? d.default} min={d.min} max={d.max} disabled={locked || !(d.name in station.params)} onCommit={(value) => station.send({ cmd: 'param_set', name: d.name, value })} />
          </div>
        ))}
      </div>
    </>
  )
}

function LookPage() {
  const s = station.settings
  return (
    <>
      <h2>{tr('Aparência e voz')}</h2>
      <div className="card">
        <div className="field"><label htmlFor="lk_l">{tr('Língua')}</label><div className="fin"><select id="lk_l" value={s.lang} onChange={(e) => station.saveSettings({ lang: e.target.value as 'pt' | 'en' })}><option value="pt">Português</option><option value="en">English</option></select></div></div>
        <div className="field"><label htmlFor="lk_t">{tr('Tema')}<small>{tr('o claro lê melhor no sol')}</small></label><div className="fin"><select id="lk_t" value={s.theme} onChange={(e) => station.saveSettings({ theme: e.target.value as 'dark' | 'light' })}><option value="dark">{tr('Escuro')}</option><option value="light">{tr('Claro')}</option></select></div></div>
        <div className="field"><label htmlFor="lk_v">{tr('Falar a contagem e os eventos')}<small>{tr('usa a voz do sistema')}</small></label><div className="fin"><input id="lk_v" type="checkbox" checked={s.voice} onChange={(e) => { station.saveSettings({ voice: e.target.checked }); if (e.target.checked) station.say(tr('Voz ligada')) }} /></div></div>
        <div className="field"><label htmlFor="lk_u">{tr('Imagens do mapa')}<small>{tr('modelo de URL com {z}, {x} e {y}', { z: '{z}', x: '{x}', y: '{y}' })}</small></label><div className="fin"><input id="lk_u" defaultValue={s.tileUrl} onBlur={(e) => e.target.value !== s.tileUrl && station.saveSettings({ tileUrl: e.target.value })} /></div></div>
      </div>
    </>
  )
}
