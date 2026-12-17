// O chão do lugar de pouso na Lua: a mesma conta e o mesmo arquivo de bridge/src/lander.rs.

import site from '../assets/moon-site.json'

const CRATERS = site.craters as [number, number, number, number][]

/** Altura, m, a tantos metros à frente e à direita do alvo. */
export function ground(x: number, y: number) {
  if (Math.abs(x) > 6000 || Math.abs(y) > 6000) return 0
  const fade = Math.max(0, 1 - Math.hypot(x, y) / 6000)
  let h = (Math.sin(x / 97) * Math.cos(y / 121) * 1.1 + Math.sin((x + 2 * y) / 260) * 2.2) * fade
  for (const [cx, cy, r, d] of CRATERS) {
    const k = Math.hypot(x - cx, y - cy) / r
    if (k < 1) h += -d * (1 - k * k) + 0.22 * d * k * k
    else if (k < 3) h += 0.22 * d * Math.exp(-(k - 1) * 3.2)
  }
  return h
}
