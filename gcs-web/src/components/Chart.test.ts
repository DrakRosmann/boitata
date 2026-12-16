import { describe, expect, it } from 'vitest'
import { thin, ticks } from './Chart'

describe('gráfico', () => {
  it('afinar não perde o pico', () => {
    const p = Array.from({ length: 10_000 }, (_, i) => [i, i === 4321 ? 99 : Math.sin(i)] as [number, number])
    const t = thin(p, 100)
    expect(t.length).toBeLessThanOrEqual(200)
    expect(Math.max(...t.map((x) => x[1]))).toBe(99)
    expect(t.every((x, i) => !i || x[0] >= t[i - 1][0])).toBe(true)
  })
  it('divisões redondas', () => {
    expect(ticks(0, 1700, 4)).toEqual([0, 500, 1000, 1500])
    expect(ticks(-3, 3, 3)).toEqual([-2, 0, 2])
  })
})
