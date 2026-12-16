// Controles da reprodução de um voo gravado (.bvoo).

import { useState } from 'react'
import { station, useChannels } from '../lib/store'
import { fmtTime } from '../lib/format'
import { t } from '../lib/i18n'

const SPEEDS = [1, 2, 4, 8, 16]

export function ReplayBar() {
  useChannels('replay')
  const r = station.replay
  const [drag, setDrag] = useState<number | null>(null)
  if (!r) return null
  const pos = drag ?? r.t
  const send = (c: { speed?: number; paused?: boolean; seek?: number }) => station.send({ cmd: 'replay', ...c })
  return (
    <div className="replay" role="group" aria-label={t('Reprodução do voo')}>
      <b className="rtag">{t('REPRODUÇÃO')}</b>
      <button className="btn" onClick={() => send({ paused: !r.paused })} aria-label={r.paused ? t('Continuar') : t('Pausar')}>{r.paused ? '▶' : '❚❚'}</button>
      <span className="rtime">{fmtTime(pos)}</span>
      <input type="range" min={0} max={Math.max(1, r.duration)} step={0.5} value={pos} aria-label={t('Posição no voo')}
        onChange={(e) => setDrag(+e.target.value)}
        onPointerUp={() => { if (drag !== null) send({ seek: drag }); setDrag(null) }}
        onKeyUp={() => { if (drag !== null) send({ seek: drag }); setDrag(null) }} />
      <span className="rtime">{fmtTime(r.duration)}</span>
      <select value={r.speed} onChange={(e) => send({ speed: +e.target.value })} aria-label={t('Velocidade da reprodução')}>
        {SPEEDS.map((s) => <option key={s} value={s}>{s}×</option>)}
      </select>
      <small title={r.file}>{r.file.split(/[\\/]/).pop()}</small>
    </div>
  )
}
