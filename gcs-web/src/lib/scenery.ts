// Ar e estrelas das vistas em três dimensões.

import * as THREE from 'three'

/** Halo de ar em volta de uma esfera de raio 1; `sun` é a posição da luz na cena. */
export function atmosphere(ball: THREE.BufferGeometry, sun: THREE.Vector3) {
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
    uniforms: { sun: { value: sun } },
  }))
  m.scale.setScalar(1.012)
  return m
}

export function stars() {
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
