// Mecânica orbital do planejador de manobras: efemérides, integração das trajetórias e as manobras
// prontas. Unidades: km, km/s e ms Unix. Referencial: equatorial da data, centrado na Terra (o
// mesmo TEME em que a ponte dá a posição da nave).
//
// É para planejar e entender, não para navegar: a Lua erra uns minutos de arco, os planetas também,
// e as queimas são instantâneas.

export type V3 = [number, number, number]
export type BodyId = 'earth' | 'moon' | 'sun' | 'mars' | 'venus'
export interface State { r: V3; v: V3 }

export const add = (a: V3, b: V3): V3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
export const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
export const mul = (a: V3, k: number): V3 => [a[0] * k, a[1] * k, a[2] * k]
export const dot = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
export const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
export const norm = (a: V3) => Math.hypot(a[0], a[1], a[2])
export const unit = (a: V3): V3 => mul(a, 1 / (norm(a) || 1))
const RAD = Math.PI / 180
export const DAY = 86_400_000
const { sin, cos, sqrt, abs, PI } = Math
const TAU = 2 * PI
const clamp1 = (x: number) => Math.max(-1, Math.min(1, x))

export interface Body { mu: number; radius: number; /** Esfera de influência. */ soi: number; /** Altura abaixo da qual a atmosfera derruba a nave. */ air: number }
export const BODY: Record<BodyId, Body> = {
  earth: { mu: 398_600.4418, radius: 6378.137, soi: 924_600, air: 120 },
  moon: { mu: 4902.8001, radius: 1737.4, soi: 66_200, air: 0 },
  sun: { mu: 132_712_440_018, radius: 695_700, soi: Infinity, air: 0 },
  mars: { mu: 42_828.375, radius: 3396.2, soi: 577_300, air: 110 },
  venus: { mu: 324_858.592, radius: 6051.8, soi: 616_300, air: 140 },
}
const J2 = 1.082_626_68e-3

// ---------- tempo e efemérides ----------

const centuries = (ms: number) => (ms / DAY + 2_440_587.5 - 2_451_545) / 36_525

/** Tempo sideral médio de Greenwich, rad. */
export function gmst(ms: number) {
  const d = ms / DAY + 2_440_587.5 - 2_451_545
  return (((280.460_618_37 + 360.985_647_366_29 * d) * RAD) % TAU + TAU) % TAU
}

const OBLIQUITY = 23.4362 * RAD
/** Precessão desde J2000: fixa em 2027, para o referencial não girar no meio de uma viagem. */
const PRECESSION = 1.3972 * 0.27 * RAD

/** Eclíptica (longitude já na data) → equatorial. */
function fromEcliptic(lon: number, lat: number, r: number): V3 {
  const x = r * cos(lat) * cos(lon), y = r * cos(lat) * sin(lon), z = r * sin(lat)
  return [x, y * cos(OBLIQUITY) - z * sin(OBLIQUITY), y * sin(OBLIQUITY) + z * cos(OBLIQUITY)]
}

/** Lua vista do centro da Terra, pela série curta de Montenbruck e Gill. */
export function moon(ms: number): V3 {
  const T = centuries(ms)
  const L0 = 218.31617 + 481_267.88088 * T - 1.3972 * T
  const l = (134.96292 + 477_198.86753 * T) * RAD
  const lp = (357.52543 + 35_999.04944 * T) * RAD
  const F = (93.27283 + 483_202.01873 * T) * RAD
  const D = (297.85027 + 445_267.11135 * T) * RAD
  const dL = 22_640 * sin(l) + 769 * sin(2 * l) - 4586 * sin(l - 2 * D) + 2370 * sin(2 * D) - 668 * sin(lp) - 412 * sin(2 * F) - 212 * sin(2 * l - 2 * D)
    - 206 * sin(l + lp - 2 * D) + 192 * sin(l + 2 * D) - 165 * sin(lp - 2 * D) - 125 * sin(D) - 110 * sin(l + lp) + 148 * sin(l - lp) - 55 * sin(2 * F - 2 * D)
  const S = F + ((dL + 412 * sin(2 * F) + 541 * sin(lp)) / 3600) * RAD
  const h = F - 2 * D
  const N = -526 * sin(h) + 44 * sin(l + h) - 31 * sin(-l + h) - 23 * sin(lp + h) + 11 * sin(-lp + h) - 25 * sin(-2 * l + F) + 21 * sin(-l + F)
  const R = 385_000 - 20_905 * cos(l) - 3699 * cos(2 * D - l) - 2956 * cos(2 * D) - 570 * cos(2 * l) + 246 * cos(2 * l - 2 * D) - 205 * cos(lp - 2 * D) - 171 * cos(l + 2 * D) - 152 * cos(l + lp - 2 * D)
  return fromEcliptic((L0 + dL / 3600) * RAD + PRECESSION, ((18_520 * sin(S) + N) / 3600) * RAD, R)
}

const AU = 149_597_870.7
/** Elementos médios do JPL (Standish), 1800 a 2050: a, e, i, L, ϖ, Ω e as taxas por século. */
const PLANET: Record<'earth' | 'mars' | 'venus', number[][]> = {
  venus: [[0.72333566, 0.00677672, 3.39467605, 181.9790995, 131.60246718, 76.67984255], [0.0000039, -0.00004107, -0.0007889, 58_517.81538729, 0.00268329, -0.27769418]],
  earth: [[1.00000261, 0.01671123, -0.00001531, 100.46457166, 102.93768193, 0], [0.00000562, -0.00004392, -0.01294668, 35_999.37244981, 0.32327364, 0]],
  mars: [[1.52371034, 0.0933941, 1.84969142, -4.55343205, -23.94362959, 49.55953891], [0.00001847, 0.00007882, -0.00813131, 19_140.30268499, 0.44441088, -0.29257343]],
}

/** Planeta visto do Sol. */
function helio(p: 'earth' | 'mars' | 'venus', ms: number): V3 {
  const T = centuries(ms)
  const [a, e, i, L, w, O] = PLANET[p][0].map((x, k) => x + PLANET[p][1][k] * T)
  const M = ((L - w) % 360) * RAD
  const E = eccentric(M, e)
  const x = a * AU * (cos(E) - e), y = a * AU * sqrt(1 - e * e) * sin(E)
  const [so, co] = [sin((w - O) * RAD), cos((w - O) * RAD)]
  const [sO, cO] = [sin(O * RAD + PRECESSION), cos(O * RAD + PRECESSION)]
  const [si, ci] = [sin(i * RAD), cos(i * RAD)]
  const X = (co * cO - so * sO * ci) * x + (-so * cO - co * sO * ci) * y
  const Y = (co * sO + so * cO * ci) * x + (-so * sO + co * cO * ci) * y
  const Z = so * si * x + co * si * y
  return [X, Y * cos(OBLIQUITY) - Z * sin(OBLIQUITY), Y * sin(OBLIQUITY) + Z * cos(OBLIQUITY)]
}

/** Posição de um corpo em relação à Terra. */
export function position(b: BodyId, ms: number): V3 {
  if (b === 'earth') return [0, 0, 0]
  if (b === 'moon') return moon(ms)
  const e = helio('earth', ms)
  return b === 'sun' ? mul(e, -1) : sub(helio(b, ms), e)
}

/** Velocidade em relação à Terra, por diferença centrada. */
export function velocity(b: BodyId, ms: number): V3 {
  return b === 'earth' ? [0, 0, 0] : mul(sub(position(b, ms + 60_000), position(b, ms - 60_000)), 1 / 120)
}

// ---------- duas massas ----------

/** Anomalia excêntrica (Newton). */
function eccentric(M: number, e: number) {
  M = ((M + PI) % TAU + TAU) % TAU - PI
  let E = e < 0.8 ? M : PI * Math.sign(M || 1)
  for (let i = 0; i < 30; i++) {
    const d = (E - e * sin(E) - M) / (1 - e * cos(E))
    E -= d
    if (abs(d) < 1e-13) break
  }
  return E
}

export interface Elements {
  /** Semieixo maior, km (negativo na hipérbole). */
  a: number
  e: number
  /** Graus. */
  inc: number
  raan: number
  argp: number
  /** Anomalia verdadeira, graus. */
  nu: number
  /** Alturas sobre a superfície, km; `ap` infinito na fuga. */
  pe: number
  ap: number
  /** Segundos; infinito na fuga. */
  period: number
  /** Velocidade no infinito, km/s (0 se presa). */
  vinf: number
}

export function elements(s: State, body: BodyId = 'earth'): Elements {
  const { mu, radius } = BODY[body]
  const r = norm(s.r), v2 = dot(s.v, s.v)
  const h = cross(s.r, s.v), H = norm(h)
  const ev = sub(mul(cross(s.v, h), 1 / mu), mul(s.r, 1 / r))
  const e = norm(ev)
  const energy = v2 / 2 - mu / r
  const a = -mu / (2 * energy)
  const n: V3 = [-h[1], h[0], 0]
  const N = norm(n)
  const angle = (x: V3, y: V3) => Math.acos(clamp1(dot(x, y) / ((norm(x) * norm(y)) || 1)))
  const flip = (w: number, back: boolean) => (back ? TAU - w : w) / RAD
  // Equatorial ou circular: o ângulo que não existe vale zero e o seguinte conta a partir do que há.
  const node: V3 = N > 1e-8 * H ? n : [1, 0, 0]
  const peri: V3 = e > 1e-6 ? ev : node
  const m = unit(h)
  const ahead = (from: V3, to: V3) => flip(angle(from, to), dot(cross(from, to), m) < 0)
  const p = (H * H) / mu
  return {
    a, e, inc: Math.acos(clamp1(h[2] / H)) / RAD, raan: ((Math.atan2(node[1], node[0]) / RAD) + 360) % 360, argp: ahead(node, peri), nu: ahead(peri, s.r),
    pe: p / (1 + e) - radius, ap: e < 1 ? p / (1 - e) - radius : Infinity,
    period: e < 1 ? TAU * sqrt(a ** 3 / mu) : Infinity, vinf: e > 1 ? sqrt(2 * energy) : 0,
  }
}

/** Estado numa órbita dada pelas alturas do perigeu e do apogeu e os ângulos, em graus. */
export function fromElements(pe: number, ap: number, inc: number, raan: number, argp: number, nu: number, body: BodyId = 'earth'): State {
  const { mu, radius } = BODY[body]
  const rp = radius + Math.min(pe, ap), ra = radius + Math.max(pe, ap)
  const e = (ra - rp) / (ra + rp), p = rp * (1 + e)
  const [O, w, i, f] = [raan, argp, inc, nu].map((x) => x * RAD)
  const P: V3 = [cos(O) * cos(w) - sin(O) * sin(w) * cos(i), sin(O) * cos(w) + cos(O) * sin(w) * cos(i), sin(w) * sin(i)]
  const Q: V3 = [-cos(O) * sin(w) - sin(O) * cos(w) * cos(i), -sin(O) * sin(w) + cos(O) * cos(w) * cos(i), cos(w) * sin(i)]
  const r = p / (1 + e * cos(f)), k = sqrt(mu / p)
  return { r: add(mul(P, r * cos(f)), mul(Q, r * sin(f))), v: add(mul(P, -k * sin(f)), mul(Q, k * (e + cos(f)))) }
}

/** Leva `s` por `dt` segundos numa cônica (variáveis universais). */
export function kepler(s: State, dt: number, mu: number): State {
  const r0 = norm(s.r), v0 = norm(s.v), rv = dot(s.r, s.v) / sqrt(mu)
  const alpha = 2 / r0 - (v0 * v0) / mu
  let x = alpha > 1e-12 ? sqrt(mu) * dt * alpha : Math.sign(dt) * sqrt(abs(dt) * sqrt(mu))
  if (alpha < -1e-12) {
    const a = 1 / alpha
    x = Math.sign(dt) * sqrt(-a) * Math.log(Math.max(1e-12, (-2 * mu * alpha * dt) / (dot(s.r, s.v) + Math.sign(dt) * sqrt(-mu * a) * (1 - r0 * alpha))))
  }
  let c = 0.5, S = 1 / 6, z = 0, r = r0
  for (let i = 0; i < 60; i++) {
    z = alpha * x * x
    ;[c, S] = stumpff(z)
    r = x * x * c + rv * x * (1 - z * S) + r0 * (1 - z * c)
    const d = (sqrt(mu) * dt - (x ** 3 * S + rv * x * x * c + r0 * x * (1 - z * S))) / r
    x += d
    if (abs(d) < 1e-9 * (1 + abs(x))) break
  }
  z = alpha * x * x
  ;[c, S] = stumpff(z)
  const f = 1 - (x * x * c) / r0, g = dt - (x ** 3 * S) / sqrt(mu)
  const R = add(mul(s.r, f), mul(s.v, g))
  r = norm(R)
  const gd = 1 - (x * x * c) / r, fd = (sqrt(mu) / (r * r0)) * x * (z * S - 1)
  return { r: R, v: add(mul(s.r, fd), mul(s.v, gd)) }
}

function stumpff(z: number): [number, number] {
  if (z > 1e-6) return [(1 - cos(sqrt(z))) / z, (sqrt(z) - sin(sqrt(z))) / sqrt(z) ** 3]
  if (z < -1e-6) return [(Math.cosh(sqrt(-z)) - 1) / -z, (Math.sinh(sqrt(-z)) - sqrt(-z)) / sqrt(-z) ** 3]
  return [0.5 - z / 24, 1 / 6 - z / 120]
}

/** Velocidades de saída e chegada para ir de `r1` a `r2` em `dt` segundos, menos de uma volta. */
export function lambert(r1: V3, r2: V3, dt: number, mu: number, normal: V3): [V3, V3] | null {
  const a = norm(r1), b = norm(r2)
  const c = cross(r1, r2)
  const cosd = clamp1(dot(r1, r2) / (a * b))
  const long = dot(c, normal) < 0
  const A = (long ? -1 : 1) * sqrt(a * b * (1 + cosd))
  if (abs(A) < 1e-6) return null
  const y = (z: number, [C, S]: [number, number]) => a + b - (A * (1 - z * S)) / sqrt(C)
  const time = (z: number) => {
    const k = stumpff(z), Y = y(z, k)
    return Y < 0 ? -Infinity : ((Y / k[0]) ** 1.5 * k[1] + A * sqrt(Y)) / sqrt(mu)
  }
  let lo = -4 * PI * PI * 4, hi = 4 * PI * PI - 1e-6
  for (let i = 0; i < 90; i++) {
    const m = (lo + hi) / 2
    if (time(m) < dt) lo = m
    else hi = m
  }
  const z = (lo + hi) / 2, Y = y(z, stumpff(z))
  if (!(Y > 0) || abs(time(z) - dt) > 1) return null
  const f = 1 - Y / a, g = A * sqrt(Y / mu), gd = 1 - Y / b
  return [mul(sub(r2, mul(r1, f)), 1 / g), mul(sub(mul(r2, gd), r1), 1 / g)]
}

// ---------- integração ----------

/** Corpo que manda na trajetória: o da menor esfera de influência em que a nave está. */
export function dominant(r: V3, ms: number, bodies: BodyId[] = ALL): BodyId {
  for (const b of bodies) if (b !== 'earth' && b !== 'sun' && norm(sub(r, position(b, ms))) < BODY[b].soi) return b
  return norm(r) < BODY.earth.soi ? 'earth' : 'sun'
}
const ALL: BodyId[] = ['moon', 'mars', 'venus']

/** Estado em relação a `b`. */
export const relative = (s: State, b: BodyId, ms: number): State => (b === 'earth' ? s : { r: sub(s.r, position(b, ms)), v: sub(s.v, velocity(b, ms)) })

/** Aceleração no referencial da Terra: ela, o achatamento dela e os outros corpos (que também a puxam). */
function accel(r: V3, ms: number, skip?: BodyId): V3 {
  const d = norm(r)
  const k = -BODY.earth.mu / d ** 3
  const j = d < 100_000 ? 1.5 * J2 * (BODY.earth.radius / d) ** 2 : 0
  const q = 5 * (r[2] / d) ** 2
  let a: V3 = [k * r[0] * (1 + j * (1 - q)), k * r[1] * (1 + j * (1 - q)), k * r[2] * (1 + j * (3 - q))]
  // Perto da Terra os planetas não contam; longe, a Lua pouco, mas sai barato.
  for (const b of (d > 2_000_000 ? ['sun', 'moon', 'mars', 'venus'] : d > 20_000 ? ['sun', 'moon'] : []) as BodyId[]) {
    if (b === skip) continue
    const p = position(b, ms), x = sub(p, r)
    a = add(a, mul(sub(mul(x, 1 / norm(x) ** 3), mul(p, 1 / norm(p) ** 3)), BODY[b].mu))
  }
  return a
}

/** Ponto da trajetória: ms, posição e velocidade. */
export interface Point extends State { t: number }

// Dormand-Prince 5(4).
const C = [0, 1 / 5, 3 / 10, 4 / 5, 8 / 9, 1, 1]
const AA = [[], [1 / 5], [3 / 40, 9 / 40], [44 / 45, -56 / 15, 32 / 9], [19_372 / 6561, -25_360 / 2187, 64_448 / 6561, -212 / 729], [9017 / 3168, -355 / 33, 46_732 / 5247, 49 / 176, -5103 / 18_656], [35 / 384, 0, 500 / 1113, 125 / 192, -2187 / 6784, 11 / 84]]
const EE = [71 / 57_600, 0, -71 / 16_695, 71 / 1920, -17_253 / 339_200, 22 / 525, -1 / 40]

export interface PropagateOptions {
  /** Corpo cuja gravidade não conta (para mirar). */
  skip?: BodyId
  /** Para de integrar quando devolve verdadeiro. */
  stop?: (p: Point) => boolean
  maxSteps?: number
}

/** Integra de `t0` até `t1` (ms) e devolve todos os passos, com o primeiro e o último exatos. */
export function propagate(s: State, t0: number, t1: number, o: PropagateOptions = {}): Point[] {
  const out: Point[] = [{ t: t0, r: s.r, v: s.v }]
  const total = (t1 - t0) / 1000
  const dir = Math.sign(total)
  let t = 0, { r, v } = s
  let h = Math.min(30, abs(total)) || 1
  let k: State | null = null
  for (let n = 0; n < (o.maxSteps ?? 60_000) && dir * (total - t) > 1e-6; n++) {
    h = Math.min(h, dir * (total - t))
    const K: State[] = [k ?? { r: v, v: accel(r, t0 + t * 1000, o.skip) }]
    let R = r, V = v
    for (let i = 1; i < 7; i++) {
      let dr: V3 = [0, 0, 0], dv: V3 = [0, 0, 0]
      for (let j = 0; j < i; j++) if (AA[i][j]) { dr = add(dr, mul(K[j].r, AA[i][j])); dv = add(dv, mul(K[j].v, AA[i][j])) }
      R = add(r, mul(dr, dir * h))
      V = add(v, mul(dv, dir * h))
      K.push({ r: V, v: accel(R, t0 + (t + C[i] * dir * h) * 1000, o.skip) })
    }
    let er: V3 = [0, 0, 0], ev: V3 = [0, 0, 0]
    for (let j = 0; j < 7; j++) { er = add(er, mul(K[j].r, EE[j])); ev = add(ev, mul(K[j].v, EE[j])) }
    // 10 cm ou uma parte em 10¹⁰, o que for maior.
    const err = Math.max((norm(er) * h) / (1e-4 + 1e-10 * norm(r)), (norm(ev) * h) / (1e-7 + 1e-10 * norm(v)))
    if (err <= 1) {
      t += dir * h
      r = R; v = V; k = K[6]
      out.push({ t: abs(total - t) < 1e-6 ? t1 : t0 + t * 1000, r, v })
      if (o.stop?.(out[out.length - 1])) break
    } else k = K[0]
    h *= Math.max(0.2, Math.min(5, 0.9 * Math.max(err, 1e-10) ** -0.2))
  }
  return out
}

/** Entre dois passos, por Hermite. */
export function between(a: Point, b: Point, t: number): Point {
  const h = (b.t - a.t) / 1000
  if (!h) return a
  const x = (t - a.t) / (b.t - a.t), x2 = x * x, x3 = x2 * x
  const r = add(add(mul(a.r, 2 * x3 - 3 * x2 + 1), mul(a.v, h * (x3 - 2 * x2 + x))), add(mul(b.r, 3 * x2 - 2 * x3), mul(b.v, h * (x3 - x2))))
  const v = add(mul(sub(b.r, a.r), (6 * x - 6 * x2) / h), add(mul(a.v, 3 * x2 - 4 * x + 1), mul(b.v, 3 * x2 - 2 * x)))
  return { t, r, v }
}

/** Estado no instante `t` de uma lista de passos; fora dela, a ponta. */
export function at(path: Point[], t: number): Point {
  let lo = 0, hi = path.length - 1
  if (t <= path[0].t) return path[0]
  if (t >= path[hi].t) return path[hi]
  while (hi - lo > 1) {
    const m = (lo + hi) >> 1
    if (path[m].t <= t) lo = m
    else hi = m
  }
  return between(path[lo], path[hi], t)
}

// ---------- plano de voo ----------

/** Queima no instante `t`; `dv` em m/s: progrado, normal e radial (para fora). */
export interface Node { t: number; dv: V3 }
export interface FlightPlan { t0: number; r: V3; v: V3; nodes: Node[] }

/** Direções progrado, normal e radial em relação ao corpo que manda. */
export function frame(s: State): [V3, V3, V3] {
  const p = unit(s.v), n = unit(cross(s.r, s.v))
  return [p, n, cross(p, n)]
}
export const burn = (s: State, rel: State, dv: V3): State => {
  const [p, n, o] = frame(rel)
  return { r: s.r, v: add(s.v, mul(add(add(mul(p, dv[0]), mul(n, dv[1])), mul(o, dv[2])), 1e-3)) }
}
/** Δv (km/s, inercial) nos eixos da queima, em m/s. */
export function toNode(dv: V3, rel: State): V3 {
  const f = frame(rel)
  return [dot(dv, f[0]) * 1000, dot(dv, f[1]) * 1000, dot(dv, f[2]) * 1000]
}

export interface Approach { body: BodyId; t: number; /** Altura mínima, km. */ alt: number; /** Velocidade relativa, km/s. */ v: number }
export interface NodeInfo { node: Node; body: BodyId; state: Point; before: Elements; after: Elements }
export interface Leg { points: Point[]; /** Corpo em volta do qual a órbita depois do trecho fica. */ body: BodyId; start: Elements }
export interface Trajectory {
  legs: Leg[]
  nodes: NodeInfo[]
  approaches: Approach[]
  /** Bateu ou entrou na atmosfera. */
  end: { t: number; body: BodyId; kind: 'impact' | 'entry'; v: number } | null
}

/** Menor distância a `b` ao longo do caminho, refinada entre os passos. */
export function closest(path: Point[], b: BodyId): Approach | null {
  let best = Infinity, i = 0
  path.forEach((p, k) => { const d = norm(sub(p.r, position(b, p.t))); if (d < best) { best = d; i = k } })
  if (!isFinite(best)) return null
  let lo = path[Math.max(0, i - 1)].t, hi = path[Math.min(path.length - 1, i + 1)].t
  const f = (t: number) => norm(sub(at(path, t).r, position(b, t)))
  for (let k = 0; k < 60 && hi - lo > 1; k++) {
    const x = lo + (hi - lo) / 3, y = hi - (hi - lo) / 3
    if (f(x) < f(y)) hi = y
    else lo = x
  }
  const t = (lo + hi) / 2, s = at(path, t)
  return { body: b, t, alt: f(t) - BODY[b].radius, v: norm(relative(s, b, t).v) }
}

// Trechos já voados: ao arrastar uma queima só os que vêm depois dela mudam.
type Flown = { points: Point[]; hit: Trajectory['end'] }
const flown = new Map<string, Flown>()
function flyLeg(s: State, t: number, to: number): Flown {
  const key = [...s.r, ...s.v, t, to].join()
  const old = flown.get(key)
  if (old) return old
  let hit: Trajectory['end'] = null
  const points = propagate(s, t, to, {
    maxSteps: 150_000,
    stop: (p) => {
      for (const b of near(p)) {
        if (norm(sub(p.r, position(b, p.t))) - BODY[b].radius < BODY[b].air) {
          hit = { t: p.t, body: b, kind: BODY[b].air ? 'entry' : 'impact', v: norm(relative(p, b, p.t).v) }
          return true
        }
      }
      return false
    },
  })
  const out = { points, hit }
  flown.set(key, out)
  if (flown.size > 40) flown.delete(flown.keys().next().value!)
  return out
}

/** Voa o plano: cada trecho até a próxima queima e, no fim, uma volta ou até onde interessa. */
export function fly(plan: FlightPlan, target: BodyId | null = null): Trajectory {
  const out: Trajectory = { legs: [], nodes: [], approaches: [], end: null }
  let s: State = { r: plan.r, v: plan.v }, t = plan.t0
  const nodes = plan.nodes.filter((n) => n.t >= plan.t0).sort((a, b) => a.t - b.t)
  let left = target && target !== 'earth' ? target : null
  for (let i = 0; i <= nodes.length; i++) {
    const body = dominant(s.r, t)
    const el = elements(relative(s, body, t), body)
    const last = i === nodes.length
    const to = last ? t + horizon(el, body, !!left) : nodes[i].t
    const { points, hit } = flyLeg(s, t, to)
    out.legs.push({ points, body, start: el })
    if (left) {
      const a = closest(points, left)
      if (a && a.alt < BODY[left].soi * 4) out.approaches.push(a)
    } else if (last && !left) {
      const a = points.some((p) => norm(p.r) > 250_000) ? closest(points, 'moon') : null
      if (a && a.alt < BODY.moon.soi) out.approaches.push(a)
    }
    const end = points[points.length - 1]
    if (hit) { out.end = hit; break }
    if (last) break
    const b = dominant(end.r, end.t), rel = relative(end, b, end.t)
    s = burn(end, rel, nodes[i].dv)
    t = end.t
    if (b === left) left = null
    out.nodes.push({ node: nodes[i], body: b, state: end, before: elements(rel, b), after: elements(relative(s, b, t), b) })
  }
  // Uma aproximação por corpo: a melhor.
  out.approaches = out.approaches.filter((a) => !out.approaches.some((b) => b.body === a.body && b.alt < a.alt))
  return out
}

const near = (p: Point): BodyId[] => {
  const d = norm(p.r)
  return d < 60_000 ? ['earth'] : d < 500_000 ? ['moon'] : d < 5_000_000 ? [] : ['mars', 'venus']
}

/** Até onde desenhar depois da última queima, ms. */
function horizon(el: Elements, body: BodyId, going: boolean) {
  if (body === 'sun' || (body === 'earth' && el.e >= 1)) return 450 * DAY
  if (el.e >= 1) return 4 * DAY
  // Órbita alta o bastante para a Lua ou um destino contarem: mostra o encontro inteiro.
  if (body === 'earth' && going && el.ap > 250_000) return Math.min(el.period * 1000, 14 * DAY)
  return Math.min(el.period * 1000, 60 * DAY)
}

// ---------- manobras prontas ----------

/** Onde está a nave quando passa pelo próximo perigeu, apogeu ou cruzamento do equador. */
export function nextAt(s: State, t: number, where: 'pe' | 'ap' | 'node', body: BodyId = 'earth'): Point {
  const e0 = elements(relative(s, body, t), body)
  const wait = (nu: number) => {
    const mean = (f: number) => { const E = 2 * Math.atan2(sqrt(1 - e0.e) * sin((f * RAD) / 2), sqrt(1 + e0.e) * cos((f * RAD) / 2)); return E - e0.e * sin(E) }
    return (((mean(nu) - mean(e0.nu)) % TAU + TAU) % TAU / TAU) * e0.period
  }
  const nodes = [-e0.argp, 180 - e0.argp].map((x) => wait(((x % 360) + 360) % 360))
  // Na mudança de plano vale mais o cruzamento mais alto, onde a nave anda devagar.
  const high = [-e0.argp, 180 - e0.argp].map((x) => cos(x * RAD))
  let dt = where === 'pe' ? wait(0) : where === 'ap' ? wait(180) : e0.e > 0.05 ? nodes[high[0] < high[1] ? 0 : 1] : Math.min(...nodes)
  if (dt < 60) dt += e0.period
  let p = last(propagate(s, t, t + dt * 1000))
  // O achatamento da Terra adianta ou atrasa o cruzamento: acerta pelo que falta.
  if (where === 'node') for (let i = 0; i < 2; i++) { const q = relative(p, body, p.t); p = last(propagate(p, p.t, p.t - (q.r[2] / q.v[2]) * 1000)) }
  return p
}

const speedAt = (r: number, a: number, mu: number) => sqrt(mu * (2 / r - 1 / a))

/** Δv progrado que leva o outro lado da órbita à altura `alt`, queimando em `p`. */
export function raise(p: State, alt: number, body: BodyId): V3 {
  const { mu, radius } = BODY[body]
  const r = norm(p.r)
  // Velocidade só horizontal, do tamanho certo: corrige também o pouco de radial que houver.
  const h = unit(sub(p.v, mul(p.r, dot(p.v, p.r) / (r * r))))
  const v = mul(h, speedAt(r, (r + radius + alt) / 2, mu))
  return toNode(sub(v, p.v), p)
}

/** Circulariza em `p`. */
export const circularize = (p: State, body: BodyId): V3 => raise(p, norm(p.r) - BODY[body].radius, body)

/** Gira o plano para `inc` graus no cruzamento do equador, sem mudar a velocidade. */
export function plane(p: State, inc: number, alt: number | null = null, body: BodyId = 'earth'): V3 {
  const up = p.v[2] >= 0 ? 1 : -1
  const out = unit(p.r)
  const east = unit(cross([0, 0, 1], out)), north = cross(out, east)
  const r = norm(p.r), vr = dot(p.v, out)
  const vh = alt === null ? norm(sub(p.v, mul(out, vr))) : speedAt(r, (r + BODY[body].radius + alt) / 2, BODY[body].mu)
  const want = add(mul(out, alt === null ? vr : 0), add(mul(east, vh * cos(inc * RAD)), mul(north, up * vh * sin(inc * RAD))))
  return toNode(sub(want, p.v), p)
}

/** Duas queimas de Hohmann até uma órbita circular de altura `alt`. */
export function hohmann(s: State, t: number, alt: number): Node[] {
  const e = elements(s)
  // Sobe do perigeu ou desce do apogeu.
  const p = e.e < 0.005 ? last(propagate(s, t, t + 600_000)) : nextAt(s, t, alt > e.ap ? 'pe' : 'ap')
  const a: Node = { t: p.t, dv: raise(p, alt, 'earth') }
  const q = nextAt(burn(p, p, a.dv), p.t, alt > norm(p.r) - BODY.earth.radius ? 'ap' : 'pe')
  return [a, { t: q.t, dv: circularize(q, 'earth') }]
}
const last = <T,>(a: T[]) => a[a.length - 1]

/** Leva à órbita geoestacionária (sem escolher a longitude): o plano se corrige lá em cima, onde custa menos. */
export function toGeo(s: State, t: number): Node[] {
  const geo = 35_786, p = nextAt(s, t, 'node')
  if (norm(p.r) - BODY.earth.radius > 25_000) return [{ t: p.t, dv: plane(p, 0, geo) }]
  // Órbita baixa: sobe num cruzamento do equador, para o apogeu cair em outro.
  const a: Node = { t: p.t, dv: raise(p, geo, 'earth') }
  const q = nextAt(burn(p, p, a.dv), p.t, 'node')
  return [a, { t: q.t, dv: plane(q, 0, geo) }]
}

/** Velocidade em `r` que escapa na direção `out` com `vinf` (Battin). */
function escapeVelocity(r: V3, out: V3, vinf: number, mu: number): V3 {
  const i = unit(r), d = norm(r)
  const D = sqrt(mu / (d * (1 + dot(i, out))) + (vinf * vinf) / 4)
  return add(mul(out, D + vinf / 2), mul(i, D - vinf / 2))
}

export interface Transfer {
  plan: FlightPlan
  depart: number
  arrive: number
  /** m/s: da saída e da captura. */
  dvOut: number
  dvIn: number
  /** C3 de saída, km²/s², e velocidade de chegada no infinito, km/s. */
  c3: number
  vinf: number
}

export interface Capture { /** Altura do periapse, km. */ pe: number; /** Do apoapse; `null`: só passa. */ ap: number | null }

/** Δv para entrar na órbita de captura, km/s. */
function captureDv(vinf: number, c: Capture, b: BodyId) {
  const { mu, radius } = BODY[b]
  const rp = radius + c.pe
  return c.ap === null ? 0 : sqrt(vinf * vinf + (2 * mu) / rp) - speedAt(rp, (rp + radius + Math.max(c.ap, c.pe)) / 2, mu)
}

/**
 * Acerta a queima de saída para passar à altura pedida. Mira sem a gravidade do destino num ponto
 * ao lado dele (a distância de impacto da hipérbole), onde a conta é quase linear, e depois corrige
 * a mira pelo que a trajetória completa faz.
 */
function aim(s: State, t: number, v: V3, body: BodyId, arrive: number, pe: number, free = false): V3 | null {
  const { mu, radius } = BODY[body]
  const rp = radius + pe, close = body === 'moon' ? 0.5 : 5
  const impact = (x: number, vi: number) => sqrt(x * x + (2 * mu * x) / (vi * vi))
  const arrival = (v: V3) => relative(last(propagate({ r: s.r, v }, t, arrive, { skip: body })), body, arrive)
  const sideOf = (v: V3) => unit(cross(v, cross(position(body, arrive), velocity(body, arrive))))
  const bump = (i: number): V3 => { const w: V3 = [...v]; w[i] += 1e-6; return w }
  // Passo longe demais sai da região em que a conta vale.
  const move = (d: V3, lim: number) => { const n = norm(d); v = add(v, n > lim ? mul(d, lim / n) : d) }
  /** Chega ao ponto certo na hora marcada: três condições, três incógnitas. */
  const meet = (scale: number) => {
    const a = arrival(v), goal = mul(sideOf(a.v), impact(rp, norm(a.v)) * scale)
    for (let k = 0; k < 12; k++) {
      const r = arrival(v).r, m = sub(r, goal)
      if (norm(m) < close) break
      const step = solve([0, 1, 2].map((i) => mul(sub(arrival(bump(i)).r, r), 1e6)) as [V3, V3, V3], mul(m, -1))
      if (!step) return false
      move(step, 0.15)
    }
    return true
  }
  /** Hora livre: só o lado por onde passa importa, e a queima muda o mínimo. */
  const pass = (scale: number) => {
    for (let k = 0; k < 40; k++) {
      const a = arrival(v)
      const late = -dot(a.r, a.v) / dot(a.v, a.v)
      if (abs(late) > 120) { arrive = Math.max(t + 3_600_000, arrive + Math.max(-0.5 * DAY, Math.min(0.5 * DAY, late * 1000))); if (k % 3) continue }
      const dir = unit(a.v), x = sideOf(a.v), y = cross(dir, x), goal = impact(rp, norm(a.v)) * scale
      const ex = dot(a.r, x) - goal, ey = dot(a.r, y)
      if (Math.hypot(ex, ey) < close && abs(late) < 120) return true
      const J = [0, 1, 2].map((i) => sub(arrival(bump(i)).r, a.r))
      const jx = J.map((d) => dot(d, x) * 1e6) as V3, jy = J.map((d) => dot(d, y) * 1e6) as V3
      const A = dot(jx, jx), B = dot(jx, jy), C = dot(jy, jy), det = A * C - B * B
      if (!(det > 0)) return false
      const p = (-ex * C + ey * B) / det, q = (-ey * A + ex * B) / det
      move(add(mul(jx, p), mul(jy, q)), 0.04)
    }
    return true
  }
  let scale = 1
  let prev: [number, number] | null = null
  for (let n = 0; n < 10; n++) {
    if (!(free ? pass : meet)(scale) || !v.every(isFinite)) return null
    // Dentro da esfera de influência a hipérbole já diz o periapse, mesmo quando ele cai abaixo do
    // chão; passando por fora, vale a distância medida.
    const path = propagate({ r: s.r, v }, t, arrive + (body === 'moon' ? 3 : 10) * DAY, { stop: (p) => norm(sub(p.r, position(body, p.t))) < BODY[body].soi / 6 })
    const c = closest(path, body)
    if (!c) return null
    let got = c.alt
    if (c.alt + radius < BODY[body].soi / 4) {
      const e = last(path), on = propagate(e, e.t, e.t + (body === 'moon' ? 1 : 4) * DAY, { stop: (p) => norm(sub(p.r, position(body, p.t))) < radius })
      const hit = norm(sub(last(on).r, position(body, last(on).t))) < radius * 1.001
      got = hit ? elements(relative(e, body, e.t), body).pe : closest(on, body)!.alt
    }
    if (abs(got - pe) < Math.max(1, pe * 0.005)) return v
    // A distância de impacto, √(rp² + 2μrp/v²), é quase linear na mira: acerta pela secante.
    const vi = norm(arrival(v).v), y = impact(Math.max(radius * 0.02, got + radius), vi), want = impact(rp, vi)
    const next = prev && abs(y - prev[1]) > 1e-6 ? scale + ((want - y) * (scale - prev[0])) / (y - prev[1]) : (scale * want) / y
    prev = [scale, y]
    scale = Math.max(-5, Math.min(5, next))
  }
  return v
}

/** Resolve J·x = b, com J dado pelas colunas. */
function solve(J: [V3, V3, V3], b: V3): V3 | null {
  const det = dot(J[0], cross(J[1], J[2]))
  if (!det || !isFinite(det)) return null
  return [dot(b, cross(J[1], J[2])) / det, dot(J[0], cross(b, J[2])) / det, dot(J[0], cross(J[1], b)) / det]
}

/** Fecha o plano com a queima de captura no periapse. */
function finish(plan: FlightPlan, body: BodyId, c: Capture, arrive: number): { plan: FlightPlan; t: number; dv: number } | null {
  const k = last(plan.nodes)
  const s = last(propagate({ r: plan.r, v: plan.v }, plan.t0, k.t))
  const b = dominant(s.r, s.t)
  const path = propagate(burn(s, relative(s, b, s.t), k.dv), k.t, arrive + (body === 'moon' ? 3 : 10) * DAY)
  const a = closest(path, body)
  if (!a) return null
  if (c.ap === null) return { plan, t: a.t, dv: 0 }
  const p = relative(at(path, a.t), body, a.t)
  const dv = raise(p, Math.max(c.ap, c.pe), body)
  return { plan: { ...plan, nodes: [...plan.nodes, { t: a.t, dv }] }, t: a.t, dv: norm(dv) }
}

/** Estado do plano no instante da queima `i`, depois dela, e quando ele passa mais perto de `body`. */
function afterNode(plan: FlightPlan, i: number): { s: Point; v: V3 } {
  const t = fly({ ...plan, nodes: plan.nodes.slice(0, i) })
  const n = plan.nodes[i], from = t.nodes[i - 1]
  const start: State = from ? burn(from.state, relative(from.state, from.body, from.state.t), from.node.dv) : { r: plan.r, v: plan.v }
  const s = last(propagate(start, from?.state.t ?? plan.t0, n.t, { maxSteps: 150_000 }))
  const b = dominant(s.r, s.t)
  return { s, v: burn(s, relative(s, b, s.t), n.dv).v }
}

/** Corrige a queima `i` para passar por `body` à altura `pe`. `null`: de lá não dá para chegar. */
export function correct(plan: FlightPlan, i: number, body: BodyId, pe: number): V3 | null {
  const { s, v } = afterNode(plan, i)
  const path = propagate({ r: s.r, v }, s.t, s.t + (body === 'moon' ? 12 : 450) * DAY, { stop: (p) => dominant(p.r, p.t) === body && dot(relative(p, body, p.t).r, relative(p, body, p.t).v) > 0 })
  const c = closest(path, body)
  if (!c || c.alt > (body === 'moon' ? 120_000 : 40e6)) return null
  const w = aim(s, s.t, v, body, c.t, pe, true)
  // Solução muito longe da queima que já existe não é correção.
  if (!w || !w.every(isFinite) || norm(sub(w, v)) > 1) return null
  const got = closest(propagate({ r: s.r, v: w }, s.t, c.t + (body === 'moon' ? 3 : 10) * DAY), body)
  return got && abs(got.alt - pe) < Math.max(30, pe * 0.1) ? toNode(sub(w, s.v), relative(s, dominant(s.r, s.t), s.t)) : null
}

/** Queima de captura no ponto mais baixo da passagem por `body`, depois da última queima do plano. */
export function brake(plan: FlightPlan, body: BodyId, ap: number): Node | null {
  const { approaches, legs } = fly(plan, body)
  const a = approaches.find((x) => x.body === body)
  if (!a || a.alt < 0 || a.t < legs[legs.length - 1].points[0].t) return null
  const p = relative(at(legs[legs.length - 1].points, a.t), body, a.t)
  return { t: a.t, dv: raise(p, Math.max(ap, a.alt), body) }
}

/** Órbita de partida: a da nave, ou uma escolhida só pela altura e inclinação. */
export type Parking = { state: State; t: number } | { alt: number; inc: number; t: number }

/**
 * Ida à Lua. Da órbita da nave, espera o plano dela apontar para onde a Lua vai estar; com órbita
 * livre, escolhe o plano que passa por lá, como faz quem marca a hora do lançamento.
 */
export function toMoon(from: Parking, c: Capture, days = 28): Transfer | null {
  let best: { cost: number; t: number; tof: number; v: V3; s: State } | null = null
  const consider = (s: State, t: number, tof: number) => {
    const arrive = t + tof * DAY
    const l = lambert(s.r, moon(arrive), (arrive - t) / 1000, BODY.earth.mu, cross(s.r, s.v))
    if (!l) return
    const vi = norm(sub(l[1], velocity('moon', arrive)))
    const cost = norm(sub(l[0], s.v)) + captureDv(vi, c, 'moon')
    if (!best || cost < best.cost) best = { cost, t, tof, v: l[0], s }
  }
  let base: FlightPlan
  const tofs = [3, 3.5, 4, 4.5, 5]
  if ('state' in from) {
    base = { t0: from.t, r: from.state.r, v: from.state.v, nodes: [] }
    const P = elements(from.state).period * 1000
    if (!isFinite(P)) return null
    const path = propagate(from.state, from.t, from.t + days * DAY, { maxSteps: 200_000 })
    // Uma volta a cada 6 h, 24 pontos por volta: o plano muda devagar.
    for (let t = from.t + 600_000; t < from.t + days * DAY; t += Math.max(P, DAY / 4)) for (let k = 0; k < 24; k++) for (const f of tofs) consider(at(path, t + (P * k) / 24), t + (P * k) / 24, f)
    if (!best) return null
    const b0 = best as { t: number; tof: number }
    for (let t = b0.t - DAY / 4; t < b0.t + DAY / 4; t += P) for (let k = -20; k <= 20; k++) for (const f of [-0.25, 0, 0.25]) if (t + (P * k) / 60 > from.t) consider(at(path, t + (P * k) / 60), t + (P * k) / 60, b0.tof + f)
  } else {
    base = { t0: from.t, r: [0, 0, 0], v: [0, 0, 0], nodes: [] }
    for (const f of [3.5, 4, 4.5, 5]) {
      const t = from.t + 3_600_000
      const m = unit(moon(t + f * DAY)), n = planeThrough(m, from.inc)
      // Sai quase do lado oposto ao do encontro.
      for (let a = 165; a <= 195; a += 1) consider(circular(m, n, -a, from.alt), t, f)
    }
  }
  if (!best) return null
  const b = best as { t: number; tof: number; v: V3; s: State }
  const arrive = b.t + b.tof * DAY
  if (!('state' in from)) base = backUp(b.s, b.t, from.t)
  // Mira a partir do estado que o plano vai ter mesmo: o arredondamento da volta pesa na chegada.
  const s = last(propagate({ r: base.r, v: base.v }, base.t0, b.t))
  const v = aim(s, b.t, b.v, 'moon', arrive, c.pe)
  if (!v) return null
  const dv = toNode(sub(v, s.v), s)
  const f = finish({ ...base, nodes: [{ t: b.t, dv }] }, 'moon', c, arrive)
  if (!f) return null
  const out = elements({ r: s.r, v })
  return { plan: f.plan, depart: b.t, arrive: f.t, dvOut: norm(dv), dvIn: f.dv, c3: -BODY.earth.mu / out.a, vinf: 0 }
}

/** Normal de um plano com a inclinação pedida que contém a direção `d` (ou o mais perto disso). */
function planeThrough(d: V3, inc: number): V3 {
  const lat = Math.asin(clamp1(d[2]))
  const i = Math.max(inc * RAD, abs(lat) + 1e-6)
  // Normal n com n·d = 0 e n_z = cos i.
  const z = cos(i), q = Math.hypot(d[0], d[1])
  const x = -z * d[2] / q, y = sqrt(Math.max(0, 1 - z * z - x * x))
  const e: V3 = [d[0] / q, d[1] / q, 0]
  return unit([x * e[0] - y * e[1], x * e[1] + y * e[0], z])
}

/** Órbita circular no plano `n`, a `angle` graus depois da direção `d`. */
function circular(d: V3, n: V3, angle: number, alt: number): State {
  const r = BODY.earth.radius + alt, q = cross(n, d)
  const a = angle * RAD, u = add(mul(d, cos(a)), mul(q, sin(a)))
  return { r: mul(u, r), v: mul(cross(n, u), sqrt(BODY.earth.mu / r)) }
}

/** Volta no tempo até `t0`, para o plano começar na órbita de estacionamento. */
function backUp(s: State, t: number, t0: number): FlightPlan {
  const p = last(propagate(s, t, Math.max(t0, t - 2 * 5_400_000)))
  return { t0: p.t, r: p.r, v: p.v, nodes: [] }
}

export interface Window { depart: number; arrive: number; c3: number; vinf: number; dv: number; out: V3 }

/** Custo de ir a um planeta saindo em `depart` e chegando em `arrive`. */
export function window(body: 'mars' | 'venus', depart: number, arrive: number, alt: number, c: Capture): Window | null {
  const sun = mul(position('sun', depart), -1)
  const e1 = sun, p2 = sub(position(body, arrive), position('sun', arrive))
  const l = lambert(e1, p2, (arrive - depart) / 1000, BODY.sun.mu, fromEcliptic(0, PI / 2, 1))
  if (!l) return null
  const out = sub(l[0], mul(velocity('sun', depart), -1))
  const inn = sub(l[1], sub(velocity(body, arrive), velocity('sun', arrive)))
  const vo = norm(out), vi = norm(inn), r = BODY.earth.radius + alt
  return { depart, arrive, c3: vo * vo, vinf: vi, out, dv: sqrt(vo * vo + (2 * BODY.earth.mu) / r) - sqrt(BODY.earth.mu / r) + captureDv(vi, c, body) }
}

/** Grade de datas de saída e chegada (o gráfico "porkchop"). */
export function porkchop(body: 'mars' | 'venus', from: number, alt: number, c: Capture, step = 10) {
  // Dois ciclos de janelas.
  const [lo, hi, spanDays] = body === 'mars' ? [120, 420, 1620] : [80, 260, 1220]
  const rows: Window[] = []
  let best: Window | null = null
  for (let d = 0; d <= spanDays; d += step) for (let f = lo; f <= hi; f += step) {
    const w = window(body, from + d * DAY, from + (d + f) * DAY, alt, c)
    if (!w) continue
    rows.push(w)
    if (!best || w.dv < best.dv) best = w
  }
  // Afina em volta da melhor.
  for (let s = step / 2; best && s >= 1; s /= 2) for (const a of [-s, 0, s]) for (const b of [-s, 0, s]) {
    const w: Window | null = best.depart + a * DAY >= from ? window(body, best.depart + a * DAY, best.arrive + b * DAY, alt, c) : null
    if (w && w.dv < best.dv) best = w
  }
  return { rows, best, lo, hi }
}

/** Ida a um planeta numa janela escolhida, de uma órbita de estacionamento no plano certo. */
export function toPlanet(body: 'mars' | 'venus', w: Window, alt: number, inc: number, c: Capture): Transfer | null {
  const out = unit(w.out), vinf = norm(w.out), { mu } = BODY.earth
  const n = planeThrough(out, inc)
  let s: State | null = null, v: V3 = [0, 0, 0], cost = Infinity
  for (let a = 0; a < 360; a += 1) {
    const x = circular(out, n, a, alt)
    const y = escapeVelocity(x.r, out, vinf, mu)
    const d = norm(sub(y, x.v))
    if (d < cost) { cost = d; s = x; v = y }
  }
  if (!s) return null
  const base = backUp(s, w.depart, w.depart - 1.5 * 5_400_000)
  const k = last(propagate({ r: base.r, v: base.v }, base.t0, w.depart))
  const aimed = aim(k, w.depart, v, body, w.arrive, c.pe)
  if (!aimed) return null
  const dv = toNode(sub(aimed, k.v), k)
  const f = finish({ ...base, nodes: [{ t: w.depart, dv }] }, body, c, w.arrive)
  return f && { plan: f.plan, depart: w.depart, arrive: f.t, dvOut: norm(dv), dvIn: f.dv, c3: w.c3, vinf: w.vinf }
}

// ---------- propulsão e antena ----------

/** Propelente gasto (kg) e duração (s) de uma queima de `dv` m/s. */
export function burnCost(dv: number, mass: number, thrust: number, isp: number) {
  const ve = isp * 9.80665, used = mass * (1 - Math.exp(-dv / ve))
  return { used, seconds: thrust > 0 ? (used * ve) / thrust : Infinity }
}
export interface Stage { dry_kg: number; prop_kg: number; engine: { name: string; thrust_n: number; isp_s: number } }
export interface Spent { used: number; seconds: number; /** Estágio em que a queima termina. */ stage: number; /** m/s que faltam. */ short: number; /** kg depois dela. */ mass: number }

/** Reparte as queimas (m/s) pelos estágios, que se soltam quando esvaziam. */
export function budget(payload: number, stages: Stage[], burns: number[]): { spent: Spent[]; left: number; total: number } {
  const prop = stages.map((s) => s.prop_kg)
  let i = 0
  const above = (k: number) => payload + stages.slice(k).reduce((m, s, j) => m + s.dry_kg + prop[k + j], 0)
  const total = stages.reduce((v, s, k) => v + deltaV(above(k) - s.prop_kg, s.prop_kg, s.engine.isp_s), 0)
  const spent = burns.map((dv) => {
    let used = 0, seconds = 0
    while (dv > 1e-9 && i < stages.length) {
      const { isp_s, thrust_n } = stages[i].engine, m = above(i)
      const c = burnCost(dv, m, thrust_n, isp_s)
      if (c.used <= prop[i]) {
        prop[i] -= c.used; used += c.used; seconds += c.seconds; dv = 0
      } else {
        const can = deltaV(m - prop[i], prop[i], isp_s)
        used += prop[i]; seconds += burnCost(can, m, thrust_n, isp_s).seconds; dv -= can
        prop[i] = 0
        // O último não se solta: a nave é ele.
        if (i === stages.length - 1) break
        i++
      }
    }
    return { used, seconds, stage: Math.min(i, stages.length - 1), short: dv > 1e-6 ? dv : 0, mass: stages.length ? above(i) : payload }
  })
  let left = 0
  for (let k = i; k < stages.length; k++) left += deltaV(above(k) - prop[k], prop[k], stages[k].engine.isp_s)
  return { spent, left, total }
}

/** Δv que o propelente dá, m/s. */
export const deltaV = (dry: number, prop: number, isp: number) => isp * 9.80665 * Math.log((dry + prop) / dry)

/** Azimute, elevação e distância da estação até `r`. */
export function lookAt(site: { lat: number; lon: number }, r: V3, ms: number) {
  const g = gmst(ms) + site.lon * RAD, la = site.lat * RAD
  const up: V3 = [cos(la) * cos(g), cos(la) * sin(g), sin(la)], east: V3 = [-sin(g), cos(g), 0], north = cross(up, east)
  const d = sub(r, mul(up, BODY.earth.radius))
  const range = norm(d)
  return { az: ((Math.atan2(dot(d, east), dot(d, north)) / RAD) + 360) % 360, el: Math.asin(clamp1(dot(d, up) / range)) / RAD, range }
}

/** Latitude e longitude (esféricas) debaixo de `r`. */
export function below(r: V3, ms: number) {
  const lon = Math.atan2(r[1], r[0]) - gmst(ms)
  return { lat: Math.asin(clamp1(r[2] / norm(r))) / RAD, lon: (((lon / RAD + 180) % 360) + 360) % 360 - 180 }
}
