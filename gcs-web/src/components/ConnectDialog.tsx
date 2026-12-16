// Tela "Conectar" do app desktop: simulador, rádio serial, UDP, TCP ou um voo gravado.
// A escolha fica salva e volta ao abrir o app (menos o simulador e a reprodução).

import { useEffect, useRef, useState } from 'react'
import { desktop, FAILS, MINE, savedLink, type FlightLog, type LinkConfig, type PortInfo } from '../lib/desktop'
import { dateTime } from '../lib/format'
import { t as tr, tk } from '../lib/i18n'
import { PRESET } from '../lib/labels'
import { station, useChannels } from '../lib/store'

type Kind = LinkConfig['kind']
const KINDS: { kind: Kind; title: string; text: string }[] = [
  { kind: 'simulator', title: tr('Simulador'), text: tr('Foguete, balão ou nave virtual, para treinar a contagem e testar sem hardware.') },
  { kind: 'serial', title: tr('Rádio serial'), text: tr('Rádio de telemetria ou receptor LoRa em USB.') },
  { kind: 'udp', title: tr('Rede (UDP)'), text: tr('Receptor que manda os pacotes pela rede.') },
  { kind: 'tcp', title: 'TCP', text: tr('Servidor de telemetria ou TNC em outra máquina.') },
  { kind: 'replay', title: tr('Reproduzir voo'), text: tr('Revê um voo gravado, sem comandar nada.') },
]
const FAIL_NAME: Record<string, string> = {
  ignition: tk('Ignitor não acende'), drogue: tk('Piloto não abre'), main: tk('Principal não abre'), baro: tk('Barômetro com defeito'), gps: tk('Sem GPS'), continuity: tk('Sem continuidade'), radio: tk('Rádio some no voo'), reset: tk('Computador reinicia em voo'),
}
const size = (b: number) => (b > 1e6 ? `${(b / 1e6).toFixed(1)} MB` : `${Math.round(b / 1e3)} kB`)

export function ConnectDialog() {
  useChannels('link')
  const last = savedLink()
  const [kind, setKind] = useState<Kind>(last?.kind ?? 'simulator')
  const [logs, setLogs] = useState<FlightLog[] | null>(null)
  const [file, setFile] = useState('')
  const [ports, setPorts] = useState<PortInfo[] | null>(null)
  const [port, setPort] = useState(last?.kind === 'serial' ? last.port : '')
  const [baud, setBaud] = useState(last?.kind === 'serial' ? last.baud : 57600)
  const [listen, setListen] = useState(last?.kind === 'udp' ? last.listen : '0.0.0.0:14650')
  const [address, setAddress] = useState(last?.kind === 'tcp' ? last.address : '127.0.0.1:5770')
  const [preset, setPreset] = useState(last?.kind === 'simulator' ? last.preset : MINE)
  const [scale, setScale] = useState(last?.kind === 'simulator' ? last.time_scale ?? 1 : 1)
  const [fail, setFail] = useState<string[]>([])
  const [showLog, setShowLog] = useState(false)
  const logBox = useRef<HTMLPreElement>(null)
  const scan = () => void desktop.serialPorts().then((p) => { setPorts(p); setPort((c) => c || p[0]?.name || '') }).catch(() => setPorts([]))
  useEffect(scan, [])
  useEffect(() => {
    if (kind !== 'replay' || logs) return
    desktop.logs().then((l) => { setLogs(l); setFile((f) => f || l[0]?.path || '') }).catch(() => setLogs([]))
  }, [kind, logs])
  useEffect(() => { if (logBox.current) logBox.current.scrollTop = logBox.current.scrollHeight })

  const config = (): LinkConfig => {
    switch (kind) {
      case 'simulator': return { kind, preset, time_scale: scale > 1 ? scale : undefined, fail: fail.length ? fail : undefined }
      case 'serial': return { kind, port, baud }
      case 'udp': return { kind, listen }
      case 'tcp': return { kind, address }
      case 'replay': return { kind, file }
    }
  }
  const valid = kind === 'serial' ? port.trim() !== '' : kind === 'replay' ? file !== '' : true
  const log = station.link?.log ?? []
  return (
    <div className="cx-back" role="dialog" aria-modal="true" aria-labelledby="cx-title">
      <form className="cx" onSubmit={(e) => { e.preventDefault(); if (valid) void station.startLink(config()) }}>
        <h2 id="cx-title">{tr('Conectar ao veículo')}</h2>
        <div className="cx-kinds" role="radiogroup" aria-label={tr('Tipo de conexão')}>
          {KINDS.map((k) => <button key={k.kind} type="button" role="radio" aria-checked={kind === k.kind} className={`cx-kind ${kind === k.kind ? 'on' : ''}`} onClick={() => setKind(k.kind)}><b>{k.title}</b><span>{k.text}</span></button>)}
        </div>
        <div className="cx-fields">
          {kind === 'simulator' && (
            <>
              <div className="cx-row2">
                <label className="field-inline">{tr('Veículo')}<select value={preset} onChange={(e) => setPreset(e.target.value)}><option value={MINE}>{tr('O meu, como está em Planejar')}</option>{Object.entries(PRESET).map(([id, n]) => <option key={id} value={id}>{tr(n)}</option>)}</select></label>
                <label className="field-inline">{tr('Aceleração do tempo')}<select value={scale} onChange={(e) => setScale(+e.target.value)}>{[1, 2, 5, 10, 20, 60].map((x) => <option key={x} value={x}>{x === 1 ? tr('Tempo real') : `${x}×`}</option>)}</select></label>
              </div>
              <div className="field-inline">{tr('Falhas para treinar')}</div>
              <div className="brow">{FAILS.map((f) => <button key={f} type="button" aria-pressed={fail.includes(f)} className={`chip ${fail.includes(f) ? 'on' : ''}`} onClick={() => setFail(fail.includes(f) ? fail.filter((x) => x !== f) : [...fail, f])}>{tr(FAIL_NAME[f])}</button>)}</div>
              <p className="hint">{tr('O veículo simulado roda o mesmo programa do computador de bordo. A física é a de um ponto com arrasto: serve para treinar e testar, não para certificar um projeto. O treino usa uma cópia da sua configuração e um diário à parte.')}</p>
            </>
          )}
          {kind === 'serial' && (
            <>
              <label className="field-inline">{tr('Porta')}
                <div className="cx-row">
                  <select value={port} onChange={(e) => setPort(e.target.value)} aria-label={tr('Porta serial')}>
                    {!ports && <option value="">{tr('procurando…')}</option>}
                    {ports?.length === 0 && <option value="">{tr('nenhuma porta encontrada')}</option>}
                    {port && !ports?.some((p) => p.name === port) && <option value={port}>{port}</option>}
                    {ports?.map((p) => <option key={p.name} value={p.name}>{p.name}{p.description ? ` (${p.description})` : ''}</option>)}
                  </select>
                  <button type="button" className="btn" onClick={scan}>{tr('Procurar de novo')}</button>
                </div>
              </label>
              <label className="field-inline">{tr('Velocidade (baud)')}<select value={baud} onChange={(e) => setBaud(+e.target.value)}>{[9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600].map((b) => <option key={b} value={b}>{b}</option>)}</select></label>
              <p className="hint">{tr('No Linux, se a porta não abrir, adicione seu usuário ao grupo dialout e entre de novo na sessão.')}</p>
            </>
          )}
          {kind === 'udp' && <label className="field-inline">{tr('Escutar em')}<input value={listen} onChange={(e) => setListen(e.target.value)} /></label>}
          {kind === 'tcp' && <label className="field-inline">{tr('Endereço')}<input value={address} onChange={(e) => setAddress(e.target.value)} /></label>}
          {kind === 'replay' && (
            <label className="field-inline">{tr('Voo gravado')}
              <select value={file} onChange={(e) => setFile(e.target.value)}>
                {!logs && <option value="">{tr('procurando…')}</option>}
                {logs?.length === 0 && <option value="">{tr('nenhum voo gravado ainda')}</option>}
                {logs?.map((l) => <option key={l.path} value={l.path}>{dateTime(l.modified * 1000)} · {size(l.bytes)}</option>)}
              </select>
            </label>
          )}
        </div>
        {station.linkError && <div className="cx-err" role="alert">{station.linkError}</div>}
        <div className="cx-foot">
          <button type="button" className="btn" onClick={() => setShowLog(!showLog)}>{showLog ? tr('Esconder log') : tr('Ver log da ponte')}</button>
          <span className="sp" />
          {station.link?.running && <button type="button" className="btn" onClick={() => station.closeLinkDialog()}>{tr('Continuar conectado')}</button>}
          <button type="submit" className="btn on" autoFocus disabled={!valid || station.linkBusy}>{station.linkBusy ? tr('Conectando…') : kind === 'replay' ? tr('Reproduzir') : tr('Conectar')}</button>
        </div>
        {showLog && <pre className="cx-log" ref={logBox}>{log.length ? log.join('\n') : tr('Sem mensagens ainda.')}</pre>}
      </form>
    </div>
  )
}
