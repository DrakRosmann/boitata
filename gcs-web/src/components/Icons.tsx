import type { ReactNode } from 'react'

const S = ({ children, fill = false, size }: { children: ReactNode; fill?: boolean; size?: number }) => (
  <svg className={fill ? 'i f' : 'i'} viewBox="0 0 24 24" style={size ? { width: size, height: size } : undefined} aria-hidden="true">
    {children}
  </svg>
)

export const Icon = {
  chevron: (p: { size?: number }) => <S size={p.size ?? 14}><path d="M6 9l6 6 6-6" /></S>,
  chevronUp: () => <S size={14}><path d="M6 15l6-6 6 6" /></S>,
  gear: () => <S><circle cx="12" cy="12" r="3" /><path d="M12 2.5v2.6M12 18.9v2.6M2.5 12h2.6M18.9 12h2.6M5.3 5.3l1.8 1.8M16.9 16.9l1.8 1.8M5.3 18.7l1.8-1.8M16.9 7.1l1.8-1.8" /><circle cx="12" cy="12" r="6.6" /></S>,
  pin: () => <S><path d="M12 21s-6-5.6-6-10.5a6 6 0 0 1 12 0C18 15.4 12 21 12 21z" /><circle cx="12" cy="10.5" r="2.2" /></S>,
  analyze: () => <S><path d="M14 3H6v18h6" /><path d="M14 3l4 4v4" /><circle cx="17" cy="16.5" r="3" /><path d="M19.2 18.7 22 21.5" /></S>,
  megaphone: () => <S><path d="M3 10v4h3l7 4.5v-13L6 10H3z" /><path d="M16.5 9a4 4 0 0 1 0 6" /></S>,
  satellite: () => <S><path d="M9.5 9.5l5 5" /><path d="M12.5 6.5l5 5-3 3-5-5z" /><path d="M4 4l4.5 4.5M15.5 15.5 20 20" /><path d="M3 8l5-5M16 21l5-5" /></S>,
  radio: () => <S><rect x="3" y="9" width="18" height="10" rx="3" /><circle cx="8" cy="14" r="1.8" /><circle cx="16" cy="14" r="1.8" /><path d="M8 9V4M16 9V4" /></S>,
  pause: () => <S fill><rect x="6.5" y="5" width="4" height="14" rx="1" /><rect x="13.5" y="5" width="4" height="14" rx="1" /></S>,
  play: () => <S fill><path d="M7 4.5v15l12-7.5z" /></S>,
  target: () => <S><circle cx="12" cy="12" r="6.5" /><circle cx="12" cy="12" r="1.5" /><path d="M12 2.5v3M12 18.5v3M2.5 12h3M18.5 12h3" /></S>,
  layers: () => <S><path d="M12 3 2.5 8l9.5 5 9.5-5L12 3z" /><path d="M2.5 13l9.5 5 9.5-5" /></S>,
  plus: () => <S><path d="M12 6v12M6 12h12" /></S>,
  minus: () => <S><path d="M6 12h12" /></S>,
  fit: () => <S><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" /></S>,
  upload: () => <S><path d="M12 16V4M7 9l5-5 5 5" /><path d="M4 16v4h16v-4" /></S>,
  download: () => <S><path d="M12 4v12M7 11l5 5 5-5" /><path d="M4 16v4h16v-4" /></S>,
  antenna: () => <S><path d="M5 12a7 7 0 0 1 14 0M8.5 12a3.5 3.5 0 0 1 7 0" /><path d="M12 12v9" /></S>,
  rocket: () => <S><path d="M12 2.5c3 2.4 4.3 5.6 4.3 9v4.5H7.7v-4.5c0-3.4 1.3-6.6 4.3-9z" /><circle cx="12" cy="9.5" r="1.6" /><path d="M7.7 12.5 5 15.5v3l2.7-1.5M16.3 12.5l2.7 3v3L16.3 17M10.3 18.5 12 21.5l1.7-3" /></S>,
  map: () => <S><path d="M3 6l6-2.5 6 2.5 6-2.5v14.5l-6 2.5-6-2.5-6 2.5zM9 3.5V18M15 6v14.5" /></S>,
  orbit: () => <S><circle cx="12" cy="12" r="3.5" /><ellipse cx="12" cy="12" rx="9.5" ry="4" transform="rotate(-30 12 12)" /><circle cx="19.5" cy="6.8" r="1.4" /></S>,
  stick: () => <S><circle cx="12" cy="12" r="8.5" /><path d="M12 2v5M12 17v5M2 12h5M17 12h5" /><path d="M9 12h6M12 9v6" /></S>,
  voice: () => <S><path d="M4 10v4h3l5 4V6l-5 4z" /><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a8 8 0 0 1 0 11" /></S>,
}

/** Bateria com nível de preenchimento. */
export function BatteryIcon({ pct }: { pct: number }) {
  const p = Math.max(0, Math.min(100, pct)) / 100
  const color = p < 0.2 ? 'var(--red)' : p < 0.35 ? 'var(--amber)' : 'var(--green)'
  return (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <rect x="7.5" y="4" width="9" height="17" rx="1.5" />
      <path d="M10 2h4" />
      <rect x="9.3" y={6 + 13 * (1 - p)} width="5.4" height={13 * p} rx=".5" style={{ fill: color, stroke: 'none' }} />
    </svg>
  )
}
