// Instrumentos da tela Pilotar: o anel com rolagem, arfagem e guinada, a bola de navegação, os
// manches, os mostradores em arco e o desenho da nave com os propulsores.

import { useEffect, useRef, type ReactNode } from 'react'
import { position, sub, unit, type V3 } from '../lib/astro'
import { directions, lvlh, qinv, qmul, rotate, type Quat } from '../lib/attitude'
import { num, t as tr } from '../lib/i18n'
import { pilot, type Live } from '../lib/pilot'
import { useChannels } from '../lib/store'

const signed = (v: number, d: number) => `${v > 0.5 * 10 ** -d ? '+' : ''}${num(v, d)}`.replace('-', '−')

// ---------- o anel ----------

/** Marcas no céu: onde ficam as direções que interessam. */
const MARKS = ['pro', 'retro', 'nor', 'anti', 'out', 'nadir', 'sun', 'goal', 'path', 'port'] as const
type Mark = (typeof MARKS)[number]
const SHAPE: Record<Mark, ReactNode> = {
  pro: <><circle r="7" /><path d="M0-7v-6M-7 0h-6M7 0h6" /></>,
  retro: <><circle r="7" /><path d="M-5-5 5 5M-5 5 5-5M0-7v-6M-7 5l-5 4M7 5l5 4" /></>,
  nor: <path d="M0-9 9 7H-9z" />,
  anti: <path d="M0 9 9-7H-9zM0-7v-6" />,
  out: <><circle r="7" /><circle r="1.5" /></>,
  nadir: <><circle r="7" /><path d="M-5-5 5 5M-5 5 5-5" /></>,
  sun: <><circle r="5" /><path d="M0-8v-4M0 8v4M-8 0h-4M8 0h4M-6-6l-3-3M6 6l3 3M-6 6l-3 3M6-6l3-3" /></>,
  goal: <><circle r="13" /><path d="M0-17v8M0 17V9M-17 0h8M17 0H9" /></>,
  path: <path d="M0-9 9 0 0 9-9 0zM0-3v6M-3 0h6" />,
  port: <path d="M-4-5h8V5h-8zM-13-4h6v8h-6zM7-4h6v8H7z" />,
}
const markName = (m: Mark) => ({ pro: tr('progrado'), retro: tr('retrógrado'), nor: tr('normal'), anti: tr('antinormal'), out: tr('para cima'), nadir: tr('para o chão'), sun: tr('Sol'), goal: '', path: tr('para onde vai'), port: tr('estação') })[m]

/** Direções, no referencial inercial, das marcas que valem agora. */
function marks(l: Live, port: V3 | null): Partial<Record<Mark, V3>> {
  const goal = rotate(l.dock ? l.dock.q : l.goal, [1, 0, 0])
  // Perto do porto interessa para onde a nave anda em relação a ele, e não em volta da Terra.
  if (l.dock) return { goal, ...(l.dock.state !== 'Docked' && Math.hypot(...l.dock.vel) > 0.01 && l.dock.vel[0] > 0 ? { path: unit(rotate(l.dock.q, l.dock.vel)) } : {}) }
  return { ...directions(l.rel), sun: unit(sub(position('sun', l.ms), l.state.r)), goal, ...(port ? { port } : {}) }
}

/** Desenha tudo que se move a cada quadro; `fov` é o da câmera, na vertical. */
export function drawHud(svg: SVGSVGElement, l: Live, fov: number, port: V3 | null = null) {
  const w = svg.clientWidth, h = svg.clientHeight
  if (!w || !h) return
  const back = qinv(l.q), k = h / 2 / Math.tan((fov * Math.PI) / 360)
  const at = marks(l, port)
  const R = +svg.dataset.r!
  for (const m of MARKS) {
    const g = svg.querySelector<SVGGElement>(`[data-m=${m}]`)!
    const d = at[m] && rotate(back, at[m])
    let p: [number, number] | null = d && d[0] > 0.05 ? [(d[1] / d[0]) * k, (d[2] / d[0]) * k] : null
    let edge = false
    if (m === 'goal' && d) {
      // Fora do anel, encosta na borda: mostra para que lado virar.
      const q: [number, number] = p ?? [d[1] * 1e4, d[2] * 1e4], n = Math.hypot(...q)
      edge = n > R - 20
      p = edge ? [(q[0] / n) * (R - 20), (q[1] / n) * (R - 20)] : q
    } else if (p && (Math.abs(p[0]) > w / 2 - 12 || Math.abs(p[1]) > h / 2 - 12)) p = null
    g.style.display = p ? '' : 'none'
    if (p) g.setAttribute('transform', `translate(${p[0].toFixed(1)},${p[1].toFixed(1)})`)
    g.classList.toggle('edge', edge)
    g.classList.toggle('mid', !!p && Math.hypot(...p) < 40)
  }
  const lim = (v: number) => Math.max(-32, Math.min(32, v))
  const turn = (id: string, deg: number) => svg.querySelector(`[data-p=${id}]`)!.setAttribute('transform', `rotate(${deg.toFixed(2)})`)
  // Cada ponteiro fica do lado para onde falta virar.
  turn('roll', -l.error.roll)
  turn('pitch', lim(l.error.pitch * 2))
  turn('yaw', lim(l.error.yaw * 2))
}

/** O anel com as três medidas, a mira no meio e, perto do porto, o que falta em cada eixo. */
export function Ring({ r }: { r: number }) {
  useChannels('telemetry', 'sim')
  const l = pilot.view
  const small = r < 170
  const read = (x: number, y: number, name: string, err: number, rate: number, ok: boolean) => (
    <g transform={`translate(${x},${y})`} className="read">
      <text y={small ? -13 : -19} className="lab">{name}</text>
      <text y={small ? 4 : 5} className={ok ? 'err ok' : 'err'}>{signed(err, 1)}°</text>
      <text y={small ? 19 : 24} className="rate">{signed(rate, 2)} °/s</text>
    </g>
  )
  const d = l?.dock
  const tol = d ? 4 : 1
  const inner = r - (small ? 34 : 48)
  return (
    <>
      <circle r={r} className="band" /><circle r={r - 11} className="edgel" /><circle r={r + 11} className="edgel" />
      {Array.from({ length: 72 }, (_, i) => <line key={i} x1={0} x2={0} y1={-r - 11} y2={-r - 11 + (i % 6 ? 6 : 13)} transform={`rotate(${i * 5})`} className={i % 6 ? 'tick' : 'tick big'} />)}
      <path d={`M0,${-r - 13}l-7,-11h14z`} className="index" />
      <g data-p="roll"><path d={`M0,${-r + 12}l-8,13h16z`} className="cue" /></g>
      <g data-p="pitch"><path d={`M${r - 12},0l-13,-8v16z`} className="cue" /></g>
      <g data-p="yaw"><path d={`M0,${r - 12}l-8,-13h16z`} className="cue" /></g>
      <path d={`M${r - 24},0h-12M0,${r - 24}v-12`} className="zero" />
      <path d="M-34,0h-22M34,0h22M0,-34v-22M0,34v22M-6,0h12M0,-6v12" className="cross" />
      {[[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([x, y]) => <path key={`${x}${y}`} d={`M${x * 78},${y * 60}v${y * 18}h${-x * 18}`} className="bracket" />)}
      {MARKS.map((m) => <g key={m} data-m={m} className={`amk ${m}`} style={{ display: 'none' }}>{SHAPE[m]}{markName(m) && <text y="26">{markName(m)}</text>}</g>)}
      {l && <>
        {read(0, -inner + (small ? 6 : 8), tr('Rolagem'), l.error.roll, l.rate[0], Math.abs(l.error.roll) <= tol)}
        {read(inner - (small ? 24 : 34), 0, tr('Arfagem'), l.error.pitch, l.rate[1], Math.abs(l.error.pitch) <= tol)}
        {read(0, inner - (small ? 12 : 14), tr('Guinada'), l.error.yaw, l.rate[2], Math.abs(l.error.yaw) <= tol)}
        {d && <g className="xyz" transform={`translate(${-inner - (small ? 10 : 14)},0)`}>
          {([['X', d.pos[0]], ['Y', d.pos[1]], ['Z', d.pos[2]]] as const).map(([n, v], i) => <g key={n} transform={`translate(0,${(i - 1) * (small ? 17 : 24) + 5})`}><text className="lab">{n}</text><text x={small ? 14 : 18} className="num">{num(v, Math.abs(v) < 10 ? 2 : 1).replace('-', '−')} m</text></g>)}
        </g>}
        {d && <>
          <g className="read" transform={`translate(${-r * 0.5},${r * 0.62})`}><text y="-18" className="lab">{tr('Distância')}</text><text y="4" className="err">{num(Math.hypot(...d.pos), d.pos[0] < 10 ? 2 : 1)} m</text></g>
          <g className="read" transform={`translate(${r * 0.5},${r * 0.62})`}><text y="-18" className="lab">{tr('Chegando a')}</text><text y="4" className={`err ${d.vel[0] > speedLimit(d.pos[0]) ? 'bad' : ''}`}>{num(d.vel[0], 2).replace('-', '−')} m/s</text></g>
        </>}
      </>}
    </>
  )
}
/** Quanto dá para vir depressa a esta distância e ainda frear com folga. */
export const speedLimit = (x: number) => (x > 5 ? Math.max(0.2, Math.min(2, x / 45)) : 0.15)

// ---------- bola de navegação ----------

const SIZE = 168
/** Esfera do horizonte local: céu claro, chão escuro, uma linha a cada 30°. */
export function drawBall(c: HTMLCanvasElement, l: Live) {
  const g = c.getContext('2d')!, n = c.width, img = g.createImageData(n, n), px = img.data
  const q: Quat = qmul(qinv(lvlh(l.rel)), l.q)
  const X = rotate(q, [1, 0, 0]), Y = rotate(q, [0, 1, 0]), Z = rotate(q, [0, 0, 1])
  const R = n / 2 - 1, D = 180 / Math.PI
  for (let j = 0, o = 0; j < n; j++) {
    for (let i = 0; i < n; i++, o += 4) {
      const u = (i + 0.5 - n / 2) / R, v = (j + 0.5 - n / 2) / R, s = u * u + v * v
      if (s > 1) continue
      const w = Math.sqrt(1 - s)
      const x = X[0] * w + Y[0] * u + Z[0] * v, y = X[1] * w + Y[1] * u + Z[1] * v, z = X[2] * w + Y[2] * u + Z[2] * v
      const pitch = Math.asin(Math.max(-1, Math.min(1, -z))) * D, head = Math.atan2(y, x) * D
      const near = (a: number, step: number) => Math.abs(a - Math.round(a / step) * step)
      const cos = Math.cos(pitch / D), wide = 0.55 + s
      const line = Math.abs(pitch) < 0.9 * wide ? 3 : near(pitch, 30) < 0.55 * wide ? 1 : Math.abs(pitch) < 86 && near(head, 30) * cos < 0.5 * wide ? 1 : 0
      const shade = 0.55 + 0.45 * w
      const sky = pitch > 0
      const c0 = line === 3 ? [240, 245, 250] : line ? [150, 175, 205] : sky ? [44, 104, 178] : [72, 58, 50]
      px[o] = c0[0] * shade; px[o + 1] = c0[1] * shade; px[o + 2] = c0[2] * shade
      px[o + 3] = 255 * Math.min(1, (1 - Math.sqrt(s)) * R + 0.5)
    }
  }
  g.putImageData(img, 0, 0)
}

export function Ball({ canvas }: { canvas: React.RefObject<HTMLCanvasElement | null> }) {
  useChannels('telemetry')
  const l = pilot.view
  const cell = (k: string, v?: number) => <div><span>{k}</span><b>{v === undefined ? '—' : `${signed(v, 1)}°`}</b></div>
  return (
    <div className="ballrow">
      <div className="ball"><canvas ref={canvas} width={SIZE} height={SIZE} role="img" aria-label={tr('Atitude em relação ao horizonte local')} /><svg viewBox="-50 -50 100 100" aria-hidden="true"><path d="M-30,0h16l6,7M30,0h-16l-6,7" /><circle r="2" /></svg></div>
      <div className="ballnum">{cell(tr('Arfagem'), l?.level.pitch)}{cell(tr('Guinada'), l?.level.yaw)}{cell(tr('Rolagem'), l?.level.roll)}</div>
    </div>
  )
}

// ---------- manches ----------

export interface Key { id: string; key: string; hint: string; label: string; at: string; icon: ReactNode; go: () => void }
const ARROW = { up: 'M12 19V6M6 12l6-6 6 6', down: 'M12 5v13M6 12l6 6 6-6', left: 'M19 12H6M12 6l-6 6 6 6', right: 'M5 12h13M12 6l6 6-6 6' }
const svg = (d: string) => <svg className="i" viewBox="0 0 24 24" aria-hidden="true"><path d={d} /></svg>
export const PADICON = {
  up: svg(ARROW.up), down: svg(ARROW.down), left: svg(ARROW.left), right: svg(ARROW.right),
  fore: svg('M7 13l5-6 5 6M7 19l5-6 5 6'), aft: svg('M7 5l5 6 5-6M7 11l5 6 5-6'),
  rollL: svg('M5 9a8 8 0 1 1-.5 6M4 4v5.5h5.5'), rollR: svg('M19 9a8 8 0 1 0 .5 6M20 4v5.5h-5.5'),
  stop: svg('M8 8h8v8H8z'),
}

/** Um manche: cada toque é um pedido só. Vale também pelo teclado, enquanto a tela está aberta. */
export function Stick({ title, keys, steps, step, onStep, disabled, children }: {
  title: string; keys: Key[]; steps: { v: number; label: string }[]; step: number; onStep: (v: number) => void; disabled: boolean; children?: ReactNode
}) {
  const now = useRef({ keys, disabled })
  useEffect(() => { now.current = { keys, disabled } })
  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement
      if (e.repeat || e.ctrlKey || e.altKey || e.metaKey || ['INPUT', 'SELECT', 'TEXTAREA'].includes(el.tagName)) return
      const k = now.current.keys.find((x) => x.key === e.key.toLowerCase())
      if (!k || now.current.disabled) return
      e.preventDefault()
      k.go()
      const b = document.querySelector(`[data-key="${k.id}"]`)
      b?.classList.add('hit')
      setTimeout(() => b?.classList.remove('hit'), 140)
    }
    window.addEventListener('keydown', h)
    return () => window.removeEventListener('keydown', h)
  }, [])
  return (
    <section className="stick" aria-label={title}>
      <h4>{title}</h4>
      {children}
      <div className="pad9">
        {keys.map((k) => <button key={k.id} data-key={k.id} className={`pk ${k.at}`} disabled={disabled} title={`${k.label} (${k.hint})`} aria-label={k.label} onClick={k.go}>{k.icon}<kbd>{k.hint}</kbd></button>)}
      </div>
      <div className="seg" role="group" aria-label={tr('Quanto por toque')}>{steps.map((s) => <button key={s.v} aria-pressed={s.v === step} onClick={() => onStep(s.v)}>{s.label}</button>)}</div>
    </section>
  )
}

// ---------- sistemas ----------

/** Mostrador em arco de 240°. */
export function Arc({ k, v, u, part, cls }: { k: string; v: string; u?: string; part: number | null; cls?: string }) {
  const r = 30, len = (240 / 360) * 2 * Math.PI * r, p = Math.max(0, Math.min(1, part ?? 0))
  return (
    <div className={`arc ${cls ?? ''}`}>
      <svg viewBox="-38 -38 76 62" aria-hidden="true">
        <circle r={r} strokeDasharray={`${len} 999`} transform="rotate(150)" className="bg" />
        {part !== null && <circle r={r} strokeDasharray={`${len * p} 999`} transform="rotate(150)" className="fg" />}
        <text y="3">{v}</text><text y="15" className="u">{u}</text>
      </svg>
      <span>{k}</span>
    </div>
  )
}

/** Um bit por propulsor: dois por eixo, primeiro os de girar, depois os de empurrar. */
export const jet = (jets: number, kind: 'turn' | 'push', axis: 0 | 1 | 2, positive: boolean) => ((jets >> ((kind === 'turn' ? 0 : 6) + axis * 2 + (positive ? 0 : 1))) & 1) === 1

/** A nave vista de cima, com o nariz para cima e os propulsores que estão acesos. */
export function CraftArt({ jets, engine, capsule }: { jets: number; engine: boolean; capsule: boolean }) {
  const on = (kind: 'turn' | 'push', axis: 0 | 1 | 2, positive: boolean) => jet(jets, kind, axis, positive)
  const plume = (x: number, y: number, a: number, lit: boolean, i: number) => <path key={i} d="M-3,0L0,14L3,0z" transform={`translate(${x},${y}) rotate(${a})`} className={lit ? 'jet on' : 'jet'} />
  // O jato sai para o lado contrário do empurrão.
  const [fore, aft, right, left] = [on('push', 0, true), on('push', 0, false), on('push', 1, true), on('push', 1, false)]
  const [yawR, yawL] = [on('turn', 2, true), on('turn', 2, false)]
  const dot = (x: number, y: number, lit: boolean, i: string) => <circle key={i} cx={x} cy={y} r="2.6" className={lit ? 'jet on' : 'jet'} />
  const [down, up] = [on('push', 2, true), on('push', 2, false)]
  const [pitchU, pitchD, rollR, rollL] = [on('turn', 1, true), on('turn', 1, false), on('turn', 0, true), on('turn', 0, false)]
  return (
    <svg className="craftart" viewBox="-60 -62 120 130" role="img" aria-label={tr('A nave e os propulsores acesos')}>
      {capsule
        ? <><path d="M-12-42h24l16 46v8h-56v-8z" className="hull" /><path d="M-9-48h18l3 6h-24z" className="hull" /><path d="M-28 14h56v34h-56z" className="hull dim" /><path d="M-28 18l-12 8v18l12-6M28 18l12 8v18l-12-6" className="hull dim" /><rect x="-13" y="-24" width="8" height="10" rx="3" className="glass" /><rect x="5" y="-24" width="8" height="10" rx="3" className="glass" /></>
        : <><rect x="-15" y="-26" width="30" height="56" rx="3" className="hull" /><rect x="-56" y="-12" width="37" height="26" className="wing" /><rect x="19" y="-12" width="37" height="26" className="wing" /><path d="M-19 1h4M15 1h4M0-26v-10M-9-36h18" className="hull" /></>}
      {[plume(-20, capsule ? 49 : 31, 0, fore, 0), plume(20, capsule ? 49 : 31, 0, fore, 1), plume(-11, capsule ? -44 : -28, 180, aft, 2), plume(11, capsule ? -44 : -28, 180, aft, 3)]}
      {[plume(capsule ? -19 : -17, -18, 90, right || yawR, 4), plume(capsule ? 19 : 17, -18, -90, left || yawL, 5), plume(capsule ? -29 : -17, 24, 90, right || yawL, 6), plume(capsule ? 29 : 17, 24, -90, left || yawR, 7)]}
      {[dot(0, -32, pitchU || up, 'a'), dot(0, 20, pitchD || up, 'b'), dot(0, -6, down || pitchD || pitchU, 'c'), dot(-11, 4, rollR, 'd'), dot(11, 4, rollL, 'e')]}
      {engine && <path d={`M-7,${capsule ? 49 : 31}L0,${capsule ? 66 : 58}L7,${capsule ? 49 : 31}z`} className="main" />}
    </svg>
  )
}
