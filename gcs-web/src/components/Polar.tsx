// Céu visto da estação: norte em cima, zênite no centro, horizonte na borda.

import { getLang, t as tr } from '../lib/i18n'
import type { Pass } from '../types'

const R = 88
const xy = (az: number, el: number): [number, number] => {
  const r = R * (1 - Math.max(0, el) / 90), a = (az * Math.PI) / 180
  return [100 + r * Math.sin(a), 100 - r * Math.cos(a)]
}

export function Polar({ pass, now }: { pass: Pass | null; now: { az: number; el: number } | null }) {
  const pts = pass?.track.filter((p) => p[2] >= 0).map((p) => xy(p[1], p[2])) ?? []
  const east = getLang() === 'pt' ? 'L' : 'E', west = getLang() === 'pt' ? 'O' : 'W'
  return (
    <svg className="polar" viewBox="0 0 200 200" role="img" aria-label={tr('Passagem no céu')}>
      {[0, 30, 60].map((e) => <circle key={e} className="gr" cx={100} cy={100} r={R * (1 - e / 90)} />)}
      <path className="gr" d={`M100 ${100 - R}V${100 + R}M${100 - R} 100H${100 + R}`} />
      {[['N', 100, 9], ['S', 100, 198], [east, 194, 103.5], [west, 6, 103.5]].map(([l, x, y]) => <text key={l} className="ax" x={x} y={y} textAnchor="middle">{l}</text>)}
      <text className="ax" x={103} y={100 - (R * 2) / 3 - 2}>30°</text>
      <text className="ax" x={103} y={100 - R / 3 - 2}>60°</text>
      {pts.length > 1 && <path className="ln s1" d={pts.map(([x, y], i) => `${i ? 'L' : 'M'}${x.toFixed(1)},${y.toFixed(1)}`).join('')} />}
      {pts.length > 1 && <circle className="pt s1" cx={pts[0][0]} cy={pts[0][1]} r={3.5}><title>{tr('nasce')}</title></circle>}
      {now && now.el > 0 && <circle className="nowpt" cx={xy(now.az, now.el)[0]} cy={xy(now.az, now.el)[1]} r={5.5} />}
    </svg>
  )
}
