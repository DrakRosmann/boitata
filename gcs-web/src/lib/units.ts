import { num, t as tr } from './i18n'

/** Massa com a unidade que cabe: 10,8 g, 4,2 kg, 62,0 t. */
export const fmtMass = (kg: number) => (kg >= 1000 ? `${num(kg / 1000, kg >= 100_000 ? 0 : 1)} t` : kg >= 1 || kg === 0 ? `${num(kg, kg >= 100 || kg === 0 ? 0 : 1)} kg` : `${num(kg * 1000, kg >= 0.1 ? 0 : 1)} g`)
/** Empuxo: 14 N, 1,9 kN, 4,90 MN. */
export const fmtForce = (n: number) => (n >= 1e6 ? `${num(n / 1e6, 2)} MN` : n >= 1000 ? `${num(n / 1000, n >= 100_000 ? 0 : 1)} kN` : `${num(n, 0)} N`)

/** Distância como se diz no espaço: km ou milhões de km. */
export const fmtKm = (km: number) => {
  const a = Math.abs(km)
  return a >= 1e6 ? tr('{n} mi de km', { n: num(km / 1e6, a >= 1e7 ? 1 : 2) }) : `${num(km, a < 10 ? 1 : 0)} km`
}
