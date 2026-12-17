import { describe, expect, it } from 'vitest'
import type { AscentMsg, FlightEvent, Plan } from '../types'
import { expectedAt, expectedTrack, progress, sequence } from './ascent'

const ev = (code: string, t: number, alt = 0) => ({ n: 0, t_ms: t * 1000, t, code, arg: 0, alt, vz: 0, at: 0 }) as FlightEvent
const climb = {
  points: [[0, 0, 0.46, 0, 0, 1.4, 0], [10, 2, 0.7, 0, 0, 2, 0.4]],
  marks: [{ t: 0, code: 'Liftoff', alt: 0, v: 0 }, { t: 60, code: 'MaxQ', alt: 10, v: 0 }, { t: 150, code: 'Burnout', alt: 70, v: 0 }, { t: 153, code: 'StageIgnition', alt: 72, v: 0 }, { t: 480, code: 'Orbit', alt: 200, v: 0 }],
} as unknown as AscentMsg['climb']

describe('voo previsto', () => {
  it('interpola entre os pontos e se cala fora do voo', () => {
    const track = expectedTrack(climb, null)
    expect(expectedAt(track, 5)).toEqual({ t: 5, alt: 1000, v: 200, g: 1.7 })
    expect(expectedAt(track, 11)).toBeNull()
    expect(expectedAt(track, null)).toBeNull()
    expect(expectedAt([], 1)).toBeNull()
  })
  it('casa os acontecimentos previstos com os que houve', () => {
    const s = sequence(climb, null, [ev('Armed', -5), ev('Liftoff', 0), ev('Burnout', 152, 71_000)], 61)
    expect(s.map((x) => [x.code, x.at])).toEqual([['Liftoff', 0], ['MaxQ', 61], ['Burnout', 152], ['StageIgnition', null], ['Separation', null]])
    expect(s[2].alt).toBe(71_000)
    expect(progress(s, 153.5)).toBeCloseTo(2.5)
    expect(progress(s, 400)).toBeCloseTo(2.95)
  })
  it('conta o segundo fim de queima em separado e põe a decolagem no foguete', () => {
    const plan = { events: [{ t: 3, code: 'Burnout', alt: 100 }, { t: 3, code: 'Staging', alt: 100 }, { t: 5, code: 'StageIgnition', alt: 200 }, { t: 8, code: 'Burnout', alt: 900 }], track: [] } as unknown as Plan
    const s = sequence(undefined, plan, [ev('Liftoff', 0), ev('Burnout', 3.1)], null)
    expect(s.map((x) => x.at)).toEqual([0, 3.1, null, null])
    expect(progress(sequence(undefined, plan, [], null), null)).toBe(0)
  })
})
