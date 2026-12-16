import { num, t as tr } from './i18n'

/** Distância como se diz no espaço: km ou milhões de km. */
export const fmtKm = (km: number) => {
  const a = Math.abs(km)
  return a >= 1e6 ? tr('{n} mi de km', { n: num(km / 1e6, a >= 1e7 ? 1 : 2) }) : `${num(km, a < 10 ? 1 : 0)} km`
}
