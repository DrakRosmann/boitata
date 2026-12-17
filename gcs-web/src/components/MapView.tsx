// Mapa: rampa, trajeto, pouso previsto, dispersão do plano e órbita.

import { useEffect, useRef, useState } from 'react'
import { addProtocol, Map as MlMap, Marker, setWorkerUrl, type GeoJSONSource } from 'maplibre-gl'
import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url'
import 'maplibre-gl/dist/maplibre-gl.css'
import glyphs0 from '../assets/glyphs/0-255.pbf?url'
import { fmtDist } from '../lib/format'
import { dropName } from './Ascent'
import { footprint, ring, splitDateline } from '../lib/geo'
import { PROTOCOL_URL, setupTiles } from '../lib/tiles'
import { station, useChannels } from '../lib/store'
import { t as tr } from '../lib/i18n'
import type { LatLon } from '../types'

setWorkerUrl(workerUrl)

const EMPTY: GeoJSON.FeatureCollection = { type: 'FeatureCollection', features: [] }
const FONT = ['Roboto Regular']
const line = (c: [number, number][], p = {}): GeoJSON.Feature => ({ type: 'Feature', properties: p, geometry: { type: 'LineString', coordinates: c } })
const poly = (c: [number, number][], p = {}): GeoJSON.Feature => ({ type: 'Feature', properties: p, geometry: { type: 'Polygon', coordinates: [c] } })
const fc = (features: GeoJSON.Feature[]): GeoJSON.FeatureCollection => ({ type: 'FeatureCollection', features })

let glyphsReady = false
function setupGlyphs() {
  if (glyphsReady) return
  glyphsReady = true
  addProtocol('boitata-glyphs', async (p) => (p.url.endsWith('0-255') ? { data: await (await fetch(glyphs0)).arrayBuffer() } : { data: new ArrayBuffer(0) }))
}

function el(cls: string, html: string) {
  const d = document.createElement('div')
  d.className = cls
  d.innerHTML = html
  return d
}
const ROCKET = '<svg viewBox="0 0 24 24"><path d="M12 2c3 3 4 6 4 10v5H8v-5c0-4 1-7 4-10z"/><path d="M8 13l-3 4v3l3-2M16 13l3 4v3l-3-2"/></svg>'
const SAT = '<svg viewBox="0 0 24 24"><rect x="9.500" y="9" width="5" height="6"/><rect x="2" y="9.500" width="6" height="5"/><rect x="16" y="9.500" width="6" height="5"/></svg>'.replaceAll('.500', '.5')

export function MapView() {
  const box = useRef<HTMLDivElement>(null)
  const draw = useRef<{ vehicle: () => void; track: () => void; plan: () => void; orbit: () => void; site: () => void } | null>(null)
  const [broken, setBroken] = useState(false)
  useChannels('ui')

  useEffect(() => {
    setupTiles(station.settings.tileUrl, station.settings.keepTiles)
    setupGlyphs()
    const site = station.station?.site
    // Sem WebGL (driver ruim, máquina virtual) o MapLibre lança um erro: a estação continua sem mapa.
    let map: MlMap
    try {
      map = new MlMap({
        container: box.current!,
        style: {
          version: 8,
          glyphs: 'boitata-glyphs://{fontstack}/{range}',
          sources: { sat: { type: 'raster', tiles: [PROTOCOL_URL], tileSize: 256, maxzoom: 19, attribution: station.settings.tileAttribution } },
          layers: [{ id: 'bg', type: 'background', paint: { 'background-color': '#1a2230' } }, { id: 'sat', type: 'raster', source: 'sat' }],
        },
        center: site ? [site.lon, site.lat] : [-44.3964, -2.3733],
        zoom: site ? 14 : 4,
        dragRotate: false,
        pitchWithRotate: false,
        attributionControl: { compact: true },
      })
    } catch {
      setBroken(true)
      return
    }
    map.touchZoomRotate.disableRotation()
    const veh = new Marker({ element: el('veh-marker', `<div class="ring"></div><div class="glyph">${ROCKET}</div><div class="lbl"></div>`) })
    const pad = new Marker({ element: el('pad-marker', '<i></i>'), draggable: false })
    const land = new Marker({ element: el('land-marker', '<i></i><span></span>') })
    const hit = new Marker({ element: el('hit-marker', '<i>✕</i><span></span>') })
    const me = new Marker({ element: el('me-marker', '') })
    const show = (m: Marker, p: LatLon | null | undefined) => {
      if (!p) return m.remove()
      m.setLngLat([p.lon, p.lat])
      if (!m.getElement().isConnected) m.addTo(map)
    }
    let loaded = false
    let centered = !!site
    let wasWorld = false
    const set = (id: string, f: GeoJSON.FeatureCollection) => loaded && (map.getSource(id) as GeoJSONSource | undefined)?.setData(f)

    station.mapApi = {
      zoom: () => map.getZoom(),
      bounds: () => {
        const b = map.getBounds()
        return { west: b.getWest(), south: b.getSouth(), east: b.getEast(), north: b.getNorth() }
      },
      zoomBy: (d) => map.easeTo({ zoom: map.getZoom() + d, duration: 250 }),
      flyTo: (p, zoom) => map.easeTo({ center: [p.lon, p.lat], zoom: zoom ?? map.getZoom(), duration: 600 }),
      fit: (pts) => {
        if (!pts.length) return
        const lons = pts.map((p) => p.lon), lats = pts.map((p) => p.lat)
        const w = map.getContainer().clientWidth
        map.fitBounds([[Math.min(...lons), Math.min(...lats)], [Math.max(...lons), Math.max(...lats)]], {
          padding: w > 900 ? { top: 80, bottom: 80, left: station.view === 'plan' ? 400 : 90, right: 420 } : 50, maxZoom: 16, duration: 600,
        })
      },
    }

    const d = {
      vehicle: () => {
        const t = station.telem
        const orbit = station.view === 'orbit' || t?.kind === 'spacecraft'
        const p = orbit && t?.sat ? t.sat : t && t.lat !== null && t.lon !== null ? { lat: t.lat, lon: t.lon } : null
        show(veh, p)
        if (p && t) {
          const e = veh.getElement()
          const kind = orbit && t.sat ? 'sat' : 'rocket'
          if (e.dataset.kind !== kind) {
            e.dataset.kind = kind
            e.querySelector('.glyph')!.innerHTML = kind === 'sat' ? SAT : ROCKET
          }
          e.classList.toggle('lost', !t.connected && !t.sat)
          e.classList.toggle('armed', t.armed)
          e.querySelector('.lbl')!.textContent = kind === 'sat' ? station.orbit?.name ?? '' : t.alt > 5 ? fmtDist(t.alt) : ''
        }
        const l = t?.landing
        show(land, l)
        if (l) land.getElement().querySelector('span')!.textContent = tr('pouso em {s} s', { s: Math.round(l.eta) })
        const x = orbit ? null : t?.impact
        show(hit, x)
        if (x) hit.getElement().querySelector('span')!.textContent = tr('sem paraquedas: {s} s, {v} m/s', { s: Math.round(x.eta), v: Math.round(x.v) })
        const site = station.station?.site
        const to = l ?? (t?.state === 'Landed' ? p : null)
        set('aim', p && !orbit ? fc([
          ...(site ? [line([[site.lon, site.lat], [p.lon, p.lat]], { k: 'site' })] : []),
          ...(l ? [line([[p.lon, p.lat], [l.lon, l.lat]], { k: 'land' })] : []),
          ...(x ? [line([[p.lon, p.lat], [x.lon, x.lat]], { k: 'hit' })] : []),
          ...(station.me && to ? [line([[station.me.lon, station.me.lat], [to.lon, to.lat]], { k: 'me' })] : []),
        ]) : EMPTY)
        if (orbit && t?.sat) set('foot', fc(splitDateline(ring(t.sat, footprint(t.sat.alt_km), 180)).map((c) => line(c))))
        else set('foot', EMPTY)
        show(me, station.me)
        if (p && station.follow && station.view === 'fly' && !map.isMoving() && map.project([p.lon, p.lat]).dist(map.project(map.getCenter())) > 60) map.easeTo({ center: [p.lon, p.lat], duration: 700 })
      },
      track: () => {
        const pts = station.track.filter((p) => p[1] !== 0 || p[2] !== 0).map((p) => [p[2], p[1]] as [number, number])
        set('track', pts.length > 1 && station.telem?.kind !== 'spacecraft' ? fc([line(pts)]) : EMPTY)
      },
      plan: () => {
        const p = station.plan
        const s = station.station
        const on = p && (station.view === 'plan' || station.view === 'fly')
        const full = station.view === 'plan'
        const climb = (station.view === 'plan' || station.view === 'fly') && s?.profile.kind === 'spacecraft' ? station.ascent?.climb : undefined
        set('plan', on ? fc([line(p.track.map((q) => [q.lon, q.lat]))]) : climb ? fc(splitDateline(climb.points.map((q) => [q[4], q[3]])).map((c) => line(c))) : EMPTY)
        const dots = (pts: [number, number][], k: string) => pts.map(([lat, lon]): GeoJSON.Feature => ({ type: 'Feature', properties: { k }, geometry: { type: 'Point', coordinates: [lon, lat] } }))
        set('points', on && full ? fc([...dots(p.points, 'land'), ...dots(p.ballistic?.points ?? [], 'hit')]) : EMPTY)
        const areas: GeoJSON.Feature[] = []
        if (on) {
          const c = { lat: p.center[0], lon: p.center[1] }
          areas.push(poly(ring(c, p.r95), { k: 'r95', label: '95%' }))
          if (full) areas.push(poly(ring(c, p.r50), { k: 'r50', label: '50%' }))
          const b = p.ballistic
          if (b && full) areas.push(poly(ring({ lat: b.center[0], lon: b.center[1] }, b.r95), { k: 'hit', label: tr('sem paraquedas, 95%') }))
        }
        // Onde o primeiro estágio e a coifa voltam: uns 50 km de erro.
        for (const [k, lat, lon] of climb?.drops ?? []) areas.push(poly(ring({ lat, lon }, 50_000), { k: 'hit', label: dropName(k) }))
        if (s?.site && s.launch.safe_radius > 0 && station.view !== 'orbit') areas.push(poly(ring(s.site, s.launch.safe_radius), { k: 'safe', label: tr('área de segurança') }))
        set('areas', fc(areas))
      },
      orbit: () => {
        const on = station.view === 'orbit' || station.telem?.kind === 'spacecraft'
        set('ground', on && station.orbit ? fc(splitDateline(station.orbit.ground.map(([, lat, lon]) => [lon, lat])).map((c) => line(c))) : EMPTY)
      },
      site: () => {
        const s = station.station?.site
        show(pad, s)
        if (s && !centered) {
          centered = true
          map.jumpTo({ center: [s.lon, s.lat], zoom: 14 })
        }
        map.getCanvas().style.cursor = station.picking ? 'crosshair' : ''
        const world = station.view === 'orbit'
        if (loaded) map.setProjection({ type: world && station.settings.world === 'globe' ? 'globe' : 'mercator' })
        if (world && !wasWorld) map.easeTo({ center: [s?.lon ?? 0, 10], zoom: 1.6, duration: 700 })
        else if (!world && wasWorld && s) map.easeTo({ center: [s.lon, s.lat], zoom: 14, duration: 700 })
        wasWorld = world
      },
    }
    draw.current = d

    map.on('click', (e) => {
      if (!station.picking) return
      const was = station.station?.site
      station.config({ site: { lat: +e.lngLat.lat.toFixed(6), lon: +e.lngLat.wrap().lng.toFixed(6), elev: was?.elev ?? 0 } })
      station.set('picking', false)
    })
    map.on('dragstart', () => station.follow && station.view === 'fly' && station.set('follow', false))

    map.on('load', () => {
      for (const id of ['areas', 'points', 'plan', 'ground', 'foot', 'aim', 'track']) map.addSource(id, { type: 'geojson', data: EMPTY })
      const color = (d: string) => ['match', ['get', 'k'], 'safe', '#2fcf5f', 'hit', '#ff5c6c', d] as unknown as string
      map.addLayer({ id: 'areas-f', type: 'fill', source: 'areas', filter: ['!=', ['get', 'k'], 'safe'], paint: { 'fill-color': color('#ffb454'), 'fill-opacity': 0.1 } })
      map.addLayer({ id: 'areas-l', type: 'line', source: 'areas', paint: { 'line-color': color('#ffb454'), 'line-width': 1.8, 'line-dasharray': [3, 2] } })
      map.addLayer({ id: 'points', type: 'circle', source: 'points', paint: { 'circle-radius': 2.6, 'circle-color': color('#ffb454'), 'circle-opacity': 0.75, 'circle-stroke-width': 0.5, 'circle-stroke-color': '#14171c' } })
      map.addLayer({ id: 'plan', type: 'line', source: 'plan', paint: { 'line-color': '#ffffff', 'line-width': 2, 'line-dasharray': [2, 2], 'line-opacity': 0.8 } })
      map.addLayer({ id: 'ground', type: 'line', source: 'ground', paint: { 'line-color': '#ffb454', 'line-width': 2 } })
      map.addLayer({ id: 'foot', type: 'line', source: 'foot', paint: { 'line-color': '#ffffff', 'line-width': 1.2, 'line-opacity': 0.7 } })
      map.addLayer({ id: 'aim', type: 'line', source: 'aim', paint: { 'line-color': ['match', ['get', 'k'], 'me', '#58a6ff', 'land', '#ff8a3d', 'hit', '#ff5c6c', '#ffffff'] as unknown as string, 'line-width': ['match', ['get', 'k'], 'me', 3, 1.5] as unknown as number, 'line-dasharray': [2, 2], 'line-opacity': ['match', ['get', 'k'], 'site', 0.4, 0.9] as unknown as number } })
      map.addLayer({ id: 'track', type: 'line', source: 'track', layout: { 'line-join': 'round', 'line-cap': 'round' }, paint: { 'line-color': '#ff8a3d', 'line-width': 3.5 } })
      map.addLayer({ id: 'areas-t', type: 'symbol', source: 'areas', layout: { 'symbol-placement': 'line', 'text-field': ['get', 'label'], 'text-font': FONT, 'text-size': 11.5, 'symbol-spacing': 350 }, paint: { 'text-color': '#ffffff', 'text-halo-color': 'rgba(10,14,20,0.9)', 'text-halo-width': 1.5 } })
      loaded = true
      d.site(); d.plan(); d.track(); d.orbit(); d.vehicle()
    })
    return () => {
      station.mapApi = null
      draw.current = null
      map.remove()
    }
  }, [])

  return (
    <>
      <div className={`map ${station.view}`} ref={box} />
      {broken && <div className="nomap">{tr('Mapa indisponível: este computador está sem WebGL. O resto da estação funciona.')}</div>}
      <Redraw draw={draw} />
    </>
  )
}

type Draw = { vehicle: () => void; track: () => void; plan: () => void; orbit: () => void; site: () => void }
/** Redesenha cada camada só quando o dado dela muda. */
function Redraw({ draw }: { draw: React.RefObject<Draw | null> }) {
  return <><On ch={['telemetry', 'ui']} f={() => draw.current?.vehicle()} /><On ch={['track', 'ui']} f={() => draw.current?.track()} /><On ch={['plan', 'station', 'ui', 'ascent']} f={() => draw.current?.plan()} /><On ch={['orbit', 'ui']} f={() => draw.current?.orbit()} /><On ch={['station', 'ui']} f={() => draw.current?.site()} /></>
}
function On({ ch, f }: { ch: Parameters<typeof useChannels>; f: () => void }) {
  useChannels(...ch)
  useEffect(f)
  return null
}
