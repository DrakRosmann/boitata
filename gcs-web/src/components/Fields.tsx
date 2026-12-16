// Campos de formulário que só mandam o valor ao sair ou no Enter.

import { useEffect, useState, type ReactNode } from 'react'

export function NumField({ label, hint, value, onCommit, unit, min, max, disabled, step }: {
  label: string; hint?: string; value: number; onCommit: (v: number) => void; unit?: string; min?: number; max?: number; disabled?: boolean; step?: number
}) {
  const show = (v: number) => String(+v.toFixed(6))
  const [text, setText] = useState(show(value))
  const [bad, setBad] = useState(false)
  useEffect(() => { setText(show(value)); setBad(false) }, [value])
  const commit = () => {
    const v = Number(text.trim().replace(',', '.'))
    if (text.trim() === '' || !Number.isFinite(v) || (min !== undefined && v < min) || (max !== undefined && v > max)) return setBad(true)
    setBad(false)
    if (Math.abs(v - value) > 1e-9) onCommit(v)
  }
  return (
    <label className="nf" title={hint}>
      <span>{label}</span>
      <span className="nfi">
        <input inputMode="decimal" value={text} disabled={disabled} aria-invalid={bad} step={step}
          onChange={(e) => setText(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === 'Enter' && commit()} />
        {unit && <small>{unit}</small>}
      </span>
      {bad && <em>{min !== undefined && max !== undefined ? `${min} – ${max}` : '?'}</em>}
    </label>
  )
}

export function TextField({ label, value, onCommit, placeholder, type = 'text', wide }: { label: string; value: string; onCommit: (v: string) => void; placeholder?: string; type?: string; wide?: boolean }) {
  const [text, setText] = useState(value)
  useEffect(() => setText(value), [value])
  const commit = () => text !== value && onCommit(text)
  return (
    <label className={`nf ${wide ? 'wide' : ''}`}>
      <span>{label}</span>
      <span className="nfi"><input type={type} value={text} placeholder={placeholder} onChange={(e) => setText(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === 'Enter' && commit()} /></span>
    </label>
  )
}

/** Botão que pede confirmação no segundo clique. */
export function Confirm({ children, ask, onConfirm, className = 'btn', disabled, title }: { children: ReactNode; ask: string; onConfirm: () => void; className?: string; disabled?: boolean; title?: string }) {
  const [on, setOn] = useState(false)
  useEffect(() => {
    if (!on) return
    const t = setTimeout(() => setOn(false), 4000)
    return () => clearTimeout(t)
  }, [on])
  return (
    <button type="button" title={title} disabled={disabled} className={`${className} ${on ? 'confirming' : ''}`} onClick={() => { if (on) onConfirm(); setOn(!on) }}>{on ? ask : children}</button>
  )
}

export const Stat = ({ k, v, u, cls }: { k: string; v: ReactNode; u?: string; cls?: string }) => (
  <div className="val"><span>{k}</span><b className={cls}>{v}{u && <small>{u}</small>}</b></div>
)
