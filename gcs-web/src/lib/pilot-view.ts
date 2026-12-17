// Vista do nariz da nave: a estação com o porto, o astro embaixo, o Sol e as estrelas. É desenhada a
// partir da telemetria, não é imagem de câmera. Unidade da cena: metro, com o anel da nave na origem
// e os eixos do referencial inercial.

import * as THREE from 'three'
import * as A from './astro'
import type { Quat } from './attitude'
import { bodyTexture } from './globe'
import type { Live } from './pilot'
import { atmosphere, stars } from './scenery'

/** Campo de visão na vertical, graus. */
export const FOV = 44
/** A câmera fica recuada do anel, no eixo dele, m. */
const BEHIND = 1
const COLOR: Record<A.BodyId, string> = { earth: '#6ea8e8', moon: '#c4c2be', sun: '#fff1c4', mars: '#e08a5a', venus: '#e6d3a6' }
// A câmera olha para −z com y para cima; a nave, para x com z para baixo.
const MOUNT = new THREE.Quaternion().setFromRotationMatrix(new THREE.Matrix4().makeBasis(new THREE.Vector3(0, 1, 0), new THREE.Vector3(0, 0, -1), new THREE.Vector3(-1, 0, 0)))
const quat = ([w, x, y, z]: Quat) => new THREE.Quaternion(x, y, z, w)

/** Chapas e faixas, para dar escala à lataria. */
function plating(base: string, line: string, gold = false) {
  const c = document.createElement('canvas')
  c.width = c.height = 256
  const g = c.getContext('2d')!
  let seed = 7
  const rnd = () => ((seed = (seed * 16_807) % 2_147_483_647) / 2_147_483_647)
  g.fillStyle = base
  g.fillRect(0, 0, 256, 256)
  for (let i = 0; i < 70; i++) { g.fillStyle = `rgba(${rnd() < 0.5 ? '0,0,0' : '255,255,255'},${0.02 + rnd() * 0.05})`; g.fillRect(rnd() * 256, rnd() * 256, 16 + rnd() * 60, 10 + rnd() * 40) }
  g.strokeStyle = line
  g.lineWidth = gold ? 3 : 1.5
  const n = gold ? 8 : 6
  for (let i = 0; i <= n; i++) { const p = (i * 256) / n; g.beginPath(); g.moveTo(p, 0); g.lineTo(p, 256); g.moveTo(0, p); g.lineTo(256, p); g.stroke() }
  const t = new THREE.CanvasTexture(c)
  t.wrapS = t.wrapT = THREE.RepeatWrapping
  t.colorSpace = THREE.SRGBColorSpace
  return t
}

/** Estação de oito asas, com a origem no porto e x para dentro dela. */
function buildStation() {
  const g = new THREE.Group()
  const hull = plating('#d8dadc', 'rgba(70,76,84,.55)'), cells = plating('#1d2c5e', 'rgba(196,158,92,.75)', true)
  const white = new THREE.MeshStandardMaterial({ map: hull, roughness: 0.75, metalness: 0.1 })
  const grey = new THREE.MeshStandardMaterial({ color: '#8b9096', roughness: 0.6, metalness: 0.4 })
  const dark = new THREE.MeshStandardMaterial({ color: '#23262b', roughness: 0.9 })
  const panel = new THREE.MeshStandardMaterial({ map: cells, roughness: 0.35, metalness: 0.5, side: THREE.DoubleSide })
  const radiator = new THREE.MeshStandardMaterial({ color: '#eef1f4', roughness: 0.5, side: THREE.DoubleSide })
  const paint = new THREE.MeshBasicMaterial({ color: '#f4f6f8' }), black = new THREE.MeshBasicMaterial({ color: '#0b0d10' })
  const put = (geo: THREE.BufferGeometry, m: THREE.Material, x: number, y = 0, z = 0) => { const o = new THREE.Mesh(geo, m); o.position.set(x, y, z); g.add(o); return o }
  /** Cilindro ao longo de x (ou de `axis`). */
  const tube = (r0: number, r1: number, len: number, m: THREE.Material, x: number, y = 0, z = 0, axis = 'x', open = false) => {
    const o = put(new THREE.CylinderGeometry(r1, r0, len, 48, 1, open), m, x, y, z)
    if (axis === 'x') o.rotation.z = -Math.PI / 2
    if (axis === 'z') o.rotation.x = Math.PI / 2
    return o
  }
  // Porto: anel, guias, escotilha e a cruz da mira, um pouco à frente do fundo.
  const ring = (r: number, t: number, m: THREE.Material, x: number) => { const o = put(new THREE.TorusGeometry(r, t, 12, 64), m, x); o.rotation.y = Math.PI / 2; return o }
  ring(0.72, 0.07, grey, 0.02)
  ring(0.9, 0.05, white, 0.12)
  tube(0.95, 0.95, 0.5, dark, 0.3, 0, 0, 'x', true).material = new THREE.MeshStandardMaterial({ color: '#5a6068', side: THREE.DoubleSide })
  for (let i = 0; i < 3; i++) { const a = (i * 2 * Math.PI) / 3 + Math.PI / 2; const p = put(new THREE.BoxGeometry(0.26, 0.34, 0.05), grey, -0.06, Math.cos(a) * 0.66, Math.sin(a) * 0.66); p.rotation.x = a + Math.PI / 2 }
  const face = (geo: THREE.BufferGeometry, m: THREE.Material, x: number) => { const o = put(geo, m, x); o.rotation.y = -Math.PI / 2; return o }
  face(new THREE.CircleGeometry(0.9, 48), dark, 0.5)
  face(new THREE.CircleGeometry(0.42, 48), black, 0.48)
  face(new THREE.RingGeometry(0.4, 0.43, 48), paint, 0.47)
  for (const [w, h] of [[0.8, 0.035], [0.035, 0.8]]) face(new THREE.PlaneGeometry(w, h), paint, 0.465)
  for (const [w, h] of [[0.3, 0.05], [0.05, 0.3]]) face(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: '#ffb43a' }), 0.3)
  // Adaptador, módulos em fila e dois atravessados.
  tube(0.95, 1.55, 1.6, white, 1.35)
  tube(1.55, 2.1, 0.8, grey, 2.5)
  tube(2.1, 2.1, 7, white, 6.4)
  tube(1.3, 1.3, 1, grey, 10.4)
  tube(2.2, 2.2, 9, white, 15.4)
  tube(1.3, 1.3, 1, grey, 20.4)
  tube(2.2, 2.2, 7, white, 24.4)
  tube(2.2, 2.2, 8.5, white, 33)
  tube(2.1, 2.1, 11, white, 24.4, 8.2, 0, 'y')
  tube(2.1, 2.1, 8, white, 24.4, -7, 0, 'y')
  tube(1.9, 1.9, 6, white, 15.4, 0, 5.2, 'z')
  // Treliça e asas.
  const lattice = plating('#a9adb2', 'rgba(30,34,40,.9)')
  lattice.repeat.set(1, 14)
  put(new THREE.BoxGeometry(2.2, 92, 2.2), new THREE.MeshStandardMaterial({ map: lattice, roughness: 0.7 }), 20.4, 0, -4.4)
  for (const y of [-43, -30, 30, 43]) {
    for (const z of [-1, 1]) {
      const p = put(new THREE.PlaneGeometry(32, 10.5), panel, 20.4, y, -4.4 + z * 19.5)
      p.rotation.y = Math.PI / 2
      p.rotation.x = 0.25
      put(new THREE.BoxGeometry(0.5, 0.5, 36), grey, 20.4, y, -4.4 + z * 18)
    }
  }
  for (const y of [-14, 14]) { const p = put(new THREE.PlaneGeometry(16, 7), radiator, 29.5, y, -4.4); p.rotation.x = 0.4 }
  return g
}

export class PilotScene {
  private renderer: THREE.WebGLRenderer
  private scene = new THREE.Scene()
  private camera = new THREE.PerspectiveCamera(FOV, 1, 0.05, 1e12)
  private sun = new THREE.DirectionalLight('#fff6e6', 3.4)
  private glow = new THREE.HemisphereLight('#7fa8e0', '#0a0c12', 0.5)
  private lamp = new THREE.SpotLight('#eaf1ff', 60, 120, 0.5, 0.6, 1)
  private halo = new THREE.Vector3(1, 0, 0)
  private bodies = new Map<A.BodyId, THREE.Group>()
  private station = buildStation()
  private size: ResizeObserver

  private box: HTMLElement

  constructor(box: HTMLElement) {
    this.box = box
    this.renderer = new THREE.WebGLRenderer({ antialias: true, logarithmicDepthBuffer: true })
    this.renderer.setPixelRatio(Math.min(2, devicePixelRatio))
    this.renderer.setClearColor('#04060a')
    box.append(this.renderer.domElement)
    this.lamp.target.position.set(0, 0, -1)
    this.camera.add(this.lamp, this.lamp.target)
    const sky = stars()
    sky.scale.setScalar(2e4)
    this.scene.add(this.camera, this.sun, this.sun.target, this.glow, this.station, sky)
    this.size = new ResizeObserver(() => {
      const w = Math.max(1, box.clientWidth), h = Math.max(1, box.clientHeight)
      this.renderer.setSize(w, h)
      this.camera.aspect = w / h
      this.camera.updateProjectionMatrix()
    })
    this.size.observe(box)
  }

  private body(b: A.BodyId) {
    const old = this.bodies.get(b)
    if (old) return old
    const ball = new THREE.SphereGeometry(1, 192, 96)
    const mat = b === 'sun' ? new THREE.MeshBasicMaterial({ color: COLOR.sun }) : new THREE.MeshLambertMaterial({ color: COLOR[b] })
    const m = new THREE.Mesh(ball, mat), g = new THREE.Group()
    const put = (t: THREE.Texture | null) => {
      if (!t) return
      t.anisotropy = 8
      ;(mat as THREE.MeshLambertMaterial).map = t
      mat.color.set('#ffffff')
      mat.needsUpdate = true
    }
    put(bodyTexture(b, put))
    if (b === 'earth') m.add(atmosphere(ball, this.halo))
    g.add(m)
    // O polo da esfera é o y dela; aqui o norte é z.
    g.rotation.x = Math.PI / 2
    g.scale.setScalar(A.BODY[b].radius * 1000)
    this.bodies.set(b, g)
    this.scene.add(g)
    return g
  }

  render(l: Live) {
    this.camera.quaternion.copy(quat(l.q)).multiply(MOUNT)
    const away = (b: A.BodyId) => A.mul(A.sub(A.position(b, l.ms), l.state.r), 1000)
    for (const b of new Set<A.BodyId>(['earth', 'moon', 'sun', l.body])) {
      const g = this.body(b)
      g.position.set(...away(b))
      if (b === 'earth') g.children[0].rotation.y = A.gmst(l.ms)
    }
    const s = A.unit(away('sun')), down = A.unit(A.mul(l.rel.r, -1))
    this.halo.set(...A.mul(s, 1e11))
    this.sun.position.set(...A.mul(s, 1000))
    // Na sombra do astro só sobram o farol e a luz fraca dele.
    const along = A.dot(l.rel.r, s), off = A.norm(A.sub(l.rel.r, A.mul(s, along)))
    const lit = along > 0 || off > A.BODY[l.body].radius
    this.glow.position.set(...down)
    this.glow.intensity = lit ? 0.35 + 0.9 * Math.max(0, along / A.norm(l.rel.r)) : 0.12
    // O Sol ilumina o astro sempre; a estação, só fora da sombra.
    this.night(!lit)
    this.station.visible = !!l.dock
    if (l.dock) {
      const d = l.dock
      this.station.quaternion.copy(quat(d.q))
      this.station.position.copy(new THREE.Vector3(...d.pos).applyQuaternion(this.station.quaternion)).add(new THREE.Vector3(BEHIND, 0, 0).applyQuaternion(quat(l.q)))
      // De perto, o farol cheio estoura o branco.
      this.lamp.intensity = Math.max(3, Math.min(60, A.norm(d.pos) * 2))
    }
    this.renderer.render(this.scene, this.camera)
  }

  private dark: boolean | null = null
  private night(on: boolean) {
    if (on === this.dark) return
    this.dark = on
    this.station.traverse((o) => {
      const m = (o as THREE.Mesh).material as THREE.MeshStandardMaterial | undefined
      if (!m?.color) return
      m.userData.day ??= m.color.clone()
      m.color.copy(m.userData.day as THREE.Color).multiplyScalar(on ? 0.22 : 1)
    })
  }

  dispose() {
    this.size.disconnect()
    this.scene.traverse((o) => {
      const m = o as THREE.Mesh
      m.geometry?.dispose()
      if (m.material) (Array.isArray(m.material) ? m.material : [m.material]).forEach((x) => x.dispose())
    })
    this.renderer.dispose()
    this.renderer.forceContextLoss()
    this.box.replaceChildren()
  }
}
