// Modelos das vistas de fora da nave: a cápsula com o ar em brasa e os paraquedas, o módulo de pouso,
// o chão da Lua e o mar. Metros, nos eixos do corpo (x nariz, y direita, z baixo) ou do lugar (x para a
// frente, y para a direita, z para baixo).

import * as THREE from 'three'
import { BODY } from './astro'
import { ground } from './moon-ground'

const std = (color: string, o: THREE.MeshStandardMaterialParameters = {}) => new THREE.MeshStandardMaterial({ color, roughness: 0.75, metalness: 0.1, ...o })
const rand = (seed: number) => () => ((seed = (seed * 16_807) % 2_147_483_647) / 2_147_483_647)
/** Sólido de revolução em volta do nariz: pares (x, raio). */
function lathe(pts: [number, number][], m: THREE.Material, n = 64) {
  const o = new THREE.Mesh(new THREE.LatheGeometry(pts.map(([x, r]) => new THREE.Vector2(r, x)), n), m)
  o.rotation.z = -Math.PI / 2
  return o
}
function rod(a: THREE.Vector3, b: THREE.Vector3, r: number, m: THREE.Material, n = 8) {
  const d = b.clone().sub(a), o = new THREE.Mesh(new THREE.CylinderGeometry(r, r, d.length(), n), m)
  o.position.copy(a).addScaledVector(d, 0.5)
  o.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), d.normalize())
  return o
}

/** Brilho somado ao fundo: mais forte onde a superfície é vista de lado ou de frente. */
function glow(inner: string, outer: string) {
  return new THREE.ShaderMaterial({
    transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, side: THREE.DoubleSide,
    uniforms: { k: { value: 0 }, t: { value: 0 }, a: { value: new THREE.Color(inner) }, b: { value: new THREE.Color(outer) } },
    vertexShader: `#include <common>
      #include <logdepthbuf_pars_vertex>
      varying vec2 u; varying float f;
      void main() { u = uv; vec4 p = modelViewMatrix * vec4(position, 1.0); f = abs(dot(normalize(normalMatrix * normal), normalize(-p.xyz))); gl_Position = projectionMatrix * p;
        #include <logdepthbuf_vertex>
      }`,
    fragmentShader: `#include <common>
      #include <logdepthbuf_pars_fragment>
      uniform float k; uniform float t; uniform vec3 a; uniform vec3 b; varying vec2 u; varying float f;
      void main() {
        #include <logdepthbuf_fragment>
        float s = 1.0 - u.y;
        float w = 0.82 + 0.18 * sin(u.x * 50.0 + sin(s * 11.0 - t * 23.0) * 2.4) * sin(s * 31.0 - t * 37.0);
        gl_FragColor = vec4(mix(a, b, smoothstep(0.0, 0.6, s)), clamp(k * pow(1.0 - s, 2.2) * w * smoothstep(0.0, 0.75, f), 0.0, 1.0));
      }`,
  })
}

export interface CapsuleModel { group: THREE.Group; set: (o: { flux: number; shield: number; drogues: number; mains: number; fitted: number; t: number }) => void }
export function capsule(): CapsuleModel {
  const group = new THREE.Group()
  const white = std('#e9edf1', { side: THREE.DoubleSide }), dark = std('#23272e', { side: THREE.DoubleSide }), glass = std('#0a1626', { roughness: 0.15, metalness: 0.6 })
  const shield = std('#4a3a30', { side: THREE.DoubleSide, emissive: new THREE.Color('#ff5a1a'), emissiveIntensity: 0 })
  group.add(lathe([[-1.0, 1.95], [-0.75, 1.98], [1.9, 1.05], [2.35, 0.95]], white), lathe([[2.35, 0.95], [2.75, 0.75], [2.95, 0.4], [3.0, 0]], std('#cfd5dc')))
  group.add(lathe([[-1.0, 1.95], [-1.28, 1.6], [-1.48, 1.0], [-1.55, 0]], shield), lathe([[-1.02, 1.97], [-0.72, 1.99]], dark))
  // Janelas e os casulos dos motores, para se ver de que lado ela está.
  for (const a of [-0.35, 0.35, 2.8, 3.5]) {
    const w = new THREE.Mesh(new THREE.BoxGeometry(0.62, 0.46, 0.08), glass)
    w.position.set(0.75, Math.sin(a) * 1.46, -Math.cos(a) * 1.46)
    w.rotation.set(a, -0.34, 0, 'XYZ')
    group.add(w)
  }
  for (const a of [0.8, 2.35, 3.95, 5.5]) {
    const p = new THREE.Mesh(new THREE.BoxGeometry(1.7, 0.6, 0.35), std('#b9c0c8'))
    p.position.set(0.15, Math.sin(a) * 1.72, -Math.cos(a) * 1.72)
    p.rotation.set(a, -0.34, 0, 'XYZ')
    group.add(p)
  }
  // O ar em brasa: uma casca na frente do escudo e o rastro para trás.
  const cap = glow('#fff1d0', '#ff7a2a'), wake = glow('#ffb060', '#c2417a')
  const front = lathe([[0.4, 2.35], [-0.6, 2.35], [-1.3, 2.0], [-1.75, 1.2], [-1.9, 0]], cap)
  const tail = lathe([[34, 5.2], [20, 3.9], [9, 2.9], [2, 2.5], [-0.9, 2.2]], wake)
  // A textura da revolução começa no primeiro ponto: s = 0 é o escudo.
  for (const m of [front, tail]) { m.renderOrder = 5; m.frustumCulled = false }
  group.add(front, tail)
  const lines = std('#d7dbe0'), red = std('#e2622e', { side: THREE.DoubleSide, roughness: 0.95 }), pale = std('#f2f2ee', { side: THREE.DoubleSide, roughness: 0.95 })
  const top = new THREE.Vector3(2.6, 0, 0)
  const canopy = (r: number, at: THREE.Vector3, gores: number) => {
    const g = new THREE.Group()
    for (let i = 0; i < gores; i++) g.add(new THREE.Mesh(new THREE.SphereGeometry(r, 4, 14, (i * 2 * Math.PI) / gores, (2 * Math.PI) / gores, 0.07, 1.36), i % 4 < 2 ? red : pale))
    g.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), at.clone().sub(top).normalize())
    g.position.copy(at).sub(at.clone().sub(top).normalize().multiplyScalar(r * 0.35))
    const ropes = new THREE.Group()
    for (let i = 0; i < 10; i++) {
      const a = (i * 2 * Math.PI) / 10, rim = new THREE.Vector3(Math.cos(a) * r * 0.97, r * 0.2, Math.sin(a) * r * 0.97).applyQuaternion(g.quaternion).add(g.position)
      ropes.add(rod(top, rim, 0.025, lines, 4))
    }
    const all = new THREE.Group()
    all.add(g, ropes)
    group.add(all)
    return all
  }
  const drogues = [canopy(2.6, new THREE.Vector3(24, -3, 0), 16), canopy(2.6, new THREE.Vector3(24, 3, 0), 16)]
  const mains = [[-1, -1], [1, 1], [1, -1], [-1, 1]].map(([y, z]) => canopy(11, new THREE.Vector3(46, y * 10.5, z * 10.5), 24))
  return {
    group,
    set: (o) => {
      const k = Math.min(1, o.flux / 320)
      cap.uniforms.k.value = k * 0.95
      wake.uniforms.k.value = k * 0.8
      cap.uniforms.t.value = wake.uniforms.t.value = o.t % 1000
      front.visible = tail.visible = k > 0.01
      shield.emissiveIntensity = Math.max(0, Math.min(1.6, (o.shield - 450) / 900))
      drogues.forEach((d) => { d.visible = o.drogues > 0; d.scale.setScalar(Math.max(0.05, o.drogues)) })
      mains.forEach((d, i) => {
        d.visible = o.mains > 0
        // O que não abriu fica enrolado, um charuto comprido.
        const ok = i < o.mains
        d.children[0].scale.set(ok ? 1 : 0.12, 1, ok ? 1 : 0.12)
        d.children[1].visible = ok
      })
    },
  }
}

export interface LanderModel { group: THREE.Group; set: (throttle: number, t: number) => void }
export function lander(): LanderModel {
  const group = new THREE.Group()
  const gold = std('#c99a3f', { metalness: 0.75, roughness: 0.42, flatShading: true }), grey = std('#aeb4bb', { flatShading: true, metalness: 0.3 }), dark = std('#22262c'), glass = std('#08121e', { roughness: 0.1, metalness: 0.7 })
  const v = (x: number, y: number, z: number) => new THREE.Vector3(x, y, z)
  group.add(lathe([[-1.5, 0], [-1.5, 2.1], [0.3, 2.1], [0.3, 0]], gold, 8), lathe([[0.3, 0], [0.3, 1.25], [0.7, 1.6], [2.0, 1.5], [2.7, 0.85], [2.75, 0]], grey, 10))
  group.add(lathe([[2.75, 0.55], [3.1, 0.55], [3.1, 0]], dark, 24), lathe([[-1.5, 0.3], [-1.9, 0.5], [-2.45, 0.85]], std('#4c4640', { side: THREE.DoubleSide, metalness: 0.5 }), 32))
  // Janelas para a frente, onde a barriga aponta, e a antena.
  for (const y of [-0.55, 0.55]) { const w = new THREE.Mesh(new THREE.BoxGeometry(0.6, 0.55, 0.1), glass); w.position.set(1.65, y, 1.42); group.add(w) }
  group.add(rod(v(2.6, -0.9, 0), v(3.7, -1.5, 0), 0.04, grey))
  const dish = new THREE.Mesh(new THREE.SphereGeometry(0.55, 20, 10, 0, 7, 0, 0.9), std('#e6eaee', { side: THREE.DoubleSide }))
  dish.position.set(3.8, -1.55, 0)
  group.add(dish)
  for (let i = 0; i < 4; i++) {
    const a = Math.PI / 4 + (i * Math.PI) / 2, c = Math.cos(a), s = Math.sin(a), foot = v(-3.1, c * 4.1, s * 4.1)
    group.add(rod(v(0.1, c * 2, s * 2), foot, 0.1, gold), rod(v(-1.3, c * 1.9 - s * 0.7, s * 1.9 + c * 0.7), v(-2.2, c * 3.35, s * 3.35), 0.06, grey), rod(v(-1.3, c * 1.9 + s * 0.7, s * 1.9 - c * 0.7), v(-2.2, c * 3.35, s * 3.35), 0.06, grey))
    const pad = lathe([[-0.12, 0], [-0.12, 0.45], [0.02, 0.52]], std('#d2ad62', { side: THREE.DoubleSide, metalness: 0.5 }), 20)
    pad.position.copy(foot)
    group.add(pad)
  }
  const fire = glow('#eaf2ff', '#7d9cff')
  const flame = lathe([[-13, 2.9], [-8, 2.2], [-4.5, 1.4], [-2.4, 0.8]], fire, 40)
  flame.renderOrder = 5
  group.add(flame)
  return { group, set: (k, t) => { fire.uniforms.k.value = k > 0 ? 0.18 + 0.6 * k : 0; fire.uniforms.t.value = t % 1000; flame.visible = k > 0; flame.scale.y = 0.45 + 0.75 * k } }
}

/** Distância do centro de cada linha da malha: fina no alvo, larga no horizonte. */
const spread = (u: number, near: number, far: number) => Math.sign(u) * (near * Math.abs(u) + far * Math.abs(u) ** 7)
/** Um ponto do chão de um astro redondo, no plano que o toca no alvo. */
export function curved(x: number, y: number, alt: number, R: number): [number, number, number] {
  const a = x / R, b = y / R
  return [(R + alt) * Math.sin(a) * Math.cos(b), (R + alt) * Math.sin(b), R - (R + alt) * Math.cos(a) * Math.cos(b)]
}

const NOISE = `
  float hash(vec2 p) { p = fract(p * vec2(0.1031, 0.1030)); p += dot(p, p.yx + 33.33); return fract((p.x + p.y) * p.x); }
  float vnoise(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f); return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y); }`

function sheet(n: number, near: number, far: number, R: number, height: (x: number, y: number) => number) {
  const p = new Float32Array(n * n * 3), flat = new Float32Array(n * n * 2), ix: number[] = []
  for (let j = 0, o = 0; j < n; j++) {
    for (let i = 0; i < n; i++, o++) {
      const x = spread((2 * i) / (n - 1) - 1, near, far), y = spread((2 * j) / (n - 1) - 1, near, far)
      p.set(curved(x, y, height(x, y), R), o * 3)
      flat.set([x, y], o * 2)
      if (i && j) ix.push(o - n - 1, o, o - n, o - n - 1, o - 1, o)
    }
  }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.BufferAttribute(p, 3))
  g.setAttribute('flat2', new THREE.BufferAttribute(flat, 2))
  g.setIndex(ix)
  g.computeVertexNormals()
  return g
}

/** O chão em volta do alvo, com crateras, pedras e as marcas do pouso. */
export function moonSite() {
  const R = BODY.moon.radius * 1000, group = new THREE.Group()
  const mat = new THREE.MeshStandardMaterial({ color: '#8f8c87', roughness: 1 })
  mat.onBeforeCompile = (s) => {
    s.vertexShader = s.vertexShader.replace('#include <common>', '#include <common>\nattribute vec2 flat2; varying vec2 vFlat;').replace('#include <begin_vertex>', '#include <begin_vertex>\nvFlat = flat2;')
    s.fragmentShader = s.fragmentShader.replace('#include <common>', `#include <common>\nvarying vec2 vFlat;${NOISE}`).replace('#include <color_fragment>', `#include <color_fragment>
      float d = length(vViewPosition), g = 0.0;
      g += (vnoise(vFlat / 5300.0) - 0.5) * 0.5 + (vnoise(vFlat / 900.0) - 0.5) * 0.3 + (vnoise(vFlat / 130.0) - 0.5) * 0.2;
      g += (vnoise(vFlat / 17.0) - 0.5) * 0.22 * smoothstep(9000.0, 800.0, d) + (vnoise(vFlat / 2.3) - 0.5) * 0.24 * smoothstep(900.0, 60.0, d) + (vnoise(vFlat / 0.31) - 0.5) * 0.3 * smoothstep(120.0, 12.0, d);
      diffuseColor.rgb *= 1.0 + g;`)
  }
  group.add(new THREE.Mesh(sheet(361, 1500, 260_000, R, ground), mat))
  const rnd = rand(5), stone = new THREE.InstancedMesh(new THREE.DodecahedronGeometry(1, 0), std('#8b8883', { flatShading: true, roughness: 1 }), 700)
  const m = new THREE.Matrix4(), q = new THREE.Quaternion(), e = new THREE.Euler()
  for (let i = 0; i < 700; i++) {
    const a = rnd() * 7, d = 14 + 460 * rnd() ** 1.6, x = Math.cos(a) * d, y = Math.sin(a) * d, r = 0.12 + 0.9 * rnd() ** 7
    q.setFromEuler(e.set(rnd() * 6, rnd() * 6, rnd() * 6))
    m.compose(new THREE.Vector3(x, y, -ground(x, y) - r * 0.2), q, new THREE.Vector3(r, r * (0.6 + rnd() * 0.5), r))
    stone.setMatrixAt(i, m)
  }
  stone.frustumCulled = false
  group.add(stone)
  // O alvo, pintado no chão: dois anéis e luzes.
  const paint = new THREE.MeshBasicMaterial({ color: '#4fe08a', transparent: true, opacity: 0.75, side: THREE.DoubleSide, depthWrite: false })
  for (const [a, b] of [[4.6, 5.2], [14.4, 15.2]]) {
    const g = new THREE.RingGeometry(a, b, 96, 1), p = g.getAttribute('position')
    for (let i = 0; i < p.count; i++) p.setZ(i, -ground(p.getX(i), p.getY(i)) - 0.12)
    group.add(new THREE.Mesh(g, paint))
  }
  for (let i = 0; i < 4; i++) { const a = (i * Math.PI) / 2, l = new THREE.Mesh(new THREE.SphereGeometry(0.3, 12, 8), new THREE.MeshBasicMaterial({ color: '#aef7c9' })); l.position.set(Math.cos(a) * 14.8, Math.sin(a) * 14.8, -ground(Math.cos(a) * 14.8, Math.sin(a) * 14.8) - 0.4); group.add(l) }
  return group
}

/** Sombra redonda no chão, e a poeira que o motor levanta. */
export function shade() {
  const spot = (color: string, add: boolean) => {
    const c = document.createElement('canvas')
    c.width = c.height = 128
    const g = c.getContext('2d')!, r = g.createRadialGradient(64, 64, 4, 64, 64, 64)
    r.addColorStop(0, color); r.addColorStop(0.45, color); r.addColorStop(1, 'rgba(0,0,0,0)')
    g.fillStyle = r
    g.fillRect(0, 0, 128, 128)
    return new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.MeshBasicMaterial({ map: new THREE.CanvasTexture(c), transparent: true, depthWrite: false, side: THREE.DoubleSide, opacity: add ? 0.5 : 0.75 }))
  }
  return { shadow: spot('rgba(0,0,0,0.95)', false), dust: spot('rgba(196,190,180,0.9)', true) }
}

/** O mar, para quando a imagem do astro já não tem detalhe. */
export function sea() {
  const mat = new THREE.MeshStandardMaterial({ color: '#12466e', roughness: 0.55, metalness: 0.1, transparent: true })
  mat.onBeforeCompile = (s) => {
    s.vertexShader = s.vertexShader.replace('#include <common>', '#include <common>\nattribute vec2 flat2; varying vec2 vFlat;').replace('#include <begin_vertex>', '#include <begin_vertex>\nvFlat = flat2;')
    s.fragmentShader = s.fragmentShader.replace('#include <common>', `#include <common>\nvarying vec2 vFlat;${NOISE}`).replace('#include <color_fragment>', `#include <color_fragment>
      float d = length(vViewPosition);
      float w = (vnoise(vFlat / vec2(9.0, 3.5)) - 0.5) * smoothstep(1400.0, 100.0, d) + (vnoise(vFlat / vec2(64.0, 27.0)) - 0.5) * 0.8 * smoothstep(9000.0, 900.0, d) + (vnoise(vFlat / 900.0) - 0.5) * 0.5;
      // Nuvens baixas, esparsas.
      float n = vnoise(vFlat / 2600.0) * 0.6 + vnoise(vFlat / 900.0) * 0.28 + vnoise(vFlat / 260.0) * 0.12;
      diffuseColor.rgb = mix(diffuseColor.rgb * (1.0 + 0.5 * w), vec3(0.93, 0.95, 0.97), smoothstep(0.62, 0.74, n) * 0.8 * smoothstep(1500.0, 5000.0, d));`)
  }
  return new THREE.Mesh(sheet(181, 4000, 700_000, BODY.earth.radius * 1000, () => 0), mat)
}
