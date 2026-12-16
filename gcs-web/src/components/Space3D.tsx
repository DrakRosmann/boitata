// Vista 3D da órbita, carregada só quando a tela abre (o three.js é grande).

import { useEffect, useRef, useState } from 'react'
import { t as tr } from '../lib/i18n'
import { SpaceView } from '../lib/space-view'

export default function Space3D() {
  const box = useRef<HTMLDivElement>(null)
  const [broken, setBroken] = useState(false)
  useEffect(() => {
    let v: SpaceView
    try {
      v = new SpaceView(box.current!)
    } catch {
      setBroken(true)
      return
    }
    return () => v.dispose()
  }, [])
  return <>
    <div className="space3" ref={box} role="img" aria-label={tr('Astros, trajetória e manobras em três dimensões')} />
    {broken && <div className="nomap">{tr('Vista 3D indisponível: este computador está sem WebGL. O plano de manobras funciona assim mesmo.')}</div>}
  </>
}
