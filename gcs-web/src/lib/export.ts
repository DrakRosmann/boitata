// Exportação do voo: CSV da telemetria e KML do trajeto (abre no Google Earth).

import type { FlightEvent, TrackPoint } from '../types'

export interface Sample { t: number; alt: number; vz: number; speed: number; g: number; tilt: number; batt: number; loss: number; lat: number | null; lon: number | null; state: string }

export function toCsv(s: Sample[]): string {
  const n = (v: number | null, d: number) => (v === null || !Number.isFinite(v) ? '' : v.toFixed(d))
  return ['t_s,estado,altura_m,vel_vertical_ms,velocidade_ms,aceleracao_g,inclinacao_graus,bateria_v,perda_pct,lat,lon',
    ...s.map((x) => [n(x.t, 2), x.state, n(x.alt, 1), n(x.vz, 2), n(x.speed, 2), n(x.g, 2), n(x.tilt, 1), n(x.batt, 2), n(x.loss, 1), n(x.lat, 7), n(x.lon, 7)].join(','))].join('\n') + '\n'
}

const esc = (s: string) => s.replace(/[<>&"]/g, (c) => ({ '<': '&lt;', '>': '&gt;', '&': '&amp;', '"': '&quot;' })[c]!)

/** `elev`: altitude da rampa, porque o KML pede altitude sobre o mar. */
export function toKml(name: string, track: TrackPoint[], events: FlightEvent[], elev: number, label: (c: string) => string): string {
  const pts = track.filter((p) => p[1] !== 0 || p[2] !== 0)
  const coord = (p: TrackPoint) => `${p[2].toFixed(7)},${p[1].toFixed(7)},${(p[3] + elev).toFixed(1)}`
  const marks = events.flatMap((e) => {
    if (e.t === null || !pts.length) return []
    const at = e.t_ms / 1000
    const p = pts.reduce((a, b) => (Math.abs(b[0] - at) < Math.abs(a[0] - at) ? b : a))
    return [`<Placemark><name>${esc(label(e.code))} T+${e.t.toFixed(1)} s</name><Point><altitudeMode>absolute</altitudeMode><coordinates>${coord(p)}</coordinates></Point></Placemark>`]
  })
  return `<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2"><Document><name>${esc(name)}</name>
<Style id="v"><LineStyle><color>ff3d8aff</color><width>3</width></LineStyle><PolyStyle><color>403d8aff</color></PolyStyle></Style>
<Placemark><name>${esc(name)}</name><styleUrl>#v</styleUrl><LineString><extrude>1</extrude><altitudeMode>absolute</altitudeMode><coordinates>
${pts.map(coord).join('\n')}
</coordinates></LineString></Placemark>
${marks.join('\n')}
</Document></kml>
`
}

export function download(name: string, text: string, type: string) {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(new Blob([text], { type }))
  a.download = name
  a.click()
  setTimeout(() => URL.revokeObjectURL(a.href), 10_000)
}
