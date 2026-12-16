// Texturas dos astros para a vista 3D. A Terra usa as mesmas imagens do mapa, guardadas junto com
// elas; sem rede, um desenho dos continentes. Lua, Marte, Vênus e Sol são desenhados na hora: dão a
// cor de cada um, não o relevo de verdade.

import { CanvasTexture, SRGBColorSpace } from 'three'
import type { BodyId } from './astro'
import { tileBytes } from './tiles'

const W = 2048, H = 1024
const canvas = (w: number, h: number) => Object.assign(document.createElement('canvas'), { width: w, height: h })

function texture(c: HTMLCanvasElement) {
  const t = new CanvasTexture(c)
  t.colorSpace = SRGBColorSpace
  t.anisotropy = 4
  return t
}

const random = (seed: number) => () => ((seed = (seed * 16_807) % 2_147_483_647) / 2_147_483_647)

async function drawnEarth() {
  const c = canvas(W, H), g = c.getContext('2d')!
  g.fillStyle = '#123a63'
  g.fillRect(0, 0, W, H)
  const land = (await import('../assets/land.json')).default as unknown as [number, number][][]
  for (const ring of land) {
    const lat = ring.reduce((m, p) => m + p[1], 0) / ring.length
    g.fillStyle = lat < -60 || lat > 72 ? '#d9e2ea' : Math.abs(lat) < 33 ? '#5b6f3c' : '#4d6240'
    g.beginPath()
    ring.forEach(([x, y], i) => g[i ? 'lineTo' : 'moveTo'](((x + 180) / 360) * W, ((90 - y) / 180) * H))
    g.fill()
  }
  return c
}

/** Monta os tiles do zoom 3 (Mercator) e reprojeta para latitude e longitude. */
async function photoEarth() {
  const z = 3, n = 2 ** z, m = canvas(n * 256, n * 256), g = m.getContext('2d')!
  let got = 0
  await Promise.all(Array.from({ length: n * n }, async (_, i) => {
    try {
      const bmp = await createImageBitmap(new Blob([await tileBytes({ z, x: i % n, y: Math.floor(i / n) })]))
      g.drawImage(bmp, (i % n) * 256, Math.floor(i / n) * 256, 256, 256)
      got++
    } catch { /* sem rede: fica o desenho */ }
  }))
  if (got < n * n) return null
  const c = canvas(W, H), o = c.getContext('2d')!
  for (let y = 0; y < H; y++) {
    const lat = Math.max(-85, Math.min(85, 90 - ((y + 0.5) / H) * 180)) * Math.PI / 180
    const v = (1 - Math.log(Math.tan(lat) + 1 / Math.cos(lat)) / Math.PI) / 2
    o.drawImage(m, 0, Math.min(m.height - 1, v * m.height), m.width, 1, 0, y, W, 1)
  }
  return c
}

const LOOK: Record<'moon' | 'mars' | 'venus', { base: string; dark: string; light: string; blobs: number; craters: number }> = {
  moon: { base: '#8d8b88', dark: '#5f5f62', light: '#b9b6b0', blobs: 26, craters: 420 },
  mars: { base: '#a9603a', dark: '#6d3d2a', light: '#c98a5c', blobs: 46, craters: 130 },
  venus: { base: '#cdb07a', dark: '#b08f58', light: '#e6d3a6', blobs: 0, craters: 0 },
}
function drawnBody(b: 'moon' | 'mars' | 'venus') {
  const c = canvas(1024, 512), g = c.getContext('2d')!, q = LOOK[b], rnd = random(b.length * 977 + 5)
  g.fillStyle = q.base
  g.fillRect(0, 0, 1024, 512)
  const spot = (color: string, r: number, alpha: number) => {
    const x = rnd() * 1024, lat = Math.asin(2 * rnd() - 1), y = 256 - (lat / Math.PI) * 512
    // Perto dos polos a projeção estica na horizontal.
    const k = 1 / Math.max(0.15, Math.cos(lat))
    g.globalAlpha = alpha
    for (const dx of [-1024, 0, 1024]) {
      g.beginPath()
      g.ellipse(x + dx, y, r * k, r, 0, 0, 7)
      g.fillStyle = color
      g.fill()
    }
  }
  g.filter = 'blur(6px)'
  for (let i = 0; i < q.blobs; i++) spot(q.dark, 14 + rnd() * 46, 0.35)
  if (b === 'venus') for (let y = 0; y < 512; y += 9) { g.globalAlpha = 0.25 + 0.2 * rnd(); g.fillStyle = rnd() < 0.5 ? q.dark : q.light; g.fillRect(0, y, 1024, 12) }
  g.filter = 'none'
  for (let i = 0; i < q.craters; i++) { const r = 1 + rnd() ** 4 * 10; spot(q.light, r, 0.25); spot(q.dark, r * 0.7, 0.25) }
  g.globalAlpha = 1
  if (b === 'mars') { g.filter = 'blur(3px)'; g.fillStyle = '#eee6de'; g.fillRect(0, 0, 1024, 16); g.fillRect(0, 500, 1024, 12) }
  return c
}

const made = new Map<string, CanvasTexture>()
/** Textura do astro; `better` chega depois, quando há uma melhor. */
export function bodyTexture(b: BodyId, better: (t: CanvasTexture) => void): CanvasTexture | null {
  if (b === 'sun') return null
  const old = made.get(b)
  if (old) return old
  if (b !== 'earth') {
    const t = texture(drawnBody(b))
    made.set(b, t)
    return t
  }
  let photo = false
  void drawnEarth().then((c) => { if (!photo) { const t = texture(c); made.set('earth', t); better(t) } })
  void photoEarth().then((c) => { if (c) { photo = true; const t = texture(c); made.set('earth', t); better(t) } }).catch(() => {})
  return null
}
