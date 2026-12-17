// Vista 3D: os astros, a trajetória planejada e as manobras, arrastáveis como no KSP. Só desenha
// quando algo muda. Unidade da cena: 1000 km, com o astro em foco na origem; as trajetórias são
// desenhadas em relação a ele.

import * as THREE from 'three'
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js'
import { Line2 } from 'three/examples/jsm/lines/Line2.js'
import { LineGeometry } from 'three/examples/jsm/lines/LineGeometry.js'
import { LineMaterial } from 'three/examples/jsm/lines/LineMaterial.js'
import * as A from './astro'
import { clock, dateTime } from './format'
import { bodyTexture } from './globe'
import { num, t as tr } from './i18n'
import { BODY_NAME } from './labels'
import { mission } from './mission'
import { listen, station } from './store'
import { fmtKm } from './units'

const U = 1000
const { BODY, DAY } = A
const BODIES = Object.keys(BODY) as A.BodyId[]
const DOT: Record<A.BodyId, string> = { earth: '#6ea8e8', moon: '#c4c2be', sun: '#ffd35c', mars: '#e08a5a', venus: '#e6d3a6' }
const NOW_COLOR = '#338ced', PLAN_COLOR = '#e76624'
/** Até onde a trajetória aparece em volta de cada astro, km. */
const REACH: Record<A.BodyId, number> = { earth: 3e6, moon: 200_000, mars: 1.7e6, venus: 1.8e6, sun: Infinity }

const three = (v: A.V3) => new THREE.Vector3(v[0] / U, v[2] / U, -v[1] / U)

interface Sample { t: number; p: THREE.Vector3 }
interface Drawn { pts: Sample[]; leg: number }
interface Marker { el: HTMLElement; pos: THREE.Vector3; hide: boolean }

const AXES = [
  { k: 0, s: 1, cls: 'pro' }, { k: 0, s: -1, cls: 'pro' }, { k: 1, s: 1, cls: 'nor' }, { k: 1, s: -1, cls: 'nor' }, { k: 2, s: 1, cls: 'rad' }, { k: 2, s: -1, cls: 'rad' },
] as const
/** Ordem em que as marcas escolhem lugar. */
const rank = (el: HTMLElement) => ['nd', 'hov', 'tip', 'craft3', 'aps', 'ghostb', 'body', 'site3'].findIndex((c) => el.classList.contains(c))
const axisName = (i: number) => [tr('Progrado'), tr('Retrógrado'), tr('Normal'), tr('Antinormal'), tr('Radial para fora'), tr('Radial para dentro')][i]

export class SpaceView {
  private renderer: THREE.WebGLRenderer
  private scene = new THREE.Scene()
  private camera = new THREE.PerspectiveCamera(45, 1, 0.001, 5e7)
  private controls: OrbitControls
  private over: HTMLDivElement
  private svg: SVGSVGElement
  private bodies = new Map<A.BodyId, THREE.Mesh>()
  private light = new THREE.PointLight('#fff8ec', 3.2, 0, 0)
  private path = new THREE.Group()
  private rings = new THREE.Group()
  private ringsAt = NaN
  private drawn: Drawn[] = []
  private markers = new Map<string, Marker>()
  private stop: (() => void)[] = []
  private dirty = true
  private raf = 0
  private last = 0
  private told = 0
  private fitted = -1
  private seen: A.BodyId | null = null
  private hover: { s: Sample; pinned: boolean } | null = null
  private held: null | { kind: 'axis'; i: number; x: number; y: number; pull: number; dir: [number, number] } | { kind: 'node'; id: number; path: Sample[] } = null
  private w = 1
  private h = 1

  private box: HTMLDivElement

  constructor(box: HTMLDivElement) {
    this.box = box
    this.renderer = new THREE.WebGLRenderer({ antialias: true, logarithmicDepthBuffer: true })
    this.renderer.setPixelRatio(Math.min(2, devicePixelRatio))
    this.renderer.setClearColor('#07090d')
    box.append(this.renderer.domElement)
    this.over = document.createElement('div')
    this.over.className = 'over3'
    this.svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
    this.over.append(this.svg)
    box.append(this.over)

    this.controls = new OrbitControls(this.camera, this.renderer.domElement)
    this.controls.enablePan = false
    this.controls.rotateSpeed = 0.6
    this.controls.zoomSpeed = 1.4
    this.controls.addEventListener('change', () => { this.dirty = true })

    const ball = new THREE.SphereGeometry(1, 96, 48)
    for (const b of BODIES) {
      const m = new THREE.Mesh(ball, b === 'sun' ? new THREE.MeshBasicMaterial({ color: '#ffe08a' }) : new THREE.MeshLambertMaterial({ color: DOT[b] }))
      m.scale.setScalar(BODY[b].radius / U)
      const put = (t: THREE.Texture | null) => {
        if (!t) return
        const k = m.material as THREE.MeshLambertMaterial
        k.map = t
        k.color.set('#ffffff')
        k.needsUpdate = true
        this.dirty = true
      }
      put(bodyTexture(b, put))
      this.bodies.set(b, m)
      this.scene.add(m)
    }
    this.bodies.get('earth')!.add(this.air(ball))
    this.scene.add(this.light, new THREE.AmbientLight('#8fa4c8', 0.7), this.path, this.rings, this.stars())

    const c = this.renderer.domElement
    const on = <K extends keyof HTMLElementEventMap>(el: HTMLElement | Window, k: K, f: (e: HTMLElementEventMap[K]) => void) => {
      el.addEventListener(k, f as EventListener)
      this.stop.push(() => el.removeEventListener(k, f as EventListener))
    }
    let down: [number, number] = [0, 0]
    on(c, 'pointerdown', (e) => { down = [e.clientX, e.clientY] })
    on(c, 'pointermove', (e) => { if (!e.buttons && !this.hover?.pinned) this.setHover(this.pick(e, 14)) })
    on(c, 'pointerleave', () => { if (!this.hover?.pinned) this.setHover(null) })
    on(c, 'pointerup', (e) => {
      if (Math.hypot(e.clientX - down[0], e.clientY - down[1]) > 4) return
      // No toque não há "passar por cima": o alvo é maior.
      const s = this.pick(e, e.pointerType === 'mouse' ? 14 : 28)
      if (s) this.setHover(s, true)
      else { this.setHover(null); mission.select(null) }
    })
    on(window, 'pointermove', (e) => this.drag(e))
    on(window, 'pointerup', () => { this.held = null })
    on(window, 'pointercancel', () => { this.held = null })
    const size = new ResizeObserver(() => {
      this.w = Math.max(1, box.clientWidth)
      this.h = Math.max(1, box.clientHeight)
      this.renderer.setSize(this.w, this.h)
      this.camera.aspect = this.w / this.h
      this.camera.updateProjectionMatrix()
      this.dirty = true
    })
    size.observe(box)
    this.stop.push(() => size.disconnect(), listen(['mission'], () => this.rebuild()), listen(['telemetry', 'clock'], () => { this.dirty = true }))
    this.camera.position.set(0, 8, 24)
    this.rebuild()
    const loop = (now: number) => {
      this.raf = requestAnimationFrame(loop)
      this.tick(Math.min(0.1, (now - this.last) / 1000), now)
      this.last = now
    }
    this.raf = requestAnimationFrame(loop)
  }

  dispose() {
    cancelAnimationFrame(this.raf)
    this.stop.forEach((f) => f())
    this.controls.dispose()
    this.clear(this.path)
    this.clear(this.rings)
    this.scene.traverse((o) => {
      const m = o as THREE.Mesh
      m.geometry?.dispose()
      if (m.material) (Array.isArray(m.material) ? m.material : [m.material]).forEach((x) => x.dispose())
    })
    this.renderer.dispose()
    this.renderer.forceContextLoss()
    this.box.replaceChildren()
  }

  private air(ball: THREE.BufferGeometry) {
    const m = new THREE.Mesh(ball, new THREE.ShaderMaterial({
      transparent: true, depthWrite: false, blending: THREE.AdditiveBlending,
      vertexShader: `#include <common>
        #include <logdepthbuf_pars_vertex>
        varying float rim; varying vec3 wn; varying vec3 wp;
        void main() {
          vec4 p = modelViewMatrix * vec4(position, 1.0);
          rim = 1.0 - abs(dot(normalize(normalMatrix * normal), normalize(-p.xyz)));
          wn = normalize(mat3(modelMatrix) * normal); wp = (modelMatrix * vec4(position, 1.0)).xyz;
          gl_Position = projectionMatrix * p;
          #include <logdepthbuf_vertex>
        }`,
      fragmentShader: `#include <common>
        #include <logdepthbuf_pars_fragment>
        uniform vec3 sun; varying float rim; varying vec3 wn; varying vec3 wp;
        void main() {
          #include <logdepthbuf_fragment>
          float day = smoothstep(-0.25, 0.5, dot(wn, normalize(sun - wp)));
          gl_FragColor = vec4(0.35, 0.62, 1.0, pow(rim, 3.5) * day * 0.75);
        }`,
      uniforms: { sun: { value: this.light.position } },
    }))
    m.scale.setScalar(1.012)
    return m
  }

  private stars() {
    let seed = 11
    const rnd = () => ((seed = (seed * 16_807) % 2_147_483_647) / 2_147_483_647)
    const p = new Float32Array(1400 * 3).map(() => 0)
    for (let i = 0; i < p.length; i += 3) {
      const z = 2 * rnd() - 1, a = rnd() * 7, q = Math.sqrt(1 - z * z)
      p.set([q * Math.cos(a) * 2e7, z * 2e7, q * Math.sin(a) * 2e7], i)
    }
    const g = new THREE.BufferGeometry()
    g.setAttribute('position', new THREE.BufferAttribute(p, 3))
    const s = new THREE.Points(g, new THREE.PointsMaterial({ color: '#8f9bb0', size: 1.3, sizeAttenuation: false }))
    s.frustumCulled = false
    return s
  }

  private clear(g: THREE.Group) {
    for (const o of [...g.children]) {
      g.remove(o)
      ;(o as Line2).geometry.dispose()
      ;((o as Line2).material as THREE.Material).dispose()
    }
  }

  private line(pts: THREE.Vector3[], color: string, width: number, opacity = 1, dashed = false) {
    const g = new LineGeometry()
    g.setPositions(pts.flatMap((p) => [p.x, p.y, p.z]))
    const l = new Line2(g, new LineMaterial({ color, linewidth: width, transparent: opacity < 1, opacity, dashed, depthWrite: opacity === 1 }))
    if (dashed) {
      l.computeLineDistances()
      const len = pts.reduce((m, p, i) => (i ? m + p.distanceTo(pts[i - 1]) : 0), 0)
      Object.assign(l.material, { dashSize: len / 120, gapSize: len / 120 })
    }
    l.frustumCulled = false
    return l
  }

  /** Posição em relação ao astro em foco. */
  private at(r: A.V3, ms: number) {
    return three(A.sub(r, A.position(mission.focus, ms)))
  }

  /** Trecho pronto para desenhar: cortado ao que cabe em volta do foco e com curva lisa. */
  private sample(points: A.Point[]): Sample[][] {
    const f = mission.focus, out: Sample[][] = [[]]
    const rel = points.map((p) => A.relative(p, f, p.t))
    const far = (i: number) => A.norm(rel[i].r) > REACH[f] || (f === 'sun' && A.norm(points[i].r) < BODY.earth.soi / 2)
    for (let i = 0; i < points.length; i++) {
      const cur = out[out.length - 1]
      if (far(i)) { if (cur.length) out.push([]); continue }
      if (cur.length && i) {
        const turn = Math.acos(Math.min(1, A.dot(A.unit(rel[i - 1].v), A.unit(rel[i].v))))
        const n = Math.min(24, Math.ceil(turn / 0.025))
        for (let k = 1; k < n; k++) {
          const t = points[i - 1].t + ((points[i].t - points[i - 1].t) * k) / n
          cur.push({ t, p: three(A.between({ ...rel[i - 1], t: points[i - 1].t }, { ...rel[i], t: points[i].t }, t).r) })
        }
      }
      cur.push({ t: points[i].t, p: three(rel[i].r) })
    }
    return out.filter((x) => x.length > 1)
  }

  /** Refaz as linhas e as marcas da trajetória. */
  private rebuild() {
    this.clear(this.path)
    this.drawn = []
    for (const k of [...this.markers.keys()]) if (k.startsWith('p:')) this.unmark(k)
    const { traj, focus } = mission
    if (this.hover) this.setHover(null)
    traj?.legs.forEach((l, i) => {
      // Espera de muitas voltas: desenha só a primeira e a última.
      const P = l.start.period * 1000, a = l.points[0].t, b = l.points.at(-1)!.t
      const parts = isFinite(P) && b - a > 2.2 * P ? [l.points.filter((p) => p.t <= a + P), l.points.filter((p) => p.t >= b - P)] : [l.points]
      for (const part of parts) {
        for (const pts of part.length > 1 ? this.sample(part) : []) {
          this.drawn.push({ pts, leg: i })
          this.path.add(this.line(pts.map((s) => s.p), i ? PLAN_COLOR : NOW_COLOR, i === traj.legs.length - 1 || !i ? 2.6 : 2, 1))
        }
      }
      if (l.body === focus && (i === 0 || i === traj.legs.length - 1)) this.apsides(i, l)
    })
    for (const [i, n] of traj?.nodes.entries() ?? []) {
      const node = mission.nodes.find((x) => x === n.node)
      const p = this.at(n.state.r, n.state.t)
      if (!node || p.length() * U > REACH[focus]) continue
      const el = this.mark(`p:n${node.id}`, 'nd', p)
      el.textContent = String(i + 1)
      el.classList.toggle('sel', node.id === mission.sel)
      el.title = tr('Manobra {n}: arraste para mudar a hora', { n: i + 1 })
      el.onpointerdown = (e) => {
        e.preventDefault()
        mission.select(node.id)
        const P = Math.min(n.before.period * 1000 || Infinity, 10 * DAY)
        const path = [...A.propagate(n.state, n.state.t, Math.max(n.state.t - P / 2, mission.t0)).reverse(), ...A.propagate(n.state, n.state.t, n.state.t + P / 2).slice(1)]
        this.held = { kind: 'node', id: node.id, path: this.sample(path).flat() }
      }
      if (node.id === mission.sel) {
        // A órbita sem a queima, para comparar.
        const P = isFinite(n.before.period) ? n.before.period * 1000 : 5 * DAY
        for (const pts of this.sample(A.propagate(n.state, n.state.t, n.state.t + Math.min(P, 20 * DAY)))) this.path.add(this.line(pts.map((s) => s.p), '#9fb4cc', 1.4, 0.55, true))
      }
    }
    for (const a of traj?.approaches ?? []) {
      const s = mission.state(a.t)
      if (!s) continue
      const p = this.at(s.r, a.t)
      if (p.length() * U < REACH[focus]) this.say(`p:a${a.body}`, 'tip', p, a.alt > 0 ? tr('{b}: passa a {d}', { b: BODY_NAME[a.body], d: fmtKm(a.alt) }) : tr('{b}: bate', { b: BODY_NAME[a.body] }))
      if (focus === 'earth' || focus === 'sun') this.say(`p:g${a.body}`, 'ghostb', this.at(A.position(a.body, a.t), a.t), focus === 'sun' || a.body === 'moon' ? tr('{b} na chegada', { b: BODY_NAME[a.body] }) : '')
    }
    if (traj?.end) {
      const s = mission.state(traj.end.t)!
      const p = this.at(s.r, traj.end.t)
      if (p.length() * U < REACH[focus]) this.say('p:end', 'tip bad', p, traj.end.kind === 'entry' ? tr('✕ entra na atmosfera a {v} km/s', { v: num(traj.end.v, 1) }) : tr('✕ bate a {v} km/s', { v: num(traj.end.v, 1) }))
    }
    this.ringsAt = NaN
    // Sem trajetória ainda, o enquadramento espera por ela.
    if (traj && this.fitted !== mission.fit) {
      this.fitted = mission.fit
      this.frame()
    }
    this.dirty = true
  }

  private apsides(i: number, l: A.Leg) {
    const pts = this.drawn.filter((d) => d.leg === i).flatMap((d) => d.pts)
    if (pts.length < 3 || l.start.e < 0.003) return
    let lo = 0, hi = 0
    pts.forEach((s, k) => { if (s.p.lengthSq() < pts[lo].p.lengthSq()) lo = k; if (s.p.lengthSq() > pts[hi].p.lengthSq()) hi = k })
    const alt = (k: number) => fmtKm(pts[k].p.length() * U - BODY[l.body].radius)
    this.say(`p:pe${i}`, 'aps', pts[lo].p, `Pe ${alt(lo)}`)
    if (l.start.e < 1 && hi > 0 && hi < pts.length - 1) this.say(`p:ap${i}`, 'aps', pts[hi].p, `Ap ${alt(hi)}`)
  }

  /** Enquadra a parte presa da trajetória em volta do foco. */
  private frame() {
    const f = mission.focus, R = BODY[f].radius / U
    let d = R
    for (const x of this.drawn) {
      const bound = (mission.traj!.legs[x.leg].start.e < 1 && mission.traj!.legs[x.leg].body === f) || f === 'sun'
      for (const s of x.pts) d = Math.max(d, bound ? s.p.length() : Math.min(s.p.length(), R * 8))
    }
    if (f === 'sun') d = Math.max(d, 160_000)
    const n = mission.near && this.markers.get(`p:n${mission.sel}`)
    if (n) d = Math.max(R * 1.2, n.pos.length() * 1.15)
    // O que sobra entre os painéis; no celular eles cobrem a maior parte da altura.
    const free = this.w > 760 ? (this.w - (this.w > 1180 ? 780 : 660)) / this.h : 0.5
    const k = (d * 1.15) / Math.tan((this.camera.fov * Math.PI) / 360) / Math.max(0.3, Math.min(1, free))
    this.controls.minDistance = R * 1.2
    this.controls.maxDistance = 2e6
    const dir = this.camera.position.clone().normalize()
    if (this.seen !== f) {
      // Foco novo: olha do lado do Sol, meio de cima.
      this.seen = f
      const sun = f === 'sun' ? new THREE.Vector3(0, 0, 1) : this.at(A.position('sun', mission.clock), mission.clock)
      dir.set(sun.x, 0, sun.z).normalize().applyAxisAngle(new THREE.Vector3(0, 1, 0), 0.6).setY(f === 'sun' ? 1.4 : 0.55).normalize()
    }
    // Queima escolhida: do lado dela, um pouco de cima e de lado.
    if (n) dir.copy(n.pos).normalize().applyAxisAngle(new THREE.Vector3(0, 1, 0), 0.5).add(new THREE.Vector3(0, 0.45, 0)).normalize()
    this.camera.position.copy(dir.multiplyScalar(Math.max(k, R * 3.2)))
    this.controls.update()
  }

  private drawRings(ms: number) {
    if (Math.abs(ms - this.ringsAt) < 2 * DAY) return
    this.ringsAt = ms
    this.clear(this.rings)
    const orbit = (b: A.BodyId, days: number) => {
      const pts = Array.from({ length: 181 }, (_, i) => { const t = ms + (i / 180 - 0.5) * days * DAY; return three(A.sub(A.position(b, t), A.position(mission.focus, t))) })
      this.rings.add(this.line(pts, '#77808f', 1.1, 0.5))
    }
    if (mission.focus === 'earth') orbit('moon', 27.32)
    if (mission.focus === 'sun') { orbit('venus', 224.7); orbit('earth', 365.25); orbit('mars', 687) }
  }

  // ---------- marcas sobre a cena ----------

  private mark(id: string, cls: string, pos: THREE.Vector3, hide = true): HTMLElement {
    let m = this.markers.get(id)
    if (!m) {
      const el = document.createElement(cls === 'nd' ? 'button' : 'div')
      this.over.append(el)
      m = { el, pos, hide }
      this.markers.set(id, m)
    }
    m.el.className = `m3 ${cls}`
    m.pos = pos
    m.hide = hide
    return m.el
  }
  private say(id: string, cls: string, pos: THREE.Vector3, text: string) {
    const x = document.createElement('span')
    x.textContent = text
    this.mark(id, cls, pos).replaceChildren(x)
  }
  private unmark(id: string) {
    this.markers.get(id)?.el.remove()
    this.markers.delete(id)
  }

  private project(p: THREE.Vector3): [number, number, boolean] {
    const v = p.clone().project(this.camera)
    return [((v.x + 1) / 2) * this.w, ((1 - v.y) / 2) * this.h, v.z < 1 && v.z > -1]
  }
  /** Atrás do astro em foco. */
  private behind(p: THREE.Vector3) {
    const c = this.camera.position, d = p.clone().sub(c)
    const k = -c.dot(d) / d.lengthSq()
    return k > 0 && k < 1 && c.clone().addScaledVector(d, k).length() < (BODY[mission.focus].radius / U) * 0.995
  }

  private pick(e: PointerEvent, reach: number, from?: Sample[]): Sample | null {
    const b = this.renderer.domElement.getBoundingClientRect(), x = e.clientX - b.left, y = e.clientY - b.top
    let best = reach, out: Sample | null = null
    for (const pts of from ? [from] : this.drawn.map((d) => d.pts)) {
      let pr = this.project(pts[0].p)
      for (let i = 1; i < pts.length; i++) {
        const q = this.project(pts[i].p)
        if (pr[2] && q[2]) {
          const dx = q[0] - pr[0], dy = q[1] - pr[1]
          const k = Math.max(0, Math.min(1, ((x - pr[0]) * dx + (y - pr[1]) * dy) / (dx * dx + dy * dy || 1)))
          const d = Math.hypot(pr[0] + dx * k - x, pr[1] + dy * k - y)
          if (d < best) {
            const p = pts[i - 1].p.clone().lerp(pts[i].p, k)
            if (!this.behind(p)) { best = d; out = { t: pts[i - 1].t + (pts[i].t - pts[i - 1].t) * k, p } }
          }
        }
        pr = q
      }
    }
    return out
  }

  private setHover(s: Sample | null, pinned = false) {
    if (!s && !this.hover) return
    this.hover = s && { s, pinned }
    this.dirty = true
    if (!s) return this.unmark('hover')
    const el = this.mark('hover', `hov ${pinned ? 'pin' : ''}`, s.p)
    const st = mission.state(s.t)
    const b = st ? A.dominant(st.r, s.t) : mission.focus
    const alt = st ? A.norm(A.relative(st, b, s.t).r) - BODY[b].radius : 0
    const ahead = s.t - mission.now
    const info = document.createElement('span')
    info.textContent = `${Math.abs(ahead) < DAY / 2 ? clock(s.t) : dateTime(s.t)} · ${fmtKm(alt)}`
    el.replaceChildren(info)
    if (!pinned) return
    const button = (text: string, f: () => void, off = false) => {
      const x = document.createElement('button')
      x.className = 'btn'
      x.textContent = text
      x.disabled = off
      x.onclick = () => { this.setHover(null); f() }
      el.append(x)
    }
    button(tr('＋ Manobra aqui'), () => mission.addNode(s.t), s.t < mission.now)
    button(tr('Ver este instante'), () => mission.setTime(s.t))
  }

  // ---------- a manopla ----------

  private gizmo() {
    const id = mission.sel, n = mission.traj?.nodes.find((x) => (x.node as { id?: number }).id === id)
    const m = id === null ? undefined : this.markers.get(`p:n${id}`)
    const [x, y, front] = m ? this.project(m.pos) : [0, 0, false]
    if (!n || !m || !front || this.behind(m.pos)) return this.svg.replaceChildren()
    if (this.svg.childElementCount !== AXES.length) {
      this.svg.replaceChildren(...AXES.map((a, i) => {
        const g = document.createElementNS(this.svg.namespaceURI, 'g') as SVGGElement
        g.setAttribute('class', `ax3 ${a.cls}`)
        g.innerHTML = `<title></title><line/><circle class="hit" r="19"/><circle class="knob" r="10"/><text y="4.500" text-anchor="middle">${a.s > 0 ? '+' : '−'}</text>`.replace('4.500', '4.5')
        g.querySelector('title')!.textContent = tr('{a}: puxe para fora para somar, para dentro para tirar; a roda do mouse faz o ajuste fino', { a: axisName(i) })
        g.onpointerdown = (e) => {
          e.preventDefault()
          this.held = { kind: 'axis', i, x: e.clientX, y: e.clientY, pull: 0, dir: (g as unknown as { dir: [number, number] }).dir }
        }
        g.addEventListener('wheel', (e) => {
          e.preventDefault()
          this.nudge(i, (e.deltaY < 0 ? 1 : -1) * (e.shiftKey ? 0.1 : e.ctrlKey ? 10 : 1))
        }, { passive: false })
        return g
      }))
    }
    const axes = A.frame(A.relative(n.state, n.body, n.state.t)).map((v) => three(A.mul(v, U)).transformDirection(this.camera.matrixWorldInverse))
    AXES.forEach((a, i) => {
      const g = this.svg.children[i] as SVGGElement, d = axes[a.k]
      const flat = Math.hypot(d.x, d.y) || 1e-6, u: [number, number] = [(d.x / flat) * a.s, (-d.y / flat) * a.s]
      const stretch = this.held?.kind === 'axis' && this.held.i === i ? Math.max(-22, this.held.pull) : 0
      const r = 30 + 44 * flat + stretch
      ;(g as unknown as { dir: [number, number] }).dir = u
      g.setAttribute('transform', `translate(${x + u[0] * r} ${y + u[1] * r})`)
      const l = g.querySelector('line')!
      l.setAttribute('x2', String(-u[0] * (r - 13)))
      l.setAttribute('y2', String(-u[1] * (r - 13)))
      // Quem aponta para longe fica mais apagado.
      g.style.opacity = d.z * a.s < -0.35 ? '0.6' : '1'
    })
  }

  private nudge(i: number, dv: number) {
    const n = mission.selected
    if (!n) return
    const v: A.V3 = [...n.dv]
    v[AXES[i].k] += AXES[i].s * dv
    mission.setNode(n.id, { dv: v })
  }

  private drag(e: PointerEvent) {
    const h = this.held
    if (!h) return
    if (h.kind === 'axis') h.pull = Math.max(-140, Math.min(140, (e.clientX - h.x) * h.dir[0] + (e.clientY - h.y) * h.dir[1]))
    else if (h.path.length > 1) {
      const s = this.pick(e, 1e9, h.path)
      if (s) mission.setNode(h.id, { t: s.t })
    }
    this.dirty = true
  }

  private tick(dt: number, now: number) {
    if (this.held?.kind === 'axis') {
      // Quanto mais longe puxa, mais rápido o Δv muda.
      const p = this.held.pull
      if (Math.abs(p) > 3) this.nudge(this.held.i, Math.sign(p) * (Math.abs(p) / 20) ** 2.6 * 3 * dt)
      this.dirty = true
    }
    if (mission.rate > 0 && mission.time !== null) {
      mission.time = Math.min(mission.endTime, mission.time + dt * 1000 * mission.rate)
      if (mission.time >= mission.endTime) mission.rate = 0
      this.dirty = true
      if (now - this.told > 120 || !mission.rate) { this.told = now; station.emit('clock') }
    }
    if (this.dirty) this.render()
  }

  private render() {
    this.dirty = false
    const ms = mission.clock, f = mission.focus
    this.light.position.copy(this.at(A.position('sun', ms), ms))
    if (f === 'sun') this.light.position.set(0, 0, 0)
    this.drawRings(ms)
    for (const [b, m] of this.bodies) {
      m.position.copy(this.at(A.position(b, ms), ms))
      const px = (BODY[b].radius / U / Math.max(1e-6, m.position.distanceTo(this.camera.position))) * (this.h / 2) / Math.tan((this.camera.fov * Math.PI) / 360)
      const el = this.mark(`b:${b}`, 'body', m.position, b !== f)
      if (!el.childElementCount) {
        el.innerHTML = '<i></i><span></span>'
        el.querySelector('i')!.style.background = DOT[b]
        el.querySelector('span')!.textContent = BODY_NAME[b]
      }
      el.classList.toggle('big', px > 4)
      el.hidden = px > 26 || (b !== f && b !== 'sun' && f === 'sun' && b === 'moon') || (f !== 'sun' && this.camera.position.length() < 60 && b !== 'moon')
    }
    const earth = this.bodies.get('earth')!
    earth.rotation.y = A.gmst(ms)
    const site = station.station?.site
    if (site && f === 'earth') {
      const la = (site.lat * Math.PI) / 180, lo = (site.lon * Math.PI) / 180 + A.gmst(ms), R = BODY.earth.radius * 1.001
      this.mark('site', 'site3', three([R * Math.cos(la) * Math.cos(lo), R * Math.cos(la) * Math.sin(lo), R * Math.sin(la)])).title = tr('Estação')
      if (this.camera.position.length() > 120) this.unmark('site')
    } else this.unmark('site')
    // Ao vivo, a posição medida; em outro instante, a do plano.
    const sat = station.telem?.sat
    const s = mission.time === null && sat?.r ? { r: sat.r } : mission.state(ms)
    if (s) {
      const el = this.mark('craft', `craft3 ${mission.time === null ? '' : 'sim'}`, this.at(s.r, ms))
      if (!el.childElementCount) el.innerHTML = '<svg viewBox="0 0 24 24"><rect x="9" y="8" width="6" height="8" rx="1"/><path d="M2 9h5v6H2zM17 9h5v6h-5zM7 12h2M15 12h2"/></svg><span></span>'
      el.querySelector('span')!.textContent = station.orbit?.name ?? ''
    } else this.unmark('craft')

    this.renderer.render(this.scene, this.camera)
    // Primeiro as bolinhas das queimas, depois os textos, cada um no primeiro lugar livre.
    const taken: number[][] = []
    const free = (r: number[]) => taken.every((q) => r[0] > q[2] || r[2] < q[0] || r[1] > q[3] || r[3] < q[1])
    for (const m of [...this.markers.values()].sort((a, b) => rank(a.el) - rank(b.el))) {
      const [x, y, front] = this.project(m.pos)
      const show = front && !(m.hide && this.behind(m.pos)) && x > -80 && y > -40 && x < this.w + 80 && y < this.h + 40
      m.el.style.visibility = show ? '' : 'hidden'
      if (!show) continue
      m.el.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px)`
      if (rank(m.el) === 0) taken.push([x - 11, y - 11, x + 11, y + 11])
      const t = m.el.querySelector<HTMLElement>(':scope > span')
      if (!t?.textContent || rank(m.el) === 0 || m.el.hidden) continue
      const w = t.textContent.length * 6.6 + 10, r = (dy: number) => [x + 10, y - 9 + dy, x + 10 + w, y + 9 + dy]
      const dy = [0, 20, -20, 40, -40].find((d) => free(r(d)))
      t.style.visibility = dy === undefined ? 'hidden' : ''
      if (dy !== undefined) {
        t.style.transform = dy ? `translateY(${dy}px)` : ''
        taken.push(r(dy))
      }
    }
    this.gizmo()
  }
}
