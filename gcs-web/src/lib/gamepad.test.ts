import { describe, expect, it } from 'vitest'
import { curve, PadReader, type Handler } from './gamepad'

const pad = (axes: number[], buttons: Record<number, number> = {}) => ({
  id: 'controle', connected: true, axes: [...axes, 0, 0, 0, 0].slice(0, 4),
  buttons: Array.from({ length: 17 }, (_, i) => ({ value: buttons[i] ?? 0, pressed: (buttons[i] ?? 0) > 0.5, touched: false })),
}) as unknown as Gamepad

function bench() {
  const got: [string, unknown][] = [], r = new PadReader()
  const h: Handler = { push: (v) => got.push(['push', v]), spin: (v) => got.push(['spin', v]), press: (p) => got.push(['press', p]) }
  let t = 1000
  const run = (p: Gamepad | null, ms: number) => { let id: string | null = null; for (const end = t + ms; t < end; t += 16) id = r.tick([null, p], t, h); return id }
  return { got, run }
}

describe('controle de videogame', () => {
  it('folga no meio e fim de curso inteiro', () => {
    expect([curve(0.1), curve(-0.13), curve(1), curve(-1)]).toEqual([0, 0, 1, -1])
    expect(curve(0.5)).toBeLessThan(0.3)
  })
  it('soma o que se empurra entre um pedido e outro', () => {
    const { got, run } = bench()
    expect(run(pad([1, 0], { 7: 1 }), 2000)).toBe('controle')
    const sum = got.reduce((a, [, v]) => a.map((x, i) => x + (v as number[])[i]), [0, 0, 0])
    // Dois segundos de gatilho e analógico no fim; poucos pedidos, porque o rádio é lento.
    expect(sum[0]).toBeGreaterThan(1.6)
    expect(sum[0]).toBeLessThan(2.1)
    expect(sum[1]).toBeCloseTo(sum[0])
    expect(sum[2]).toBe(0)
    expect(got.length).toBeLessThan(11)
  })
  it('giro só quando muda, e zero ao soltar ou desligar', () => {
    const { got, run } = bench()
    run(pad([0, 0, 1, 0]), 1000)
    expect(got).toEqual([['spin', [0, 0, 1]]])
    run(pad([0, 0, 0, 0]), 500)
    expect(got[1]).toEqual(['spin', [0, 0, 0]])
    run(pad([0, 0, 0, 1]), 500)
    expect(run(null, 100)).toBe(null)
    expect(got.slice(2)).toEqual([['spin', [0, 1, 0]], ['spin', [0, 0, 0]]])
  })
  it('cada aperto conta uma vez', () => {
    const { got, run } = bench()
    run(pad([], { 0: 1 }), 1000)
    run(pad([]), 100)
    run(pad([], { 0: 1, 3: 1 }), 300)
    expect(got.map(([, v]) => v)).toEqual(['stop', 'stop', 'port'])
  })
})
