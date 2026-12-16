import { describe, expect, it } from 'vitest'
import { toCsv, toKml } from './export'
import { fmtCount, fmtDist } from './format'
import { setLang } from './i18n'

describe('exportação', () => {
  it('CSV com campo vazio onde não há medida', () => {
    const csv = toCsv([{ t: 1.5, alt: 10, vz: 2, speed: 2, g: 1, tilt: 3, batt: 8.1, loss: 0, lat: null, lon: null, state: 'Boost' }])
    expect(csv.split('\n')[1]).toBe('1.50,Boost,10.0,2.00,2.00,1.00,3.0,8.10,0.0,,')
  })
  it('KML em altitude sobre o mar, sem pontos sem posição, com nome escapado', () => {
    const k = toKml('A & B', [[0, 0, 0, 0, 0], [1, -2, -44, 100, 5]], [{ n: 1, t_ms: 900, t: 0.1, code: 'Apogee', arg: 0, alt: 100, vz: 0, at: 0 }], 40, (c) => c)
    expect(k).toContain('-44.0000000,-2.0000000,140.0')
    expect(k).toContain('A &amp; B')
    expect(k).toContain('Apogee T+0.1 s')
    expect(k).not.toContain('0.0000000,0.0000000')
  })
  it('relógio da contagem', () => {
    setLang('pt')
    expect([600, 59.2, 0.4, 0, -1.5, -3700].map(fmtCount)).toEqual(['T−10:00', 'T−01:00', 'T−00:01', 'T+00:00', 'T+00:01', 'T+1:01:40'])
    expect([850, 2430, 12_340, 185_500].map(fmtDist)).toEqual(['850 m', '2,43 km', '12,3 km', '186 km'])
  })
})
