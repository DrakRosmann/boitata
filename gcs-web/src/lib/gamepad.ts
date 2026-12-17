// Controle de videogame: os analógicos viram os mesmos pedidos dos manches da tela. O computador de
// bordo aceita um comando de cada vez, então o que se empurra entre um pedido e outro é somado.

/** O que o controle pede agora, de −1 a 1. */
export interface Sticks { push: [number, number, number]; spin: [number, number, number] }
export type Press = 'stop' | 'still' | 'port'

/** Folga no meio do analógico, e uma curva que deixa o começo mais fino. */
export function curve(v: number, dead = 0.14) {
  const a = Math.abs(v)
  return a < dead ? 0 : Math.sign(v) * ((a - dead) / (1 - dead)) ** 1.7
}

type Pad = Pick<Gamepad, 'axes' | 'buttons'>
/** Desenho padrão dos navegadores: empurra com o da esquerda e os gatilhos, gira com o da direita. */
export function read(p: Pad): Sticks {
  const b = (i: number) => p.buttons[i]?.value ?? 0, ax = (i: number) => curve(p.axes[i] ?? 0)
  return {
    // Corpo: frente, direita, baixo.
    push: [curve(b(7), 0.06) - curve(b(6), 0.06), ax(0), ax(1)],
    // Rolar, nariz para cima, nariz para a direita. Puxar o analógico levanta o nariz, como num avião.
    spin: [b(5) - b(4), ax(3), ax(2)],
  }
}
const BUTTONS: [number, Press][] = [[0, 'stop'], [1, 'still'], [3, 'port']]

export interface Handler {
  /** m/s no corpo, no intervalo `dt`. */
  push: (v: [number, number, number], dt: number) => void
  /** Velocidade de giro pedida, de −1 a 1 em cada eixo. */
  spin: (v: [number, number, number]) => void
  press: (p: Press) => void
}

const EVERY = 220

/** Lê o controle a cada quadro e entrega pedidos algumas vezes por segundo. Devolve como parar. */
export class PadReader {
  private down = new Set<number>()
  private last = 0
  private was = 0
  private sum: [number, number, number] = [0, 0, 0]
  private spun: [number, number, number] = [0, 0, 0]

  /** Um quadro: `now` em ms. Devolve o nome do controle em uso. */
  tick(pads: (Gamepad | null)[], now: number, h: Handler): string | null {
    const p = pads.find((x) => x?.connected && x.axes.length >= 4 && x.buttons.length >= 8)
    if (!p) {
      // Desligado no meio de um giro, a nave não pode continuar girando.
      if (this.spun.some((v) => v)) { this.spun = [0, 0, 0]; h.spin(this.spun) }
      this.down.clear()
      this.sum = [0, 0, 0]
      return null
    }
    for (const [i, name] of BUTTONS) {
      const on = !!p.buttons[i]?.pressed
      if (on && !this.down.has(i)) h.press(name)
      if (on) this.down.add(i)
      else this.down.delete(i)
    }
    const s = read(p)
    const dt = Math.min(0.2, Math.max(0, (now - this.was) / 1000))
    this.was = now
    this.sum = this.sum.map((v, i) => v + s.push[i] * dt) as typeof this.sum
    if (now - this.last < EVERY) return p.id
    this.last = now
    if (this.sum.some((v) => v)) { h.push(this.sum, EVERY / 1000); this.sum = [0, 0, 0] }
    // O giro é uma velocidade: só se manda quando muda, e ao soltar volta a zero.
    if (s.spin.some((v, i) => Math.abs(v - this.spun[i]) > 0.04 || (!v && this.spun[i]))) { this.spun = s.spin; h.spin(s.spin) }
    return p.id
  }
}
