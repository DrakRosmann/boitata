// Gráfico de linhas no tempo: um eixo só, mira com valores ao passar o mouse e marcas de evento.

import { useEffect, useMemo, useRef, useState } from 'react'
import { num } from '../lib/i18n'

export interface Series { name: string; /** 1 ou 2: cor da paleta */ slot: 1 | 2; pts: [number, number][] }
export interface Mark { x: number; label: string }

/** No máximo `n` baldes, guardando o mínimo e o máximo de cada um (picos não somem). */
export function thin(pts: [number, number][], n: number): [number, number][] {
  if (pts.length <= n * 2) return pts
  const out: [number, number][] = []
  const size = pts.length / n
  for (let i = 0; i < n; i++) {
    const b = pts.slice(Math.floor(i * size), Math.floor((i + 1) * size))
    let lo = b[0], hi = b[0]
    for (const p of b) {
      if (p[1] < lo[1]) lo = p
      if (p[1] > hi[1]) hi = p
    }
    out.push(...(lo[0] <= hi[0] ? [lo, hi] : [hi, lo]))
  }
  return out
}

/** Divisões redondas do eixo. */
export function ticks(lo: number, hi: number, n: number): number[] {
  const raw = (hi - lo) / n
  if (!(raw > 0)) return [lo]
  const mag = 10 ** Math.floor(Math.log10(raw))
  const step = [1, 2, 5, 10].map((k) => k * mag).find((s) => s >= raw)!
  const out: number[] = []
  for (let v = Math.ceil(lo / step - 1e-9) * step; v <= hi + step * 1e-9; v += step) out.push(Math.abs(v) < step * 1e-9 ? 0 : v)
  return out
}

function nearest(pts: [number, number][], x: number): [number, number] | null {
  if (!pts.length) return null
  let a = 0, b = pts.length - 1
  while (b - a > 1) {
    const m = (a + b) >> 1
    if (pts[m][0] < x) a = m
    else b = m
  }
  return Math.abs(pts[a][0] - x) < Math.abs(pts[b][0] - x) ? pts[a] : pts[b]
}

const M = { l: 48, r: 10, t: 8, b: 20 }

export function Chart({ title, unit, series, marks = [], height = 170, digits = 0, zero = false, span = 1e-6, time = 's' }: {
  /** Unidade do eixo de baixo. */
  time?: string
  title: string; unit: string; series: Series[]; marks?: Mark[]; height?: number; digits?: number; zero?: boolean
  /** Menor faixa do eixo: sem ela, o ruído de uma medida parada enche o gráfico. */
  span?: number
}) {
  const box = useRef<HTMLDivElement>(null)
  const [w, setW] = useState(420)
  const [at, setAt] = useState<number | null>(null)
  useEffect(() => {
    const o = new ResizeObserver((e) => setW(Math.max(160, e[0].contentRect.width)))
    o.observe(box.current!)
    return () => o.disconnect()
  }, [])
  const has = series.some((s) => s.pts.length > 1)
  const g = useMemo(() => {
    let x0 = Infinity, x1 = -Infinity, y0 = zero ? 0 : Infinity, y1 = -Infinity
    for (const s of series) for (const [x, y] of s.pts) {
      if (x < x0) x0 = x
      if (x > x1) x1 = x
      if (y < y0) y0 = y
      if (y > y1) y1 = y
    }
    if (!(y1 > y0)) { y0 = Number.isFinite(y0) ? y0 : 0; y1 = y0 }
    if (y1 - y0 < Math.max(span, 1e-6)) {
      const more = (span > 1e-6 ? span : 2) - (y1 - y0)
      if (!zero) y0 -= more / 2
      y1 += zero ? more : more / 2
    }
    const pad = (y1 - y0) * 0.06
    y1 += pad
    if (!zero || y0 < 0) y0 -= pad
    const X = (x: number) => M.l + ((x - x0) / (x1 - x0 || 1)) * (w - M.l - M.r)
    const Y = (y: number) => M.t + (1 - (y - y0) / (y1 - y0)) * (height - M.t - M.b)
    const paths = series.map((s) => thin(s.pts, Math.floor(w)).map(([x, y], i) => `${i ? 'L' : 'M'}${X(x).toFixed(1)},${Y(y).toFixed(1)}`).join(''))
    return { x0, x1, y0, y1, X, Y, paths }
  }, [series, w, height, zero, span])

  const hover = at === null || !has ? null : series.map((s) => nearest(s.pts, at))
  const tip = hover?.find((p) => p)
  const mark = tip && marks.find((m) => Math.abs(g.X(m.x) - g.X(tip[0])) < 6)
  const yt = ticks(g.y0, g.y1, Math.max(4, Math.floor(height / 36)))
  const big = Math.max(Math.abs(g.y0), Math.abs(g.y1)) >= 10_000
  const yl = (v: number) => (big ? `${num(v / 1000, Number.isInteger(v / 1000) ? 0 : 1)}k` : num(v, yt.length > 1 && yt[1] - yt[0] < 1 ? (yt[1] - yt[0] < 0.1 ? 2 : 1) : 0))

  return (
    <div className="chart">
      <header>
        <span>{title} <small className="muted">{unit}</small></span>
        {series.length > 1 && <span className="lgd">{series.map((s) => <span key={s.name}><i className={`key s${s.slot}`} />{s.name}</span>)}</span>}
      </header>
      <div ref={box} style={{ position: 'relative', height }}>
        {has ? (
          <svg width={w} height={height} role="img" aria-label={title}
            onPointerMove={(e) => {
              const r = e.currentTarget.getBoundingClientRect()
              setAt(g.x0 + ((e.clientX - r.left - M.l) / (w - M.l - M.r)) * (g.x1 - g.x0))
            }} onPointerLeave={() => setAt(null)}>
            {yt.map((v) => <g key={v}><line className="gr" x1={M.l} x2={w - M.r} y1={g.Y(v)} y2={g.Y(v)} /><text className="ax" x={M.l - 6} y={g.Y(v) + 3.5} textAnchor="end">{yl(v)}</text></g>)}
            {ticks(g.x0, g.x1, Math.max(3, Math.floor(w / 80))).map((v) => <text key={v} className="ax" x={g.X(v)} y={height - 5} textAnchor="middle">{num(v, v % 1 ? 1 : 0)} {time}</text>)}
            {marks.filter((m) => m.x >= g.x0 && m.x <= g.x1).map((m, i) => <line key={i} className="mk" x1={g.X(m.x)} x2={g.X(m.x)} y1={M.t} y2={height - M.b} />)}
            {g.paths.map((d, i) => <path key={i} className={`ln s${series[i].slot}`} d={d} />)}
            {tip && <line className="cross" x1={g.X(tip[0])} x2={g.X(tip[0])} y1={M.t} y2={height - M.b} />}
            {hover?.map((p, i) => p && <circle key={i} className={`pt s${series[i].slot}`} cx={g.X(p[0])} cy={g.Y(p[1])} r={4} />)}
          </svg>
        ) : <div className="nodata">—</div>}
        {tip && (
          <div className="ctip" style={g.X(tip[0]) > w / 2 ? { right: w - g.X(tip[0]) + 10 } : { left: g.X(tip[0]) + 10 }}>
            <small>{num(tip[0], 1)} {time}{mark ? ` · ${mark.label}` : ''}</small>
            {hover!.map((p, i) => p && <div key={i}>{series.length > 1 && <i className={`key s${series[i].slot}`} />}<b>{num(p[1], digits)}</b> {unit}{series.length > 1 && <small> {series[i].name}</small>}</div>)}
          </div>
        )}
      </div>
    </div>
  )
}
