import { describe, expect, it } from 'vitest'
import type { V3 } from './astro'
import { dockChecks, euler, fromAxes, lvlh, qangle, qinv, qmul, qturn, rotate, seen, toward } from './attitude'

const near = (a: number[], b: number[], d = 6) => a.forEach((x, i) => expect(x).toBeCloseTo(b[i], d))

describe('atitude', () => {
  it('positivo é nariz para cima, para a direita e asa direita para baixo', () => {
    const up = rotate(qturn([0, 10, 0]), [1, 0, 0])
    expect(up[2]).toBeLessThan(0)
    expect(euler(qturn([0, 10, 0])).pitch).toBeCloseTo(10)
    const right = rotate(qturn([0, 0, 10]), [1, 0, 0])
    expect(right[1]).toBeGreaterThan(0)
    expect(euler(qturn([0, 0, 10])).yaw).toBeCloseTo(10)
    expect(rotate(qturn([10, 0, 0]), [0, 1, 0])[2]).toBeGreaterThan(0)
    expect(euler(qturn([10, 0, 0])).roll).toBeCloseTo(10)
  })
  it('horizonte local', () => {
    const q = lvlh({ r: [6800, 0, 0], v: [0.1, 5, 5.8] })
    near(rotate(q, [0, 0, 1]), [-1, 0, 0])
    const x = rotate(q, [1, 0, 0])
    expect(x[0]).toBeCloseTo(0)
    expect(x[1] / x[2]).toBeCloseTo(5 / 5.8)
    // Alinhada com ele, tudo zero; 15° de rolagem aparecem como 15° de rolagem.
    expect(Math.abs(seen(q, q).pitch)).toBeLessThan(1e-9)
    const a = seen(q, qmul(q, qturn([15, 0, 0])))
    near([a.roll, a.pitch, a.yaw], [15, 0, 0])
  })
  it('ida e volta dos eixos, em qualquer canto', () => {
    for (const v of [[170, 10, 5], [5, 175, -20], [0, 20, 179], [30, -40, 50]] as V3[]) {
      const q = qturn(v)
      expect(qangle(q, fromAxes(rotate(q, [1, 0, 0]), rotate(q, [0, 1, 0]), rotate(q, [0, 0, 1])))).toBeLessThan(1e-4)
      near(rotate(qinv(q), rotate(q, [1, 2, 3])), [1, 2, 3])
    }
  })
  it('meio do caminho, pelo lado mais curto', () => {
    const b = qturn([0, 0, 20]), neg = b.map((c) => -c) as typeof b
    expect(euler(toward([1, 0, 0, 0], b, 0.5)).yaw).toBeCloseTo(10, 3)
    expect(euler(toward([1, 0, 0, 0], neg, 0.5)).yaw).toBeCloseTo(10, 3)
  })
  it('o que falta para acoplar', () => {
    const good = dockChecks({ pos: [5, 0.05, -0.05], vel: [0.08, 0.01, 0], angles: { roll: 1, pitch: -0.5, yaw: 0.5 } })
    expect(good.every((c) => c.ok)).toBe(true)
    const bad = dockChecks({ pos: [5, 1, 0], vel: [0.5, 0.2, 0], angles: { roll: 9, pitch: 6, yaw: 0 } })
    expect(bad.some((c) => c.ok)).toBe(false)
    // Parada ou se afastando, não vai encostar.
    expect(dockChecks({ pos: [5, 0, 0], vel: [0, 0, 0], angles: { roll: 0, pitch: 0, yaw: 0 } })[1].ok).toBe(false)
  })
})
