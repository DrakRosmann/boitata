// Contas de atitude da nave, com a mesma convenção do simulador (bridge/src/adcs.rs): corpo com x
// para o nariz, y à direita e z para baixo; o quaternion (w, x, y, z) leva do corpo para fora.

import { add, cross, dot, mul, norm, unit, type State, type V3 } from './astro'

export type Quat = [number, number, number, number]
const DEG = 180 / Math.PI

export const qinv = ([w, x, y, z]: Quat): Quat => [w, -x, -y, -z]
export const qmul = ([a, b, c, d]: Quat, [e, f, g, h]: Quat): Quat => [a * e - b * f - c * g - d * h, a * f + b * e + c * h - d * g, a * g - b * h + c * e + d * f, a * h + b * g - c * f + d * e]
export const qunit = (q: Quat): Quat => { const n = Math.hypot(...q) || 1; return [q[0] / n, q[1] / n, q[2] / n, q[3] / n] }
/** Leva um vetor do corpo para fora. */
export function rotate([w, x, y, z]: Quat, v: V3): V3 {
  const u: V3 = [x, y, z], t = mul(cross(u, v), 2)
  return add(add(v, mul(t, w)), cross(u, t))
}
/** Giro de eixo vezes ângulo, em graus. */
export function qturn(v: V3): Quat {
  const a = norm(v) / DEG
  if (a < 1e-9) return [1, 0, 0, 0]
  const k = Math.sin(a / 2) / a / DEG
  return [Math.cos(a / 2), v[0] * k, v[1] * k, v[2] * k]
}
/** Ângulo entre duas atitudes, graus. */
export const qangle = (a: Quat, b: Quat) => 2 * Math.acos(Math.min(1, Math.abs(a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]))) * DEG
/** Anda uma fração do caminho de `a` até `b`. */
export function toward(a: Quat, b: Quat, k: number): Quat {
  const s = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3] < 0 ? -1 : 1
  return qunit(a.map((c, i) => c + (b[i] * s - c) * k) as Quat)
}

export function fromAxes(x: V3, y: V3, z: V3): Quat {
  const t = x[0] + y[1] + z[2]
  if (t > 0) { const s = Math.sqrt(t + 1) * 2; return qunit([s / 4, (y[2] - z[1]) / s, (z[0] - x[2]) / s, (x[1] - y[0]) / s]) }
  if (x[0] > y[1] && x[0] > z[2]) { const s = Math.sqrt(1 + x[0] - y[1] - z[2]) * 2; return qunit([(y[2] - z[1]) / s, s / 4, (y[0] + x[1]) / s, (z[0] + x[2]) / s]) }
  if (y[1] > z[2]) { const s = Math.sqrt(1 + y[1] - x[0] - z[2]) * 2; return qunit([(z[0] - x[2]) / s, (y[0] + x[1]) / s, s / 4, (z[1] + y[2]) / s]) }
  const s = Math.sqrt(1 + z[2] - x[0] - y[1]) * 2
  return qunit([(x[1] - y[0]) / s, (z[0] + x[2]) / s, (z[1] + y[2]) / s, s / 4])
}
/** Horizonte local: x para a frente, y à direita, z para o centro do astro. `s` em relação a ele. */
export function lvlh(s: State): Quat {
  const z = unit(mul(s.r, -1)), x = unit(add(s.v, mul(z, -dot(s.v, z))))
  return fromAxes(x, cross(z, x), z)
}

export interface Angles { roll: number; pitch: number; yaw: number }
/** Arfagem (nariz para cima), guinada (para a direita) e rolagem (para a direita), graus. */
export function euler([w, x, y, z]: Quat): Angles {
  return {
    roll: Math.atan2(2 * (w * x + y * z), 1 - 2 * (x * x + y * y)) * DEG,
    pitch: Math.asin(Math.max(-1, Math.min(1, 2 * (w * y - z * x)))) * DEG,
    yaw: Math.atan2(2 * (w * z + x * y), 1 - 2 * (y * y + z * z)) * DEG,
  }
}
/** A atitude `q` vista de `ref`. */
export const seen = (ref: Quat, q: Quat): Angles => euler(qmul(qinv(ref), q))

/** Direções que servem de referência, em relação ao astro que manda. */
export function directions(s: State): Record<'pro' | 'retro' | 'nor' | 'anti' | 'out' | 'nadir', V3> {
  const pro = unit(s.v), nor = unit(cross(s.r, s.v)), out = unit(s.r)
  return { pro, retro: mul(pro, -1), nor, anti: mul(nor, -1), out, nadir: mul(out, -1) }
}

/** Limites do mecanismo de acoplagem, os mesmos de bridge/src/dock.rs. */
export const LIMIT = { lateral: 0.1, closing: 0.15, side: 0.04, angle: 4 }
export interface DockNow { pos: V3; vel: V3; angles: Angles }
/** O que ainda impede de encostar; `soon` = vale olhar já, mesmo de longe. */
export function dockChecks({ pos, vel, angles: a }: DockNow) {
  const tilt = Math.hypot(a.pitch, a.yaw), side = Math.hypot(pos[1], pos[2]), drift = Math.hypot(vel[1], vel[2])
  return [
    { id: 'side', value: side, limit: LIMIT.lateral, ok: side <= LIMIT.lateral },
    { id: 'closing', value: vel[0], limit: LIMIT.closing, ok: vel[0] > 0 && vel[0] <= LIMIT.closing },
    { id: 'drift', value: drift, limit: LIMIT.side, ok: drift <= LIMIT.side },
    { id: 'tilt', value: tilt, limit: LIMIT.angle, ok: tilt <= LIMIT.angle },
    { id: 'roll', value: Math.abs(a.roll), limit: LIMIT.angle, ok: Math.abs(a.roll) <= LIMIT.angle },
  ]
}
