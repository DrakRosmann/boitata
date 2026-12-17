// Cenários de treino: a lista com nome e explicação de cada um.

import { SCENARIO } from '../lib/labels'
import { t as tr, tk } from '../lib/i18n'
import type { ScenarioInfo } from '../types'

const GROUP: Record<string, string> = { espaco: tk('Espaço'), foguete: tk('Foguetes'), falha: tk('Foguetes com falha'), balao: tk('Balões') }

export function ScenarioList({ list, value, onPick }: { list: ScenarioInfo[]; value: string | null; onPick: (id: string) => void }) {
  return (
    <div className="scen">
      {Object.keys(GROUP).map((g) => (
        <div key={g}>
          <div className="sub">{tr(GROUP[g])}</div>
          <div className="cx-kinds">
            {list.filter((s) => s.group === g).map((s) => {
              const [name, text] = SCENARIO[s.id] ?? [s.id, '']
              return <button key={s.id} type="button" aria-pressed={value === s.id} className={`cx-kind ${value === s.id ? 'on' : ''}`} onClick={() => onPick(s.id)}><b>{tr(name)}</b><span>{tr(text)}</span><small>{s.place}</small></button>
            })}
          </div>
        </div>
      ))}
    </div>
  )
}
