import { useEffect } from 'react'
import { ConnectDialog } from './components/ConnectDialog'
import { MapView } from './components/MapView'
import { ReplayBar } from './components/Replay'
import { TopBar } from './components/TopBar'
import { isDesktop } from './lib/desktop'
import { t as tr } from './lib/i18n'
import { station, useChannels } from './lib/store'
import { AnalyzeView } from './views/AnalyzeView'
import { FlyView } from './views/FlyView'
import { LaunchView } from './views/LaunchView'
import { OrbitView } from './views/OrbitView'
import { PilotView } from './views/PilotView'
import { PlanView } from './views/PlanView'
import { SetupView } from './views/SetupView'

function Banner() {
  useChannels('conn', 'telemetry', 'link')
  if (station.conn === 'open') return null
  if (isDesktop) return <div className="banner" role="status">{tr('Sem conexão com o veículo.')} <button className="btn" onClick={() => station.openLinkDialog()}>{tr('Conectar…')}</button></div>
  return <div className="banner" role="status">{tr('Sem conexão com a ponte em {u}. Rode o boitata-bridge ou ajuste o endereço no menu Boitatá.', { u: station.settings.bridgeUrl.split('?')[0] })}</div>
}

function Toast() {
  useChannels('log')
  const e = station.toast
  return e ? <div className={`toast ${e.level}`} role="alert">{e.text}</div> : null
}

function DesktopLink() {
  useChannels('link')
  return station.linkDialog ? <ConnectDialog /> : null
}

export default function App() {
  useChannels('ui')
  useEffect(() => {
    if (isDesktop) void station.initDesktop()
    else station.connect()
  }, [])
  const v = station.view
  return (
    <div id="app">
      <MapView />
      <TopBar />
      {v === 'launch' && <LaunchView />}
      {v === 'fly' && <FlyView />}
      {v === 'plan' && <PlanView />}
      {v === 'orbit' && <OrbitView />}
      {v === 'pilot' && <PilotView />}
      {v === 'setup' && <SetupView />}
      {v === 'analyze' && <AnalyzeView />}
      <ReplayBar />
      <Banner />
      <Toast />
      {isDesktop && <DesktopLink />}
    </div>
  )
}
