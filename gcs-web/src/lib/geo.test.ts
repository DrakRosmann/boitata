import { describe, expect, it } from 'vitest'
import { bearing, destination, distance, footprint, splitDateline } from './geo'

describe('geo', () => {
  const p = { lat: -2.3733, lon: -44.3964 }
  it('ida e volta', () => {
    const q = destination(p, 60, 12_000)
    expect(distance(p, q)).toBeCloseTo(12_000, 0)
    expect(bearing(p, q)).toBeCloseTo(60, 3)
  })
  it('corta a linha na data, dos dois lados', () => {
    const l = splitDateline([[170, 0], [178, 10], [-174, 20], [-166, 30]])
    expect(l.length).toBe(2)
    expect(l[0].at(-1)![0]).toBe(180)
    expect(l[1][0][0]).toBe(-180)
    expect(l[0].at(-1)![1]).toBeCloseTo(12.5)
    const w = splitDateline([[-178, 0], [174, 8]])
    expect([w[0].at(-1)![0], w[1][0][0]]).toEqual([-180, 180])
  })
  it('alcance visual de 500 km de altura', () => {
    expect(footprint(500) / 1000).toBeCloseTo(2444, -2)
  })
})
