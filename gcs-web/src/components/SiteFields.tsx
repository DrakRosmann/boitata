import { t as tr } from '../lib/i18n'
import { station, useChannels } from '../lib/store'
import { NumField } from './Fields'

export function SiteFields() {
  useChannels('station', 'ui')
  const s = station.station
  if (!s) return null
  const site = s.site ?? { lat: 0, lon: 0, elev: 0 }
  const set = (p: Partial<typeof site>) => station.config({ site: { ...site, ...p } })
  const here = () => navigator.geolocation?.getCurrentPosition(
    (p) => set({ lat: +p.coords.latitude.toFixed(6), lon: +p.coords.longitude.toFixed(6), elev: Math.round(p.coords.altitude ?? site.elev) }),
    () => station.addLog('error', tr('Não foi possível obter sua posição')),
  )
  return (
    <>
      {!s.site && <p className="warnbox">{tr('Defina o local de lançamento: sem ele não há previsão de voo, de pouso nem de passagens.')}</p>}
      <div className="grid3">
        <NumField label={tr('Latitude')} value={site.lat} min={-90} max={90} unit="°" onCommit={(lat) => set({ lat })} />
        <NumField label={tr('Longitude')} value={site.lon} min={-180} max={180} unit="°" onCommit={(lon) => set({ lon })} />
        <NumField label={tr('Altitude do local')} value={site.elev} min={-500} max={9000} unit="m" onCommit={(elev) => set({ elev })} />
      </div>
      <div className="brow">
        {station.view === 'plan' && <button className={`btn ${station.picking ? 'on' : ''}`} onClick={() => station.set('picking', !station.picking)}>{station.picking ? tr('Clique no mapa…') : tr('Escolher no mapa')}</button>}
        <button className="btn" onClick={here}>{tr('Usar minha posição')}</button>
        {station.telem?.lat != null && station.telem.fix >= 3 && station.telem.kind !== 'spacecraft' && <button className="btn" onClick={() => set({ lat: station.telem!.lat!, lon: station.telem!.lon!, elev: Math.round(station.telem!.alt_msl - station.telem!.alt) })}>{tr('Usar a do veículo')}</button>}
      </div>
    </>
  )
}
