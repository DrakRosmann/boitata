import { useEffect, useRef, useState } from 'react'
import { describeLink, isDesktop } from '../lib/desktop'
import { clock, fmtCount, opt } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { stateName } from '../lib/labels'
import { station, useChannels, type View } from '../lib/store'
import { Icon } from './Icons'
import { SimPanel, SimPill } from './SimPanel'

type Menu = null | 'veh' | 'arm' | 'msgs' | 'sim'

const TABS: { v: View; label: string; icon: () => React.JSX.Element }[] = [
  { v: 'launch', label: tr('Lançar'), icon: Icon.rocket },
  { v: 'fly', label: tr('Voo'), icon: Icon.map },
  { v: 'plan', label: tr('Planejar'), icon: Icon.pin },
  { v: 'orbit', label: tr('Órbita'), icon: Icon.orbit },
  { v: 'pilot', label: tr('Pilotar'), icon: Icon.stick },
  { v: 'analyze', label: tr('Analisar'), icon: Icon.analyze },
  { v: 'setup', label: tr('Configurar'), icon: Icon.gear },
]

export function TopBar() {
  useChannels('telemetry', 'conn', 'ui', 'log', 'launch')
  const [menu, setMenu] = useState<Menu>(null)
  const close = () => setMenu(null)
  const ref = useRef<HTMLElement>(null)
  useEffect(() => {
    if (!menu) return
    const h = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setMenu(null)
    const k = (e: KeyboardEvent) => e.key === 'Escape' && setMenu(null)
    document.addEventListener('mousedown', h)
    document.addEventListener('keydown', k)
    return () => {
      document.removeEventListener('mousedown', h)
      document.removeEventListener('keydown', k)
    }
  }, [menu])
  const toggle = (m: Menu) => setMenu(menu === m ? null : m)
  const t = station.telem
  const l = station.launch
  const live = station.live
  const bars = !live ? 0 : t!.loss < 2 ? 5 : t!.loss < 8 ? 4 : t!.loss < 20 ? 3 : t!.loss < 45 ? 2 : 1
  const armable = t?.kind === 'rocket' || t?.kind === 'probe' || t?.kind === 'launcher'
  const inFlight = !!t?.state && ['Boost', 'Coast', 'Ballistic', 'Drogue', 'Main', 'Ascent', 'Descent'].includes(t.state) || (t?.kind === 'launcher' && t.t_flight !== null)
  return (
    <header className="top" ref={ref}>
      <div className="grp">
        <button className="tb veh" onClick={() => toggle('veh')} aria-haspopup="true" aria-expanded={menu === 'veh'}>
          <span className={`dot ${live ? 'on' : ''}`} /><span>Boitatá</span><Icon.chevron />
        </button>
        {TABS.map(({ v, label, icon: I }) => (
          <button key={v} className={`tb ${station.view === v ? 'act' : ''}`} title={label} aria-label={label} onClick={() => station.setView(v)}><I /><span className="lbl">{label}</span></button>
        ))}
      </div>
      <div className="sp" />
      <div className="grp">
        <SimPill open={menu === 'sim'} onClick={() => toggle('sim')} />
        {l && l.phase !== 'idle' && l.phase !== 'flight' && station.view !== 'launch' && (
          <button className={`pill count ${l.phase}`} onClick={() => station.setView('launch')}>{fmtCount(l.left)}</button>
        )}
        {t?.state !== 'Armed' && <span className={`pill still ${t?.known ? '' : 'muted'}`}>{t?.known ? (t.tracker ? tr('Rastreador GPS') : stateName(t.state)) : station.conn === 'open' ? tr('Sem veículo') : tr('Desconectado')}</span>}
        {armable && (
          <button className={`pill ${t?.armed ? 'armed' : ''}`} onClick={() => toggle('arm')} disabled={!station.canCommand || inFlight}>{t?.armed ? tr('Armado') : tr('Desarmado')}</button>
        )}
        <button className="tb" title={tr('Mensagens')} aria-label={tr('Mensagens')} onClick={() => { toggle('msgs'); station.markRead() }} style={{ position: 'relative' }}>
          <Icon.megaphone />
          {station.unread > 0 && menu !== 'msgs' && <span className="badge">{Math.min(99, station.unread)}</span>}
        </button>
        <div className="stat gps" title={tr('Satélites de GPS')}><Icon.satellite /><span>{t?.known ? t.sats : '—'}</span></div>
        <div className="stat link" title={tr('Rádio: {p}% de perda', { p: num(t?.loss ?? 0, 0) })}>
          <Icon.antenna /><span className="bars">{[4, 6, 9, 11, 14].map((h, i) => <i key={h} className={i < bars ? 'on' : ''} style={{ height: h }} />)}</span>
        </div>
        <div className={`stat ${t?.low_batt ? 'crit' : ''}`} title={tr('Bateria de bordo')} style={{ paddingRight: 14 }}><span style={{ fontSize: 14 }}>{t?.known && !t.tracker ? `${opt(t.batt, 1)} V` : '—'}</span></div>
      </div>
      {menu === 'sim' && <SimPanel close={close} />}
      {menu === 'veh' && <VehicleMenu close={close} />}
      {menu === 'arm' && t && (
        <div className="menu confirm" style={{ top: 48, right: 180 }}>
          <p>{t.armed ? (t.kind === 'launcher' ? tr('Desarmar o veículo? Ele deixa de detectar a decolagem.') : tr('Desarmar o veículo? Ele deixa de detectar a decolagem e de abrir os paraquedas.')) : t.kind === 'launcher' ? tr('Armar o veículo? A partir daí ele detecta a decolagem e acompanha a subida.') : tr('Armar o veículo? A partir daí ele detecta a decolagem e aciona a recuperação sozinho.')}</p>
          <div className="brow"><button className="btn danger" onClick={() => { station.uplink(t.armed ? 'Disarm' : 'Arm'); close() }}>{t.armed ? tr('Desarmar') : tr('Armar')}</button><button className="btn" onClick={close}>{tr('Cancelar')}</button></div>
        </div>
      )}
      {menu === 'msgs' && <Messages />}
    </header>
  )
}

function VehicleMenu({ close }: { close: () => void }) {
  const t = station.telem
  const h = station.hello
  const [url, setUrl] = useState(station.settings.bridgeUrl)
  const go = () => {
    if (url === station.settings.bridgeUrl) station.connect()
    else station.saveSettings({ bridgeUrl: url })
    close()
  }
  return (
    <div className="menu vehcard" style={{ top: 48, left: 8 }}>
      <h4><span className={`dot ${station.live ? 'on' : ''}`} />{station.station?.profile.name ?? 'Boitatá'}</h4>
      <div className="kv"><span>{tr('Ponte')}</span><b>{h ? `${h.bridge} ${h.version}` : '—'}</b></div>
      <div className="kv"><span>{tr('Rádio')}</span><b>{h?.link ?? '—'}</b></div>
      <div className="kv"><span>{tr('Programa de bordo')}</span><b>{t?.known && !t.tracker ? t.fw : '—'}</b></div>
      <div className="kv"><span>{tr('Pacotes recebidos')}</span><b>{t ? `${t.received} (${tr('{n} perdidos', { n: t.lost })})` : '—'}</b></div>
      <div className="kv"><span>{tr('Comandos aceitos e recusados')}</span><b>{t ? `${t.tc_ok} / ${t.tc_bad}` : '—'}</b></div>
      {t?.link.down && <div className="warnbox">{tr('Rádio desligado: {e}', { e: t.link.down })}</div>}
      {isDesktop ? (
        <>
          <div className="kv"><span>{tr('Conexão')}</span><b>{describeLink(station.link?.running ? station.link.config : null)}</b></div>
          <div className="brow" style={{ marginTop: 8 }}>
            <button className="btn on" onClick={() => { station.openLinkDialog(); close() }}>{tr('Trocar conexão')}</button>
            {station.link?.running && <button className="btn" onClick={() => { void station.stopLink(); close() }}>{tr('Desconectar')}</button>}
          </div>
        </>
      ) : (
        <>
          <label className="field-inline">{tr('Endereço da ponte')}<input value={url} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && go()} /></label>
          <div className="brow"><button className="btn on" onClick={go}>{tr('Reconectar')}</button></div>
        </>
      )}
    </div>
  )
}

function Messages() {
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => { if (box.current) box.current.scrollTop = box.current.scrollHeight })
  return (
    <div className="menu msgs" style={{ top: 48, right: 130 }}>
      <div className="log" ref={box}>
        {station.log.slice(-200).map((e, i) => <div key={i}><span className="t">{clock(e.t)}</span><span className={e.level}>{e.text}</span></div>)}
        {!station.log.length && <div className="t">{tr('Nenhuma mensagem ainda.')}</div>}
      </div>
    </div>
  )
}
