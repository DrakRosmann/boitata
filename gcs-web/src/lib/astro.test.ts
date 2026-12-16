import { describe, expect, it } from 'vitest'
import * as A from './astro'

const { BODY, DAY, norm, sub, dot } = A
const LEO = A.fromElements(400, 400, 51.6, 40, 0, 10)
const T0 = Date.UTC(2026, 11, 16, 12)

describe('efemérides', () => {
  it('os mesmos números do simulador (bridge/src/astro.rs)', () => {
    const want = { moon: [382012.655772, -93204.548271, -24930.610129], mars: [-143283999.60127, 53114338.878276, 31216077.314719] }
    for (const b of ['moon', 'mars'] as const) expect(norm(sub(A.position(b, T0), want[b] as A.V3)) / norm(want[b] as A.V3)).toBeLessThan(1e-9)
  })
  it('Lua do exemplo do Meeus (12/4/1992, 0h TD)', () => {
    // λ 133,1627°, β −3,2291°, Δ 368 409,7 km, na data: desfaz a precessão fixa em 2027.
    const r = A.moon(Date.UTC(1992, 3, 12) - 59_000)
    expect(Math.abs(norm(r) - 368_409.7)).toBeLessThan(600)
    const e = 23.44 * Math.PI / 180
    const y = r[1] * Math.cos(e) + r[2] * Math.sin(e), z = -r[1] * Math.sin(e) + r[2] * Math.cos(e)
    const lon = Math.atan2(y, r[0]) * 180 / Math.PI - 1.3972 * (0.27 + 0.0773)
    expect(Math.abs(lon - 133.1627)).toBeLessThan(0.1)
    expect(Math.abs(Math.asin(z / norm(r)) * 180 / Math.PI + 3.2291)).toBeLessThan(0.05)
  })
  it('Sol e Marte nas distâncias conhecidas', () => {
    // Periélio da Terra em 3/1/2026: 147,10 milhões de km. Oposição de Marte em 16/1/2025: 96,1 milhões em 12/1.
    expect(Math.abs(norm(A.position('sun', Date.UTC(2026, 0, 3, 17))) / 1e6 - 147.1)).toBeLessThan(0.05)
    expect(Math.abs(norm(A.position('mars', Date.UTC(2025, 0, 12, 14))) / 1e6 - 96.08)).toBeLessThan(0.15)
  })
})

describe('órbitas', () => {
  it('elementos de ida e volta', () => {
    const e = A.elements(A.fromElements(300, 35_786, 27, 120, 178, 33))
    for (const [x, y] of [[e.pe, 300], [e.ap, 35_786], [e.inc, 27], [e.raan, 120], [e.argp, 178], [e.nu, 33]]) expect(x).toBeCloseTo(y, 4)
    expect(A.elements(LEO).period / 60).toBeCloseTo(92.4, 0)
  })
  it('Kepler volta ao mesmo lugar e bate com o integrador', () => {
    const s = A.fromElements(500, 9000, 30, 0, 0, 0), P = A.elements(s).period
    expect(norm(sub(A.kepler(s, P, BODY.earth.mu).r, s.r))).toBeLessThan(1e-3)
    // Sem J2 não dá para comparar em órbita baixa; longe da Terra, por pouco tempo, dá.
    const far = A.fromElements(150_000, 160_000, 20, 0, 0, 0)
    const k = A.kepler(far, 3600, BODY.earth.mu).r, n = A.propagate(far, T0, T0 + 3_600_000).at(-1)!.r
    expect(norm(sub(k, n))).toBeLessThan(100)
  })
  it('o plano gira com o achatamento da Terra', () => {
    // −5,0° por dia a 400 km e 51,6°; a heliossíncrona de 600 km e 97,8° anda 0,986° por dia.
    const rate = (s: A.State) => { const e = A.propagate(s, T0, T0 + DAY).at(-1)!; return ((A.elements(e).raan - A.elements(s).raan + 540) % 360) - 180 }
    expect(rate(LEO)).toBeCloseTo(-5.0, 0)
    expect(Math.abs(rate(A.fromElements(600, 600, 97.79, 40, 0, 0)) - 0.986)).toBeLessThan(0.05)
  })
  it('Lambert acha a órbita de onde os pontos vieram', () => {
    const s = A.fromElements(500, 30_000, 35, 10, 20, 5)
    for (const dt of [1800, 9000]) {
      const e = A.kepler(s, dt, BODY.earth.mu)
      const [v1, v2] = A.lambert(s.r, e.r, dt, BODY.earth.mu, A.cross(s.r, s.v))!
      expect(norm(sub(v1, s.v))).toBeLessThan(1e-4)
      expect(norm(sub(v2, e.v))).toBeLessThan(1e-4)
    }
  })
})

describe('manobras', () => {
  it('eixos: progrado, normal e radial para fora', () => {
    const [p, n, o] = A.frame(LEO)
    expect(dot(p, A.unit(LEO.v))).toBeCloseTo(1)
    expect(dot(o, A.unit(LEO.r))).toBeCloseTo(1, 5)
    expect(dot(n, A.cross(LEO.r, LEO.v))).toBeGreaterThan(0)
    const dv: A.V3 = [12, -7, 30]
    A.toNode(sub(A.burn(LEO, LEO, dv).v, LEO.v), LEO).forEach((x, i) => expect(x).toBeCloseTo(dv[i], 6))
  })
  it('Hohmann de 400 km para geoestacionária', () => {
    const nodes = A.hohmann(LEO, T0, 35_786)
    // Valores de livro: 2398 e 1457 m/s.
    expect(Math.abs(norm(nodes[0].dv) - 2398)).toBeLessThan(15)
    expect(Math.abs(norm(nodes[1].dv) - 1457)).toBeLessThan(15)
    const f = A.fly({ t0: T0, ...LEO, nodes })
    const e = f.nodes[1].after
    expect(e.e).toBeLessThan(0.001)
    expect(Math.abs(e.pe - 35_786)).toBeLessThan(100)
    expect((nodes[1].t - nodes[0].t) / 3_600_000).toBeCloseTo(5.3, 1)
  })
  it('abaixa a órbita também', () => {
    const f = A.fly({ t0: T0, ...A.fromElements(1500, 1500, 60, 0, 0, 0), nodes: A.hohmann(A.fromElements(1500, 1500, 60, 0, 0, 0), T0, 500) })
    expect(Math.abs(f.nodes[1].after.ap - 500)).toBeLessThan(25)
    expect(Math.abs(f.nodes[1].after.pe - 500)).toBeLessThan(25)
  })
  it('apogeu de GTO: plano e altura numa queima só', () => {
    const gto = A.fromElements(250, 35_786, 7, 30, 178, 5)
    const p = A.nextAt(gto, T0, 'node')
    const dv = A.plane(p, 0, 35_786)
    const e = A.elements(A.burn(p, p, dv))
    // De 7°, uns 1,5 km/s.
    expect(Math.abs(norm(dv) - 1500)).toBeLessThan(40)
    expect(e.inc).toBeLessThan(0.1)
    expect(Math.abs(e.ap - 35_786)).toBeLessThan(150)
  })
  it('geoestacionária a partir da órbita baixa e da de transferência', () => {
    for (const [s, n, total] of [[LEO, 2, 4830], [A.fromElements(250, 35_786, 6, 30, 178, 5), 1, 1495]] as const) {
      const nodes = A.toGeo(s, T0), e = A.fly({ t0: T0, ...s, nodes }).nodes.at(-1)!.after
      expect(nodes.length).toBe(n)
      expect(e.inc).toBeLessThan(0.2)
      expect(Math.abs(e.ap - 35_786)).toBeLessThan(450)
      expect(Math.abs(e.pe - 35_786)).toBeLessThan(450)
      // De 51,6° a conta de livro dá uns 4,8 km/s.
      expect(Math.abs(nodes.reduce((m, x) => m + norm(x.dv), 0) - total)).toBeLessThan(120)
    }
  })
  it('muda a inclinação no cruzamento do equador', () => {
    const p = A.nextAt(LEO, T0, 'node')
    const e = A.elements(A.burn(p, p, A.plane(p, 45)))
    expect(e.inc).toBeCloseTo(45, 2)
    expect(Math.abs(e.pe - A.elements(p).pe)).toBeLessThan(1)
  })
  it('queima que derruba termina na atmosfera', () => {
    const f = A.fly({ t0: T0, ...LEO, nodes: [{ t: T0 + 600_000, dv: [-150, 0, 0] }] })
    expect(f.end?.kind).toBe('entry')
    expect(f.end!.body).toBe('earth')
    expect(f.end!.v).toBeGreaterThan(7.6)
  })
  it('propelente pela equação do foguete', () => {
    const c = A.burnCost(1000, 100, 22, 225)
    expect(c.used).toBeCloseTo(100 * (1 - Math.exp(-1000 / (225 * 9.80665))), 6)
    expect(A.deltaV(100 - c.used, c.used, 225)).toBeCloseTo(1000, 6)
    expect(c.seconds).toBeCloseTo((c.used * 225 * 9.80665) / 22, 6)
  })
})

describe('estágios', () => {
  const st = (dry_kg: number, prop_kg: number, isp_s: number) => ({ dry_kg, prop_kg, engine: { name: '', thrust_n: 1000, isp_s } })
  it('uma queima grande passa de um estágio para o outro', () => {
    const g = 9.80665, two = [st(10, 90, 300), st(5, 20, 300)]
    const total = 300 * g * (Math.log(225 / 135) + Math.log(125 / 105))
    const b = A.budget(100, two, [1600, 100])
    expect(b.total).toBeCloseTo(total, 6)
    expect(b.left).toBeCloseTo(total - 1700, 6)
    expect(b.spent[0].stage).toBe(1)
    expect(b.spent[0].used).toBeGreaterThan(90)
    const c = A.budget(100, two, [5000])
    expect(c.spent[0].short).toBeCloseTo(5000 - total, 6)
    expect(c.left).toBeCloseTo(0, 6)
    expect(A.budget(100, [], [10]).spent[0].short).toBe(10)
  })
})

describe('Lua', () => {
  it('correção no meio do caminho e freada na chegada', () => {
    const t = A.toMoon({ alt: 200, inc: 28.5, t: T0 }, { pe: 100, ap: null })!
    // Erro de 3 m/s na saída: passa longe; um dia depois, uma correção pequena resolve.
    const off = { ...t.plan, nodes: [{ ...t.plan.nodes[0], dv: [t.plan.nodes[0].dv[0] + 3, 0, 0] as A.V3 }, { t: t.depart + DAY, dv: [0, 0, 0] as A.V3 }] }
    expect(Math.abs((A.fly(off, 'moon').approaches[0]?.alt ?? 1e6) - 100)).toBeGreaterThan(500)
    const dv = A.correct(off, 1, 'moon', 100)
    expect(dv).not.toBeNull()
    expect(norm(dv!)).toBeLessThan(100)
    const fixed = { ...off, nodes: [off.nodes[0], { ...off.nodes[1], dv: dv! }] }
    const n = A.brake(fixed, 'moon', 100)!
    const f = A.fly({ ...fixed, nodes: [...fixed.nodes, n] }, 'moon')
    expect(f.nodes[2].after.e).toBeLessThan(0.02)
    expect(Math.abs(f.nodes[2].after.pe - 100)).toBeLessThan(15)
  }, 60_000)

  const check = (t: A.Transfer | null, pe: number, orbit: boolean) => {
    expect(t).not.toBeNull()
    const f = A.fly(t!.plan, 'moon')
    expect(t!.dvOut).toBeGreaterThan(3000)
    expect(t!.dvOut).toBeLessThan(3250)
    expect(Math.abs(f.approaches.find((a) => a.body === 'moon')!.alt - pe)).toBeLessThan(5)
    expect(f.end).toBeNull()
    if (orbit) {
      expect(f.nodes[1].body).toBe('moon')
      expect(f.nodes[1].after.e).toBeLessThan(0.02)
      expect(Math.abs(f.nodes[1].after.pe - pe)).toBeLessThan(10)
      expect(f.legs.at(-1)!.body).toBe('moon')
      expect(t!.dvIn).toBeGreaterThan(750)
      expect(t!.dvIn).toBeLessThan(1050)
    }
  }
  it('acerta a mira depois de mexer na saída', () => {
    const t = A.toMoon({ state: LEO, t: T0 }, { pe: 100, ap: null })!
    const n = t.plan.nodes[0]
    for (const [d, dt] of [[22, 0], [-8, 0], [0, 60_000], [0, -40_000]]) {
      const plan = { ...t.plan, nodes: [{ t: n.t + dt, dv: [n.dv[0] + d, n.dv[1], n.dv[2]] as A.V3 }] }
      const dv = A.correct(plan, 0, 'moon', 100)
      expect(dv, `${d} ${dt}`).not.toBeNull()
      expect(norm(sub(dv!, n.dv))).toBeLessThan(450)
      expect(Math.abs(A.fly({ ...plan, nodes: [{ t: n.t + dt, dv: dv! }] }, 'moon').approaches[0].alt - 100)).toBeLessThan(5)
    }
  }, 60_000)
  it('da órbita em que a nave está, esperando o plano', () => {
    const t = A.toMoon({ state: LEO, t: T0 }, { pe: 100, ap: 100 })
    check(t, 100, true)
    expect(t!.depart).toBeGreaterThan(T0)
  }, 60_000)
  it('de uma órbita de estacionamento livre, só de passagem', () => check(A.toMoon({ alt: 200, inc: 28.5, t: T0 }, { pe: 300, ap: null }), 300, false), 60_000)
})

describe('planetas', () => {
  it('Marte: acha a janela do fim de 2028 e chega', () => {
    const c = { pe: 400, ap: 40_000 }
    const p = A.porkchop('mars', T0 + 60 * DAY, 300, c)
    const d = new Date(p.best!.depart)
    // Janela conhecida: novembro de 2028 a janeiro de 2029, C3 perto de 9 km²/s².
    expect(d.getTime()).toBeGreaterThan(Date.UTC(2028, 9, 15))
    expect(d.getTime()).toBeLessThan(Date.UTC(2029, 1, 10))
    expect(p.best!.c3).toBeGreaterThan(7)
    expect(p.best!.c3).toBeLessThan(13)
    const t = A.toPlanet('mars', p.best!, 300, 28.5, c)
    expect(t).not.toBeNull()
    const f = A.fly(t!.plan, 'mars')
    expect(Math.abs(f.approaches.find((a) => a.body === 'mars')!.alt - 400)).toBeLessThan(50)
    expect(f.nodes.at(-1)!.body).toBe('mars')
    expect(Math.abs(f.nodes.at(-1)!.after.ap - 40_000)).toBeLessThan(400)
    expect(t!.dvOut).toBeGreaterThan(3500)
    expect(t!.dvOut).toBeLessThan(4000)
  }, 120_000)
  it('Vênus também', () => {
    const c = { pe: 500, ap: 60_000 }
    const p = A.porkchop('venus', T0, 300, c)
    const t = A.toPlanet('venus', p.best!, 300, 28.5, c)
    expect(Math.abs(A.fly(t!.plan, 'venus').approaches.find((a) => a.body === 'venus')!.alt - 500)).toBeLessThan(50)
  }, 120_000)
})

describe('estação', () => {
  it('no zênite e do outro lado do mundo', () => {
    const r: A.V3 = [7000, 0, 0]
    const p = A.below(r, T0)
    expect(A.lookAt(p, r, T0).el).toBeGreaterThan(89.9)
    expect(A.lookAt({ lat: 0, lon: p.lon + 180 }, r, T0).el).toBeLessThan(-80)
  })
})
