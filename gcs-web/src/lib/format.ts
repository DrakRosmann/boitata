import { getLang, num, t } from './i18n'

const p2 = (n: number) => String(n).padStart(2, '0')

/** hh:mm:ss */
export const fmtTime = (s: number) => {
  const v = Math.max(0, Math.floor(s))
  return `${p2(Math.floor(v / 3600))}:${p2(Math.floor((v % 3600) / 60))}:${p2(v % 60)}`
}

/** Relógio da contagem: T- antes (arredonda para cima, como um relógio de contagem), T+ depois. */
export function fmtCount(left: number): string {
  const up = left > 0
  const v = up ? Math.ceil(left) : Math.floor(-left)
  const h = Math.floor(v / 3600)
  return `T${up ? '−' : '+'}${h ? `${h}:` : ''}${p2(Math.floor((v % 3600) / 60))}:${p2(v % 60)}`
}

/** Distância com a unidade que cabe: 850 m, 2,43 km, 185 km. */
export const fmtDist = (m: number) =>
  Math.abs(m) >= 100_000 ? `${num(m / 1000, 0)} km` : Math.abs(m) >= 10_000 ? `${num(m / 1000, 1)} km` : Math.abs(m) >= 1000 ? `${num(m / 1000, 2)} km` : `${num(m, 0)} m`

export const fmtDuration = (s: number) =>
  s >= 3600 ? `${Math.floor(s / 3600)} h ${p2(Math.floor((s % 3600) / 60))} min`
    : s >= 60 ? `${Math.floor(s / 60)} min ${p2(Math.floor(s % 60))} s` : `${num(s, s < 10 ? 1 : 0)} s`

/** Tempo de voo: com casas no começo, depois minutos, horas e dias. */
export const tPlus = (s: number) => (s < 1000 ? `T+${num(s, s < 100 ? 1 : 0)}` : `T+${until(s * 1000)}`)
/** Quanto falta, curto: 12 min, 3 h 05 min, 41 d. */
export const until = (ms: number) => (Math.abs(ms) > 172.8e6 ? `${num(ms / 86.4e6, 1)} d` : fmtDuration(Math.abs(ms) / 1000))

const loc = () => (getLang() === 'pt' ? 'pt-BR' : 'en-GB')
export const clock = (ms: number) => new Date(ms).toLocaleTimeString(loc(), { hour12: false })
export const dateTime = (ms: number) => new Date(ms).toLocaleString(loc(), { dateStyle: 'short', timeStyle: 'short' })
export const shortTime = (ms: number) => new Date(ms).toLocaleString(loc(), { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' })

export const cardinal = (deg: number) => {
  const pt = ['N', 'NE', 'L', 'SE', 'S', 'SO', 'O', 'NO'], en = ['N', 'NE', 'E', 'SE', 'S', 'SW', 'W', 'NW']
  return (getLang() === 'pt' ? pt : en)[Math.round((((deg % 360) + 360) % 360) / 45) % 8]
}

/** Número ou travessão quando não há medida. */
export const opt = (v: number | null | undefined, digits = 0) => (v === null || v === undefined || !Number.isFinite(v) ? '—' : num(v, digits))
export const yes = (b: boolean) => (b ? t('sim') : t('não'))
