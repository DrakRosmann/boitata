// Contas no globo (grande círculo).

import type { LatLon } from '../types'

const R = 6_371_000
const rad = (d: number) => (d * Math.PI) / 180
const deg = (r: number) => (r * 180) / Math.PI

/** Distância em metros (haversine). */
export function distance(a: LatLon, b: LatLon): number {
  const h = Math.sin(rad(b.lat - a.lat) / 2) ** 2 + Math.cos(rad(a.lat)) * Math.cos(rad(b.lat)) * Math.sin(rad(b.lon - a.lon) / 2) ** 2
  return 2 * R * Math.asin(Math.min(1, Math.sqrt(h)))
}

/** Rumo verdadeiro inicial de a para b, 0–360°. */
export function bearing(a: LatLon, b: LatLon): number {
  const la1 = rad(a.lat), la2 = rad(b.lat), dl = rad(b.lon - a.lon)
  return (deg(Math.atan2(Math.sin(dl) * Math.cos(la2), Math.cos(la1) * Math.sin(la2) - Math.sin(la1) * Math.cos(la2) * Math.cos(dl))) + 360) % 360
}

/** Ponto a `d` metros de `p` no rumo `brg`. */
export function destination(p: LatLon, brg: number, d: number): LatLon {
  const la1 = rad(p.lat), b = rad(brg), x = d / R
  const la2 = Math.asin(Math.sin(la1) * Math.cos(x) + Math.cos(la1) * Math.sin(x) * Math.cos(b))
  const lo2 = rad(p.lon) + Math.atan2(Math.sin(b) * Math.sin(x) * Math.cos(la1), Math.cos(x) - Math.sin(la1) * Math.sin(la2))
  return { lat: deg(la2), lon: ((deg(lo2) + 540) % 360) - 180 }
}

/** Círculo de raio `r` metros, como anel de [lon, lat]. */
export function ring(c: LatLon, r: number, steps = 96): [number, number][] {
  return Array.from({ length: steps + 1 }, (_, i) => {
    const p = destination(c, (i / steps) * 360, r)
    return [p.lon, p.lat]
  })
}

/** Corta uma linha [lon, lat] onde ela cruza a data (senão o mapa risca o mundo inteiro). */
export function splitDateline(pts: [number, number][]): [number, number][][] {
  const out: [number, number][][] = [[]]
  for (const p of pts) {
    const cur = out[out.length - 1]
    const last = cur[cur.length - 1]
    if (last && Math.abs(p[0] - last[0]) > 180) {
      const to = p[0] < last[0] ? p[0] + 360 : p[0] - 360
      const edge = to > last[0] ? 180 : -180
      const k = (edge - last[0]) / (to - last[0] || 1)
      const lat = last[1] + (p[1] - last[1]) * k
      cur.push([edge, lat])
      out.push([[-edge, lat], p])
    } else cur.push(p)
  }
  return out.filter((l) => l.length > 1)
}

/** Raio no chão de onde a nave aparece acima do horizonte, m. */
export const footprint = (alt_km: number) => R * Math.acos(6371 / (6371 + Math.max(1, alt_km)))
