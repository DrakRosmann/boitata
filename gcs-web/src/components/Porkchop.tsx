// Janelas para um planeta: Δv total por data de saída e duração da viagem. Quanto mais claro
// (no tema escuro) ou mais escuro (no claro), mais barato.

import { useEffect, useRef, useState } from 'react'
import { DAY, type Window } from '../lib/astro'
import { getLang, num, t as tr } from '../lib/i18n'
import { station } from '../lib/store'

const date = (ms: number) => new Date(ms).toLocaleDateString(getLang() === 'pt' ? 'pt-BR' : 'en-GB', { day: '2-digit', month: 'short', year: 'numeric' })
const days = (w: Window) => (w.arrive - w.depart) / DAY
const RAMP = { dark: [[38, 43, 54], [154, 200, 250]], light: [[232, 237, 244], [18, 72, 150]] }
/** Acima do mínimo mais isto, km/s, a cor já é a do fundo. */
const SPAN = 4

/** As melhores saídas, uma por estação do ano orbital. */
export function bestWindows(rows: Window[], n = 4): Window[] {
  const out: Window[] = []
  for (const w of [...rows].sort((a, b) => a.dv - b.dv)) {
    if (out.length === n) break
    if (out.every((o) => Math.abs(o.depart - w.depart) > 150 * DAY)) out.push(w)
  }
  return out
}

export function Porkchop({ rows, best, value, onPick }: { rows: Window[]; best: Window; value: Window | null; onPick: (w: Window) => void }) {
  const ref = useRef<HTMLCanvasElement>(null)
  const [over, setOver] = useState<Window | null>(null)
  const xs = [...new Set(rows.map((r) => r.depart))].sort((a, b) => a - b), ys = [...new Set(rows.map((r) => Math.round(days(r))))].sort((a, b) => a - b)
  const theme = station.settings.theme
  useEffect(() => {
    const c = ref.current!, g = c.getContext('2d')!
    c.width = xs.length
    c.height = ys.length
    const [lo, hi] = RAMP[theme]
    const img = g.createImageData(c.width, c.height)
    for (const r of rows) {
      const k = Math.max(0, 1 - (r.dv - best.dv) / SPAN) ** 1.5
      const i = 4 * (xs.indexOf(r.depart) + (ys.length - 1 - ys.indexOf(Math.round(days(r)))) * c.width)
      img.data.set([...lo.map((v, j) => v + (hi[j] - v) * k), 255], i)
    }
    g.putImageData(img, 0, 0)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rows, theme])
  const at = (e: React.MouseEvent) => {
    const b = ref.current!.getBoundingClientRect()
    const d = xs[Math.min(xs.length - 1, Math.max(0, Math.floor(((e.clientX - b.left) / b.width) * xs.length)))]
    const f = ys[ys.length - 1 - Math.min(ys.length - 1, Math.max(0, Math.floor(((e.clientY - b.top) / b.height) * ys.length)))]
    return rows.find((r) => r.depart === d && Math.round(days(r)) === f) ?? null
  }
  const w = over ?? value ?? best
  const pos = value && { left: `${((value.depart - xs[0]) / (xs[xs.length - 1] - xs[0])) * 100}%`, bottom: `${((days(value) - ys[0]) / (ys[ys.length - 1] - ys[0])) * 100}%` }
  return (
    <div className="pork">
      <div className="pbox">
        <canvas ref={ref} role="img" aria-label={tr('Δv por data de saída e duração')} onMouseMove={(e) => setOver(at(e))} onMouseLeave={() => setOver(null)} onClick={(e) => { const x = at(e); if (x) onPick(x) }} />
        {pos && <i style={pos} />}
        <span className="y1">{tr('{n} dias', { n: ys[ys.length - 1] })}</span><span className="y0">{tr('{n} dias', { n: ys[0] })}</span>
      </div>
      <div className="px"><span>{date(xs[0])}</span><span>{tr('saída')}</span><span>{date(xs[xs.length - 1])}</span></div>
      <p className="hint">{tr('{a} → {b}, {n} dias: {v} km/s', { a: date(w.depart), b: date(w.arrive), n: num(days(w), 0), v: num(w.dv, 2) })}</p>
      <div className="sub">{tr('Melhores saídas')}</div>
      {bestWindows([best, ...rows]).map((b) => (
        <button key={b.depart} className={`wrow ${value && Math.abs(value.depart - b.depart) < DAY ? 'sel' : ''}`} onClick={() => onPick(b)}>
          <span>{date(b.depart)}</span><small>{tr('{n} dias', { n: num(days(b), 0) })}</small><b>{num(b.dv, 2)} km/s</b>
        </button>
      ))}
    </div>
  )
}
