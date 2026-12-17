import { describe, expect, it } from 'vitest'
import { add, cross, dot, mul, sub, unit, type V3 } from './astro'
import { fromAxes } from './attitude'
import { bank, lookAt, project } from './chase'
import { ground } from './moon-ground'

describe('vista de fora', () => {
  it('o alvo da câmera fica no meio da tela, o que está acima sobe', () => {
    const e = lookAt([10, 0, 0], [0, 0, 0], [0, 0, 1])
    const [x, y] = project(e, [0, 0, 0], 50, 800)!
    expect(Math.hypot(x, y)).toBeLessThan(1e-9)
    expect(project(e, [0, 0, 1], 50, 800)![1]).toBeLessThan(0)
    // Olhando para −x, +y fica à direita.
    expect(project(e, [0, 1, 0], 50, 800)![0]).toBeGreaterThan(0)
    expect(project(e, [20, 0, 0], 50, 800)).toBe(null)
  })
  it('inclinação da sustentação: zero para cima, positiva para a direita', () => {
    const s = { r: [6450, 0, 0] as V3, v: [0, 7.8, 0] as V3 }
    const va = unit([0, 7.8 - 6450 * 7.292_115_9e-5, 0]), up: V3 = [1, 0, 0], right = cross(va, up)
    for (const [deg, side] of [[0, 0], [60, 1], [-90, -1]]) {
      const a = (deg * Math.PI) / 180, lift = add(mul(up, Math.cos(a)), mul(right, Math.sin(a))), x = mul(va, -1), z = mul(lift, -1)
      expect(bank(fromAxes(x, cross(z, x), z), s)).toBeCloseTo(deg, 6)
      expect(Math.sign(Math.round(dot(sub(lift, up), right) * 1e6))).toBe(side)
    }
  })
  // Os mesmos números estão em bridge/src/lander.rs: o chão desenhado é o chão em que se pousa.
  it('o chão da Lua é o mesmo do simulador', () => {
    for (const [x, y, h] of [[0, 0, 0.3731], [-420, 70, -26.3582], [150, -100, -11.7582], [-900, 300, -14.1782], [7000, 0, 0]]) expect(ground(x, y)).toBeCloseTo(h, 3)
  })
})
