// Toda chave usada com t('…') precisa estar no dicionário inglês.

import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { EN } from './i18n-en'
import { setLang, t } from './i18n'

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((f) => {
    const p = join(dir, f)
    return statSync(p).isDirectory() ? files(p) : /\.tsx?$/.test(f) && !f.endsWith('.test.ts') ? [p] : []
  })
}

/** Chaves literais: t('…') e t("…"), sem interpolação. */
export function keysIn(src: string): string[] {
  const out: string[] = []
  const re = /\b(?:t|tk|tr)\(\s*(['"])((?:\\.|(?!\1).)*)\1/g
  for (const m of src.matchAll(re)) out.push(m[2].replace(/\\(['"\\])/g, '$1'))
  return out
}

describe('i18n', () => {
  const src = new URL('..', import.meta.url).pathname
  const all = files(src).flatMap((f) => keysIn(readFileSync(f, 'utf8')).map((k) => [k, f] as const))

  it('encontra chaves no código', () => {
    expect(all.length).toBeGreaterThan(50)
  })

  it('todas as chaves têm tradução para o inglês', () => {
    const missing = [...new Set(all.filter(([k]) => !(k in EN)).map(([k, f]) => `${f.replace(src, '')}: ${k}`))]
    expect(missing).toEqual([])
  })

  it('as traduções mantêm as variáveis {x}', () => {
    const vars = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join(',')
    const wrong = Object.entries(EN).filter(([pt, en]) => vars(pt) !== vars(en)).map(([pt]) => pt)
    expect(wrong).toEqual([])
  })

  it('não sobra tradução sem uso', () => {
    const used = new Set(all.map(([k]) => k))
    expect(Object.keys(EN).filter((k) => !used.has(k))).toEqual([])
  })

  it('troca a língua e preenche variáveis', () => {
    setLang('en')
    expect(t('Apogeu')).toBe('Apogee')
    setLang('pt')
    expect(t('daqui a {h} h', { h: 3 })).toBe('daqui a 3 h')
  })
})
