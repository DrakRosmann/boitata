// Câmera de fora da nave, na reentrada e no pouso na Lua. É só conta: a vista 3D e as marcas
// desenhadas por cima dela usam a mesma.

import { add, cross, dot, mul, sub, unit, type V3 } from './astro'
import { fromAxes, qinv, rotate, type Quat } from './attitude'
import { ground } from './moon-ground'
import type { Live } from './pilot'

export interface Eye { pos: V3; q: Quat }

/** Câmera em `pos` olhando para `to`, com `up` para cima. Eixos de nave: x para onde olha, z para baixo. */
export function lookAt(pos: V3, to: V3, up: V3): Eye {
  const x = unit(sub(to, pos)), y = unit(cross(x, up))
  return { pos, q: fromAxes(x, y, cross(x, y)) }
}

/** Velocidade em relação ao ar, km/s. */
export const airspeed = (s: { r: V3; v: V3 }): V3 => sub(s.v, cross([0, 0, 7.292_115_9e-5], s.r))

/** Inclinação da sustentação, graus: positiva puxa para a direita do caminho. */
export function bank(q: Quat, s: { r: V3; v: V3 }): number {
  const va = unit(airspeed(s)), up = unit(sub(s.r, mul(va, dot(s.r, va)))), lift = rotate(q, [0, 0, -1])
  return (Math.atan2(dot(lift, cross(va, up)), dot(lift, up)) * 180) / Math.PI
}

export class Chase {
  private side: V3 | null = null
  private open = 0

  /** Câmera deste quadro, com a nave na origem, em metros. `dt` em segundos. */
  eye(l: Live, dt: number): Eye {
    if (l.land) {
      const g = l.land, at = (f: number, r: number, u: number) => rotate(g.q, [f, r, -u])
      // Atrás e acima; perto do chão, sobe para não entrar numa borda de cratera.
      const floor = ground(-g.x - 24, -g.y + 8) - ground(-g.x, -g.y) - g.h
      return lookAt(at(-24, 8, Math.max(8.5, floor + 4)), at(10, 0, Math.max(-3, Math.min(2.5, g.h * 0.02 - 3))), at(0, 0, 1))
    }
    const up = unit(l.state.r), va = airspeed(l.state), flat = sub(va, mul(up, dot(va, up)))
    // De lado, parada em relação ao caminho; quando ele fica em pé, continua onde estava.
    const side = Math.hypot(...flat) > 0.05 ? unit(cross(flat, up)) : this.side ?? unit(cross([0, 0, 1], up))
    this.side = side
    const want = l.entry?.mains ? 2 : l.chute ? 1 : 0
    this.open += (want - this.open) * (1 - Math.exp(-dt / 1.2))
    const k = this.open, fwd = cross(up, side)
    const far = k < 1 ? 13 + k * 39 : 52 + (k - 1) * 56, high = k < 1 ? k * 12 : 12 + (k - 1) * 11
    return lookAt(add(add(mul(side, far * 0.82), mul(fwd, far * (k > 0.5 ? 0.25 : 0.42))), mul(up, 3.5 + k * 3)), add(mul(up, high), mul(fwd, k > 0.5 ? 0 : -2.5)), up)
  }
}

/** Onde um ponto (m, com a nave na origem) aparece na tela, em pixels a partir do meio; `null`, atrás da câmera. */
export function project(e: Eye, p: V3, fov: number, h: number): [number, number] | null {
  const d = rotate(qinv(e.q), sub(p, e.pos))
  if (d[0] <= 0.1) return null
  const k = h / 2 / Math.tan((fov * Math.PI) / 360)
  return [(d[1] / d[0]) * k, (d[2] / d[0]) * k]
}
