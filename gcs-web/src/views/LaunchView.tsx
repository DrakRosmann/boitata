// Lançar: contagem, critérios, lista de verificação, votação, caixa de ignição e vento.

import { Confirm, Stat } from '../components/Fields'
import { cardinal, dateTime, fmtCount, fmtDist, fmtDuration, opt, until } from '../lib/format'
import { num, t as tr } from '../lib/i18n'
import { criterionName, holdReason, stateName } from '../lib/labels'
import { station, useChannels } from '../lib/store'
import type { LaunchMsg } from '../types'

const PHASE = (l: LaunchMsg): string =>
  ({ idle: tr('Contagem parada'), counting: tr('Contando'), hold: tr('Em espera: {r}', { r: holdReason(l.reason) }), ignition: tr('Ignição'), flight: tr('Em voo'), misfire: tr('Falha de ignição') })[l.phase]

export function LaunchView() {
  useChannels('launch', 'station', 'telemetry', 'conn', 'plan', 'ascent', 'sim')
  const l = station.launch
  const s = station.station
  const t = station.telem
  if (!l || !s) return <div className="full"><p className="hint">{tr('Aguardando a ponte…')}</p></div>
  const launcher = s.profile.kind === 'spacecraft' && !!s.profile.space.launcher
  if ((s.profile.kind === 'spacecraft' && !launcher) || t?.kind === 'spacecraft') {
    return <div className="full"><div className="card"><h3>{tr('Nave em órbita')}</h3><p className="desc">{tr('Uma nave já em órbita não tem contagem. Para lançá-la, escolha um lançador em Planejar. As passagens e os comandos dela ficam em Órbita.')}</p><div className="brow"><button className="btn on" onClick={() => station.setView('orbit')}>{tr('Abrir Órbita')}</button></div></div></div>
  }
  const cfg = s.launch
  const count = l.phase === 'idle' ? cfg.count_s : l.left
  const balloon = s.profile.kind === 'probe'
  const bad = l.criteria.filter((c) => !c.ok)
  const now = (f: number) => l.phase === 'idle' ? false : l.left <= f
  const allDone = l.done.every(Boolean) && l.done.length > 0
  return (
    <div className="full launch">
      <section className={`clock ${l.phase}`} aria-live="off">
        <span className="ph">{PHASE(l)}</span>
        <b>{fmtCount(count)}</b>
        {l.phase === 'misfire' && <p className="crit">{l.safe_in > 0 ? tr('Ninguém se aproxima da rampa por mais {s} s.', { s: Math.ceil(l.safe_in) }) : tr('O tempo de segurança acabou. Aproxime-se pelo lado, com a chave da caixa na mão.')}</p>}
        {l.phase === 'flight' && t?.t_flight != null && <p>{tr('{s} de voo, {a} de altura', { s: fmtDuration(t.t_flight), a: fmtDist(t.alt) })}</p>}
        <div className="brow center">
          {(l.phase === 'idle' || l.phase === 'misfire') && <button className="btn on big" disabled={!station.canCommand || l.safe_in > 0} onClick={() => station.send({ cmd: 'count_start' })}>{tr('Iniciar contagem')}</button>}
          {l.phase === 'counting' && <button className="btn big hold" onClick={() => station.send({ cmd: 'count_hold' })}>{tr('SEGURAR')}</button>}
          {l.phase === 'hold' && <button className="btn on big" onClick={() => station.send({ cmd: 'count_resume' })}>{tr('Retomar')}</button>}
          {l.phase !== 'idle' && l.phase !== 'flight' && <Confirm ask={tr('Cancelar mesmo?')} className="btn big" onConfirm={() => station.send({ cmd: 'count_scrub' })}>{tr('Cancelar lançamento')}</Confirm>}
          {l.phase === 'flight' && <><button className="btn on big" onClick={() => station.setView('fly')}>{tr('Acompanhar no mapa')}</button>{t?.state === 'Landed' && <button className="btn big" onClick={() => station.send({ cmd: 'count_scrub' })}>{tr('Encerrar')}</button>}</>}
        </div>
        <p className="hint">{balloon ? tr('No T−0 solte o balão à mão.') : cfg.ignition === 'pad_box' ? tr('A caixa de ignição é armada em T−10 e acende em T−0. Segurar a contagem desarma a caixa.') : tr('Ignição manual: no T−0 acione o seu próprio sistema de disparo.')}</p>
      </section>

      <div className="cols">
        <section className="card">
          <h3>{tr('Critérios')} <span className={`tag ${!bad.length ? 'go' : bad.some((c) => now(c.from)) ? 'no' : ''}`}>{bad.length ? tr('{n} pendentes', { n: bad.length }) : 'GO'}</span></h3>
          {l.criteria.map((c) => (
            <div key={c.id} className={`crow ${c.ok ? 'go' : now(c.from) ? 'no' : 'wait'}`}>
              <i aria-hidden="true">{c.ok ? '✓' : '✕'}</i>
              <span>{criterionName(c.id)}{!c.ok && c.from < 1e6 && l.phase !== 'hold' && <small>{tr('exigido a partir de {t}', { t: fmtCount(c.from) })}</small>}</span>
              <b>{c.value === null ? (c.ok ? 'ok' : tr('não')) : `${num(c.value, c.id === 'wind' || c.id === 'gust' || c.id === 'tilt' ? 1 : 0)} / ${num(c.limit ?? 0, 0)}`}</b>
            </div>
          ))}
        </section>

        <section className="card">
          <h3>{tr('Lista de verificação')} <span className={`tag ${allDone ? 'go' : ''}`}>{l.done.filter(Boolean).length} / {l.done.length}</span></h3>
          {cfg.checklist.map((c, i) => (
            <label key={i} className="ck"><input type="checkbox" checked={!!l.done[i]} disabled={station.hello?.replay} onChange={(e) => station.send({ cmd: 'check', index: i, done: e.target.checked })} /><span>{c}</span></label>
          ))}
          {!cfg.checklist.length && <p className="hint">{tr('Lista vazia. Monte a sua em Configurar, Contagem.')}</p>}
          <h3 style={{ marginTop: 18 }}>{tr('Votação')}</h3>
          {cfg.polls.map((p) => {
            const v = l.votes[p]
            return (
              <div key={p} className="vote"><span>{p}</span>
                <button className={`btn ${v === true ? 'go' : ''}`} aria-pressed={v === true} onClick={() => station.send({ cmd: 'vote', who: p, go: v === true ? null : true })}>GO</button>
                <button className={`btn ${v === false ? 'danger' : ''}`} aria-pressed={v === false} onClick={() => station.send({ cmd: 'vote', who: p, go: v === false ? null : false })}>NO-GO</button>
              </div>
            )
          })}
        </section>

        <div className="stack">
          <section className="card">
            <h3>{tr('Veículo')} <span className="tag">{stateName(t?.state)}</span></h3>
            <div className="vals">
              <Stat k={tr('Bateria')} v={opt(t?.batt, 1)} u="V" cls={t?.low_batt ? 'crit' : ''} />
              <Stat k={tr('Inclinação')} v={opt(t?.tilt, 1)} u="°" />
              {!launcher && <><Stat k={tr('Piloto')} v={t?.deploy.drogue_ready ? tr('pronto') : '—'} />
                <Stat k={tr('Principal')} v={t?.deploy.main_ready ? tr('pronto') : '—'} /></>}
            </div>
            {t?.default_key && <p className="warnbox">{tr('O veículo usa a chave de comando de fábrica: qualquer pessoa com um rádio igual pode comandá-lo. Troque a chave antes de voar.')}</p>}
            <div className="brow pad">
              <Confirm className="btn danger" ask={t?.armed ? tr('Desarmar mesmo?') : tr('Armar mesmo?')} disabled={!station.canCommand || !!t?.t_flight} onConfirm={() => station.uplink(t?.armed ? 'Disarm' : 'Arm')}>{t?.armed ? tr('Desarmar') : tr('Armar')}</Confirm>
              <button className="btn" disabled={!station.canCommand} onClick={() => station.uplink('Buzzer', t?.buzzer ? 0 : 1)}>{t?.buzzer ? tr('Calar o apito') : tr('Apitar')}</button>
              <button className="btn" disabled={!station.canCommand || t?.armed} onClick={() => station.uplink('Zero')}>{tr('Zerar altitude')}</button>
            </div>
          </section>
          {!balloon && cfg.ignition === 'pad_box' && <PadBox />}
          {launcher && <Window />}
          <Weather launcher={launcher} />
        </div>
      </div>
    </div>
  )
}

const Lamp = ({ ok, hot, k, v }: { ok?: boolean; hot?: boolean; k: string; v: string }) => <div className={`lamp ${hot ? 'hot' : ok ? 'ok' : ''}`}><i /><span>{k}</span><b>{v}</b></div>

function PadBox() {
  const p = station.telem?.pad
  const on = !!p?.connected
  return (
    <section className="card">
      <h3>{tr('Caixa de ignição')} <span className={`tag ${on ? (p.armed ? 'no' : 'go') : ''}`}>{!on ? tr('sem sinal') : p.armed ? tr('ARMADA') : tr('segura')}</span></h3>
      <div className="lamps">
        <Lamp k={tr('Chave física')} ok={on && p.key} v={!on ? '—' : p.key ? tr('ligada') : tr('desligada')} />
        <Lamp k={tr('Ignitor')} ok={on && p.continuity} v={!on ? '—' : p.continuity ? tr('contínuo') : p.fired ? tr('queimado') : tr('aberto')} />
        <Lamp k={tr('Sirene')} hot={on && p.siren} v={!on ? '—' : p.siren ? tr('tocando') : tr('quieta')} />
        <Lamp k={tr('Bateria')} ok={on && p.batt > 11} v={on ? `${num(p.batt, 1)} V` : '—'} />
      </div>
      <div className="brow pad">
        <button className="btn" disabled={!station.canCommand || !on} onClick={() => station.uplink('PadSiren', p?.siren ? 0 : 1)}>{tr('Testar sirene')}</button>
        <button className="btn danger" disabled={!station.canCommand || !on} onClick={() => { station.send({ cmd: 'count_hold' }); station.uplink('PadDisarm') }}>{tr('Desarmar a caixa')}</button>
      </div>
    </section>
  )
}

/** Quando o plano da órbita serve à missão. */
function Window() {
  const a = station.ascent, c = a?.climb
  const now = station.telem?.t ?? Date.now()
  const pad = station.sim?.mission?.status === 'pad'
  return (
    <section className="card">
      <h3>{tr('Hora de lançar')} {c && <span className={`tag ${c.ok ? 'go' : 'no'}`}>{c.ok ? tr('chega à órbita') : tr('não chega')}</span>}</h3>
      {a?.window && c ? <>
        <div className="vals">
          <Stat k={tr('Melhor hora')} v={dateTime(a.window)} cls="when" /><Stat k={tr('Falta')} v={a.window > now ? until(a.window - now) : '—'} />
          <Stat k={tr('Órbita')} v={`${num(c.pe, 0)} × ${num(c.ap, 0)}`} u="km" /><Stat k={tr('Folga no segundo estágio')} v={num(c.left_dv, 0)} u="m/s" />
        </div>
        {pad && <p className="hint">{tr('No simulador, o relógio vai para essa hora quando o motor acende: pode contar sem pressa.')}</p>}
      </> : <p className="hint">{tr('Calculando…')}</p>}
    </section>
  )
}

function Weather({ launcher }: { launcher: boolean }) {
  const p = station.telem?.pad
  const s = station.station!
  const measured = p?.connected && p.wind !== null
  const g = s.wind[0]
  const wind = measured ? p.wind : g?.speed, from = measured ? p.wind_dir : g?.from
  const pl = station.plan
  return (
    <section className="card">
      <h3>{launcher ? tr('Vento') : tr('Vento e pouso')} <span className="tag">{measured ? tr('medido na rampa') : g ? tr('informado') : tr('sem dados')}</span></h3>
      <div className="vals">
        <Stat k={tr('Vento')} v={opt(wind, 1)} u={wind === undefined ? '' : `m/s ${tr('de')} ${cardinal(from ?? 0)}`} />
        <Stat k={tr('Rajada')} v={opt(measured ? p.gust : null, 1)} u="m/s" />
        <Stat k={tr('Temperatura')} v={opt(measured ? p.temp : null, 1)} u="°C" />
        <Stat k={tr('Umidade')} v={measured ? p.humidity : '—'} u="%" />
        {!launcher && <><Stat k={tr('Apogeu previsto')} v={pl ? fmtDist(pl.apogee) : '—'} />
          <Stat k={tr('95% dos pousos até')} v={pl ? fmtDist(pl.landing_dist + pl.r95) : '—'} /></>}
      </div>
    </section>
  )
}
