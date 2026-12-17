// Testes de ponta a ponta contra o veículo simulado (boitata-vehicle):
//   cargo build --bins && node tests/simulador.mjs
// ONLY=texto roda só os cenários com o texto no nome.

import { createServer } from 'node:net'
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { metros, Ponte, run, sleep, suite, tempDir } from './ponte.mjs'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const bin = (n) => process.env[`${n.toUpperCase().replaceAll('-', '_')}_BIN`] ?? join(root, 'target', process.env.PROFILE ?? 'debug', n)
const SITE = { lat: -2.3733, lon: -44.3964, elev: 40 }
let port = 28800

/** Ponte + simulador em portas próprias (não esbarram num app aberto). */
async function pilha({ preset = 'alta_potencia', sim = [], bridge = [], veiculo = true, dir = tempDir('teste') } = {}) {
  const p = { ws: ++port, radio: ++port }
  const ponteArgs = ['--ws', `127.0.0.1:${p.ws}`, '--link', `udpin:127.0.0.1:${p.radio}`, '--station-file', join(dir, 'estacao.json'), '--flights-file', join(dir, 'voos.json'), '--log-dir', join(dir, 'logs')]
  const s = {
    ...p, dir, url: `ws://127.0.0.1:${p.ws}`,
    ponte: run(bin('boitata-bridge'), [...ponteArgs, ...bridge]),
    veiculo: null,
    async cliente(query = '') {
      const c = await new Ponte(this.url + query).connect()
      if (veiculo) await c.until(() => c.t?.connected && c.t.state, 15_000, 'telemetria do veículo')
      return c
    },
    stop() { this.ponte.kill(); this.veiculo?.kill() },
  }
  await sleep(400)
  if (veiculo) s.veiculo = run(bin('boitata-vehicle'), ['--link', `udpout:127.0.0.1:${p.radio}`, '--preset', preset, '--lat', SITE.lat, '--lon', SITE.lon, '--elev', SITE.elev, ...sim])
  return s
}

async function com(opts, fn) {
  const s = await pilha(opts)
  try {
    await fn(s, await s.cliente())
  } finally { s.stop() }
}

const igual = (a, b, o) => { if (JSON.stringify(a) !== JSON.stringify(b)) throw new Error(`${o}: ${JSON.stringify(a)} em vez de ${JSON.stringify(b)}`) }
const verdade = (x, o) => { if (!x) throw new Error(o) }

/** Configura uma contagem curta, marca tudo e vota GO. */
async function preparar(c, launch = {}) {
  const base = c.last.station.launch
  const cfg = { ...base, count_s: 14, holds: [], checklist: ['Área livre'], polls: ['Segurança'], ...launch }
  c.send({ cmd: 'config_set', patch: { site: SITE, launch: cfg, rail: { length_m: 5, tilt: 4, azimuth: 90 }, wind: [{ alt: 10, speed: 4, from: 90 }, { alt: 1500, speed: 8, from: 105 }] } })
  await c.until(() => c.last.station.launch.count_s === cfg.count_s && c.last.plan?.plan, 20_000, 'configuração e plano')
  c.send({ cmd: 'check', index: 0, done: true })
  c.send({ cmd: 'vote', who: 'Segurança', go: true })
  await c.until(() => c.last.launch.done[0] && c.last.launch.votes['Segurança'], 5_000, 'lista e votação')
}

const falhas = await suite('Ponte + simulador', [
  ['token: recusa sem ele e aceita com ele', async () => {
    const s = await pilha({ bridge: ['--token', 'segredo'], veiculo: false })
    try {
      for (const q of ['', '/?token=outro']) {
        if (await new Ponte(s.url + q).connect().then(() => true, () => false)) throw new Error(`conectou com ${q || 'nada'}`)
      }
      ;(await new Ponte(`${s.url}/?token=segredo`).connect()).close()
    } finally { s.stop() }
  }],

  ['foguete: contagem, ignição pela caixa, voo, pouso e diário', () => com({ sim: ['--time-scale', '4'] }, async (s, c) => {
    await preparar(c)
    const r = await c.uplink('Arm')
    igual([r.result, r.reason], ['Ok', 'None'], 'armar')
    await c.until(() => c.t.state === 'Armed' && c.t.pad?.connected, 5_000, 'armado e com a caixa')
    c.send({ cmd: 'count_start' })
    await c.until(() => c.last.launch.phase === 'counting' && c.last.launch.left < 9 && c.t.pad.armed, 12_000, 'caixa armada na contagem final')
    verdade(c.t.pad.siren, 'a sirene devia tocar')
    verdade(!c.t.prop.measured && c.t.prop.stages[0].state === 'ready' && c.t.prop.stages[0].prop === c.t.prop.stages[0].full && c.t.prop.thrust === 0, JSON.stringify(c.t.prop))
    await c.until(() => c.events.includes('Liftoff'), 12_000, 'decolagem')
    await c.until(() => c.t.prop.stages[0].state === 'lit' && c.t.prop.stages[0].prop < c.t.prop.stages[0].full * 0.8 && c.t.q > 100 && c.t.coast, 5_000, 'propelente caindo')
    verdade(c.t.prop.twr > 1 && c.t.att.pitch > 60 && c.t.coast.apogee > c.t.alt, JSON.stringify([c.t.prop, c.t.att, c.t.coast]))
    await c.until(() => c.t.state === 'Coast' && c.t.impact, 10_000, 'onde cai sem paraquedas')
    verdade(c.t.impact.v > 60 && c.t.impact.eta > 10, JSON.stringify(c.t.impact))
    verdade(c.last.launch.phase === 'flight' || (await sleep(400), c.last.launch.phase === 'flight'), 'fase de voo')
    await c.until(() => c.t.state === 'Drogue' && c.t.landing, 30_000, 'previsão de pouso no piloto')
    verdade(c.t.prop.stages[0].state === 'empty' && c.t.att === null && c.t.max_q > 1000, JSON.stringify([c.t.prop, c.t.att, c.t.max_q]))
    const previsto = c.t.landing
    await c.until(() => c.events.includes('Landed'), 120_000, 'pouso')
    igual(c.events, ['Armed', 'Liftoff', 'Burnout', 'Apogee', 'DrogueCmd', 'DrogueOk', 'MainCmd', 'MainOk', 'Landed'], 'eventos')
    const erro = metros(previsto, c.t)
    verdade(erro < 150, `pouso previsto a ${erro.toFixed(0)} m do real`)
    const plano = c.last.plan.plan
    verdade(Math.abs(c.t.max_alt / plano.apogee - 1) < 0.1, `apogeu ${c.t.max_alt} e previsto ${plano.apogee}`)
    await c.until(() => c.last.flights.flights.length === 1, 5_000, 'diário')
    const f = c.last.flights.flights[0]
    verdade(f.outcome === 'landed' && f.max_alt > 1000 && f.log_file.endsWith('.bvoo'), JSON.stringify(f))
    verdade(c.track.length > 100, `rastro com ${c.track.length} pontos`)
  })],

  ['contagem: critério não atendido segura e diz por quê', () => com({}, async (s, c) => {
    await preparar(c, { count_s: 40 })
    c.send({ cmd: 'count_start' })
    // Ninguém armou: para em T-30.
    await c.until(() => c.last.launch.phase === 'hold', 20_000, 'espera automática')
    igual(c.last.launch.reason, 'armed', 'motivo')
    c.send({ cmd: 'count_resume' })
    const e = await c.next('error', 3_000)
    verdade(e.message.includes('armed'), e.message)
    await c.uplink('Arm')
    await c.until(() => c.t.armed, 3_000, 'armar')
    c.send({ cmd: 'count_resume' })
    await c.until(() => c.last.launch.phase === 'counting', 3_000, 'retomar')
    c.send({ cmd: 'vote', who: 'Segurança', go: false })
    await c.until(() => c.last.launch.phase === 'hold' && c.last.launch.reason === 'nogo', 3_000, 'NO-GO')
    c.send({ cmd: 'count_scrub' })
    await c.until(() => c.last.launch.phase === 'idle', 3_000, 'cancelar')
  })],

  ['contagem: espera na contagem final desarma a caixa', () => com({}, async (s, c) => {
    await preparar(c, { count_s: 13 })
    await c.uplink('Arm')
    await c.until(() => c.t.armed, 3_000, 'armar')
    c.send({ cmd: 'count_start' })
    await c.until(() => c.t.pad.armed, 10_000, 'caixa armada')
    c.send({ cmd: 'count_hold' })
    await c.until(() => !c.t.pad.armed && c.last.launch.phase === 'hold', 4_000, 'caixa desarmada')
    verdade(c.last.launch.left >= 30, 'devia recomeçar de T-30')
    verdade(!c.events.includes('Liftoff'), 'decolou')
  })],

  ['contagem: sem interface nenhuma, para sozinha', () => com({}, async (s, c) => {
    await preparar(c, { count_s: 25, ignition: 'manual' })
    await c.uplink('Arm')
    await c.until(() => c.t.armed, 3_000, 'armar')
    c.send({ cmd: 'count_start' })
    await c.until(() => c.last.launch.phase === 'counting', 3_000, 'contar')
    c.close()
    await sleep(5_000)
    const c2 = await s.cliente()
    await c2.until(() => c2.last.launch.phase === 'hold' && c2.last.launch.reason === 'no_ui', 2_000, 'espera')
  })],

  ['falha de ignição: tempo de segurança', () => com({ sim: ['--fail', 'ignition'] }, async (s, c) => {
    await preparar(c, { count_s: 12 })
    await c.uplink('Arm')
    await c.until(() => c.t.armed, 3_000, 'armar')
    c.send({ cmd: 'count_start' })
    await c.until(() => c.last.launch.phase === 'misfire', 35_000, 'falha de ignição')
    verdade(c.t.pad.fired && !c.t.pad.armed && c.last.launch.safe_in > 50, 'caixa desarmada e tempo de segurança')
    c.send({ cmd: 'count_start' })
    verdade((await c.next('error', 3_000)).message.includes('segurança'), 'devia recusar')
  })],

  ['interface não aciona a caixa fora da contagem', () => com({}, async (s, c) => {
    for (const name of ['PadArm', 'PadFire']) {
      c.send({ cmd: 'uplink', name })
      verdade((await c.next('error', 3_000)).message.includes('contagem'), name)
    }
  })],

  ['chave: frase errada é ignorada, a certa comanda', () => com({ sim: ['--key', 'curupira'] }, async (s, c) => {
    verdade(!c.t.default_key, 'não devia ser a chave de fábrica')
    igual((await c.uplink('Buzzer', 1)).result, 'Timeout', 'com a chave errada')
    await c.until(() => c.t.tc_bad > 0, 3_000, 'recusas contadas')
    c.send({ cmd: 'config_set', patch: { key: 'curupira' } })
    await c.until(() => c.last.station.has_key, 3_000, 'chave guardada')
    igual((await c.uplink('Buzzer', 1)).result, 'Ok', 'com a chave certa')
    await c.until(() => c.t.buzzer, 3_000, 'apito')
    verdade(!JSON.stringify(c.msgs).includes('curupira'), 'a ponte mostrou a chave')
  })],

  ['parâmetros: lê, grava, recusa fora da faixa e com o veículo armado', () => com({}, async (s, c) => {
    await c.until(() => Object.keys(c.last.params?.values ?? {}).length === c.last.params.defs.length, 8_000, 'lista de parâmetros')
    c.send({ cmd: 'param_set', name: 'MAIN_ALT', value: 321 })
    await c.until(() => c.last.params.values.MAIN_ALT === 321, 8_000, 'valor novo lido de volta')
    c.send({ cmd: 'param_set', name: 'MAIN_ALT', value: 99999 })
    await c.next('error', 3_000)
    await c.uplink('Arm')
    await c.until(() => c.t.armed, 3_000, 'armar')
    c.send({ cmd: 'param_set', name: 'MAIN_ALT', value: 100 })
    verdade((await c.next('error', 3_000)).message.includes('desarme'), 'mensagem')
  })],

  ['perfil: vai para o computador de bordo, com o temporizador de reserva', () => com({}, async (s, c) => {
    await preparar(c)
    const plano = c.last.plan.plan
    c.send({ cmd: 'push_profile' })
    const valor = (n) => c.last.params.values[n]
    await c.until(() => valor('APOGEE_TMR') > 0, 15_000, 'temporizador gravado')
    igual(valor('APOGEE_TMR'), Math.ceil(plano.t_apogee * 1.2 + 2), 'temporizador de reserva')
    igual(valor('MAIN_ALT'), c.last.station.profile.recovery.main_alt, 'altura do principal')
  })],

  ['rádio ruim: 30% de perda e ainda assim comanda e vê todos os eventos', () => com({ sim: ['--loss', '30', '--time-scale', '4'] }, async (s, c) => {
    await preparar(c)
    igual((await c.uplink('Arm')).result, 'Ok', 'armar')
    await c.until(() => c.t.loss > 10 && c.t.armed, 10_000, 'perda medida')
    c.send({ cmd: 'count_start' })
    await c.until(() => c.events.includes('Landed'), 180_000, 'pouso')
    for (const e of ['Liftoff', 'Apogee', 'DrogueCmd', 'MainCmd']) verdade(c.events.includes(e), `perdeu ${e}`)
  })],

  ['reprodução: a gravação mostra o mesmo voo e não manda comandos', async () => {
    const s = await pilha({ sim: ['--time-scale', '10'] })
    let r
    try {
      const c = await s.cliente()
      await preparar(c)
      await c.uplink('Arm')
      await c.until(() => c.t.armed, 3_000, 'armar')
      c.send({ cmd: 'count_start' })
      await c.until(() => c.events.includes('Landed'), 120_000, 'pouso')
      const [ap, n] = [c.t.max_alt, c.events.length]
      await sleep(1_500)
      s.stop()
      const log = readdirSync(join(s.dir, 'logs'))[0]
      r = await pilha({ bridge: ['--replay', join(s.dir, 'logs', log), '--replay-speed', '20'], veiculo: false, dir: s.dir })
      const v = await new Ponte(r.url).connect()
      verdade(v.last.hello?.replay || (await v.until(() => v.last.hello, 2000, 'hello'), v.last.hello.replay), 'devia dizer que é reprodução')
      await v.until(() => v.events.includes('Landed'), 60_000, 'pouso na reprodução')
      igual([v.t.max_alt, v.events.filter((e) => e !== 'Boot').length], [ap, n], 'apogeu e eventos')
      v.send({ cmd: 'replay', seek: 0.3, paused: true })
      await v.until(() => v.t.alt < 5 && !v.events.includes('Liftoff') && v.last.replay.paused, 5_000, 'voltar ao começo')
      v.send({ cmd: 'uplink', name: 'Arm' })
      verdade((await v.next('error', 3_000)).message.includes('reprodução'), 'mensagem')
      igual(v.last.flights.flights.length, 1, 'a reprodução não entra no diário')
    } finally { s.stop(); r?.stop() }
  }],

  ['balão: solta, mede o vento, corta a linha e prevê o pouso', () => com({ preset: 'balao', sim: ['--time-scale', '20', '--release-after', '2'] }, async (s, c) => {
    const perfil = c.last.hello.presets.find((p) => p.id === 'balao').profile
    c.send({ cmd: 'config_set', patch: { profile: perfil, site: SITE, wind: [{ alt: 10, speed: 4, from: 90 }] } })
    await c.until(() => c.last.plan?.plan?.apogee > 29_000, 15_000, 'plano do balão')
    await c.uplink('Arm')
    await c.until(() => c.t.state === 'Ascent' && c.t.alt > 2500, 60_000, 'subida')
    verdade(c.t.env && c.t.env.temp < 20, 'sensores de ambiente')
    igual((await c.uplink('Cutdown')).result, 'Ok', 'corte')
    await c.until(() => c.t.state === 'Descent' && c.t.landing, 20_000, 'descida com previsão')
    const previsto = c.t.landing
    await c.until(() => c.events.includes('Landed'), 90_000, 'pouso')
    const erro = metros(previsto, c.t)
    verdade(erro < 400, `pouso previsto a ${erro.toFixed(0)} m do real, a ${c.t.dist.toFixed(0)} m da partida`)
  })],

  ['nave: órbita pelo rádio, passagens, Doppler, modos e rotor', async () => {
    const alvos = []
    const rotor = createServer((k) => k.on('data', (d) => { alvos.push(d.toString().trim()); k.write('RPRT 0\n') }))
    await new Promise((r) => rotor.listen(0, '127.0.0.1', r))
    const s = await pilha({ preset: 'nave', sim: ['--in-orbit', '--one-station'] })
    try {
      const c = await s.cliente()
      const perfil = c.last.hello.presets.find((p) => p.id === 'nave').profile
      c.send({ cmd: 'config_set', patch: { profile: perfil, site: SITE, rotator: { on: true, addr: `127.0.0.1:${rotor.address().port}` } } })
      await c.until(() => c.last.orbit?.onboard && c.last.orbit.passes.length > 3, 20_000, 'órbita e passagens')
      await c.until(() => c.t.sat?.look?.el > 0 && Math.abs(c.t.sat.doppler) > 100, 5_000, 'nave em visada')
      verdade(Math.abs(c.t.sat.alt_km - 500) < 25 && c.t.space.soc > 50, JSON.stringify(c.t.sat))
      verdade(metros(c.t.sat, c.t) < 30_000, 'SGP4 e GPS de bordo discordam')
      igual((await c.uplink('SetMode', 23)).result, 'Ok', 'modo ciência')
      await c.until(() => c.t.state === 'Science' && c.t.payload_on, 3_000, 'ciência')
      igual((await c.uplink('Arm')).reason, 'WrongVehicle', 'nave não arma')
      await c.until(() => alvos.length > 1, 5_000, 'apontamento do rotor')
      verdade(/^P \d+\.\d \d+\.\d$/.test(alvos[0]), alvos[0])
    } finally { s.stop(); rotor.close() }
  }],

  ['reinício em voo: continua, recupera e a gravação de bordo vai para o diário', async () => {
    const s = await pilha({ sim: ['--time-scale', '6', '--fail', 'reset', '--fail', 'radio'] })
    let r
    try {
      const c = await s.cliente()
      await preparar(c)
      igual(c.last.onboard.flights, [], 'memória vazia antes do voo')
      await c.uplink('Arm')
      await c.until(() => c.t.armed, 3_000, 'armar')
      c.send({ cmd: 'count_start' })
      await c.until(() => c.t.state === 'Drogue', 60_000, 'piloto aberto')
      c.send({ cmd: 'onboard_erase' })
      await c.until(() => c.events.includes('Landed'), 120_000, 'pouso')
      igual(c.events.filter((e, i) => c.events.indexOf(e) !== i), [], 'eventos repetidos')
      verdade(!c.events.includes('Burnout'), 'o rádio devia ter perdido o fim da queima')
      await c.until(() => c.last.flights.flights.length === 1 && c.last.onboard.flights.length === 1, 15_000, 'diário e gravação')
      verdade(c.last.onboard.used > 50_000, `o comando de apagar em voo não podia valer (${c.last.onboard.used} bytes)`)
      const n = c.last.onboard.flights[0].n
      c.send({ cmd: 'onboard_fetch', n })
      await c.until(() => c.last.onboard.download?.done > 0, 10_000, 'download')
      await c.until(() => c.last.flights.flights[0].onboard_file, 180_000, 'gravação no diário')
      igual(c.last.flights.flights.length, 1, 'o mesmo voo, não outro')
      const arquivo = c.last.flights.flights[0].onboard_file
      c.send({ cmd: 'onboard_erase' })
      await c.until(() => c.last.onboard.used === 0 && !c.last.onboard.flights.length, 15_000, 'memória apagada')
      const apogeu = c.t.max_alt
      s.stop()
      // O rádio sumiu no meio do voo; a gravação de bordo tem tudo.
      r = await pilha({ bridge: ['--replay', arquivo, '--replay-speed', '20'], veiculo: false })
      const v = await new Ponte(r.url).connect()
      await v.until(() => v.events.includes('Landed'), 60_000, 'pouso na gravação de bordo')
      for (const e of ['Liftoff', 'Burnout', 'Resumed', 'Apogee', 'DrogueOk', 'MainOk']) verdade(v.events.includes(e), `a gravação não tem ${e}: ${v.events}`)
      verdade(Math.abs(v.t.max_alt / apogeu - 1) < 0.02, `apogeu ${v.t.max_alt} na gravação e ${apogeu} no rádio`)
    } finally { s.stop(); r?.stop() }
  }],

  ['queda sem paraquedas: entra no plano e no critério da área', () => com({}, async (s, c) => {
    await preparar(c)
    const { plan } = c.last.plan
    verdade(plan.ballistic.dist > plan.landing_dist && plan.ballistic.v > 60 && plan.ballistic.points.length > 50, JSON.stringify({ ...plan.ballistic, points: 0 }))
    const area = () => c.last.launch.criteria.find((x) => x.id === 'area')
    const raio = (plan.max_range + plan.ballistic.max_range) / 2
    verdade(plan.ballistic.max_range > plan.max_range, 'a queda devia ir mais longe que o pouso')
    const launch = { ...c.last.station.launch, safe_radius: raio }
    c.send({ cmd: 'config_set', patch: { launch } })
    await c.until(() => area()?.ok === false, 5_000, 'área pequena para a queda')
    c.send({ cmd: 'config_set', patch: { launch: { ...launch, safe_ballistic: false } } })
    await c.until(() => area()?.ok === true, 5_000, 'área basta para o pouso com paraquedas')
  })],

  ['missão à Lua: órbita do perfil, plano guardado e plano ruim recusado', async () => {
    const s = await pilha({ veiculo: false })
    try {
      const c = await new Ponte(s.url).connect()
      await c.until(() => c.last.station && c.last.hello, 3_000, 'configuração')
      verdade(c.last.hello.engines.length > 5 && ['geo', 'lua', 'marte', 'venus'].every((id) => c.last.hello.presets.some((p) => p.id === id)), 'missões e motores')
      const profile = c.last.hello.presets.find((p) => p.id === 'lua').profile
      c.send({ cmd: 'config_set', patch: { profile, site: SITE } })
      await c.until(() => c.last.orbit?.planned && c.t?.sat?.r, 10_000, 'órbita do perfil')
      const { r, v } = c.t.sat
      verdade(Math.abs(Math.hypot(...r) - 6578) < 30 && Math.abs(Math.hypot(...v) - 7.78) < 0.05, JSON.stringify(c.t.sat))
      const plan = { t0: c.t.t, r, v, nodes: [{ t: c.t.t + 3.6e6, dv: [3130.25, -12.5, 3] }] }
      const com = (p) => c.send({ cmd: 'config_set', patch: { profile: { ...c.last.station.profile, space: { ...c.last.station.profile.space, plan: p } } } })
      com(plan)
      await c.until(() => c.last.station.profile.space.plan?.nodes.length === 1, 3_000, 'plano guardado')
      com({ ...plan, nodes: [{ t: 0, dv: [1e9, 0, 0] }] })
      verdade((await c.next('error', 3_000)).message.includes('plano'), 'devia recusar')
      s.stop()
      const n = await pilha({ veiculo: false, dir: s.dir })
      const d = await new Ponte(n.url).connect()
      await d.until(() => d.last.station, 3_000, 'configuração relida')
      n.stop()
      igual(d.last.station.profile.space.plan.nodes[0].dv, [3130.25, -12.5, 3], 'plano depois de reabrir')
    } finally { s.stop() }
  }],

  ['nave a caminho da geoestacionária: o simulador põe na órbita do perfil', () => com({ preset: 'geo', sim: ['--in-orbit'] }, async (s, c) => {
    c.send({ cmd: 'config_set', patch: { profile: c.last.hello.presets.find((p) => p.id === 'geo').profile, site: SITE } })
    await c.until(() => c.last.orbit?.onboard && c.t.sat?.look, 20_000, 'órbita pelo rádio')
    verdade(c.t.sat.alt_km > 30_000 && c.t.sat.look.el > 30, JSON.stringify(c.t.sat))
  })],

  ['cenário: da rampa à órbita da Lua, com relógio próprio, e depois outro cenário', async () => {
    const s = await pilha({ sim: ['--scenario', 'lua'] })
    try {
      const c = await s.cliente()
      const sim = (x) => c.send({ cmd: 'sim', do: x })
      await c.until(() => c.last.sim?.sim?.mission && c.last.station.site?.lat === -2.3733 && c.last.station.launch.count_s === 60 && c.last.ascent?.climb, 15_000, 'cenário aplicado e subida prevista')
      const m = () => c.last.sim.sim.mission
      verdade(c.last.ascent.climb.ok && c.last.ascent.climb.drops.length === 2 && Math.abs(c.last.ascent.window - m().window) < 1000, 'a ponte e o simulador discordam da hora de lançar')
      verdade(c.t.t < m().window && m().window - c.t.t < 700_000, 'relógio da rampa')
      igual(c.t.kind, 'launcher', 'tipo')
      c.send({ cmd: 'config_set', patch: { launch: { ...c.last.station.launch, count_s: 14 } } })
      await c.until(() => c.last.station.launch.count_s === 14, 3_000, 'contagem curta')
      c.last.station.launch.checklist.forEach((_, index) => c.send({ cmd: 'check', index, done: true }))
      c.last.station.launch.polls.forEach((who) => c.send({ cmd: 'vote', who, go: true }))
      igual((await c.uplink('Arm')).result, 'Ok', 'armar')
      await c.until(() => c.t.armed, 3_000, 'armado')
      c.send({ cmd: 'count_start' })
      await c.until(() => c.events.includes('Liftoff'), 30_000, 'decolagem')
      verdade(Math.abs(c.t.t - m().window) < 60_000, 'decolou fora da janela')
      await c.until(() => c.t.prop.thrust > 0 && c.t.q > 1000, 20_000, 'subindo')
      verdade(c.t.prop.measured && c.t.prop.stages[0].lit === 9 && c.t.prop.stages[1].state === 'ready' && c.t.prop.power > 0.9 && c.t.coast.pe < 0, JSON.stringify([c.t.prop, c.t.coast]))
      sim({ speed: 60 })
      await c.until(() => c.t.prop.stage === 2 && c.t.prop.stages[1].state === 'lit', 30_000, 'segundo estágio')
      verdade(c.t.prop.stages[0].state === 'gone' && c.t.att.pitch < 70, JSON.stringify([c.t.prop, c.t.att]))
      await c.until(() => c.events.includes('Separation') && c.ev.some((e) => e.code === 'Orbit' && e.body === 'earth'), 60_000, 'órbita da Terra')
      igual(c.events.filter((e) => ['Liftoff', 'Burnout', 'StageIgnition', 'Fairing', 'Separation'].includes(e)).sort(), ['Burnout', 'Burnout', 'Fairing', 'Liftoff', 'Separation', 'StageIgnition'], 'subida')
      await c.until(() => c.last.flights.flights.at(-1)?.outcome === 'orbit', 5_000, 'diário')
      await c.until(() => c.last.station.profile.space.plan?.nodes.length > 0, 20_000, 'plano do piloto automático')
      sim({ speed: 0 })
      sim({ pause: true })
      await c.until(() => c.last.sim.sim.paused, 3_000, 'pausa')
      // A telemetria já a caminho quando a pausa chega ainda traz a hora de antes dela.
      await sleep(400)
      const parado = c.t.t
      await sleep(1500)
      verdade(c.t.t === parado && c.t.connected, `o relógio devia parar sem perder o sinal: andou ${c.t.t - parado} ms, ligado ${c.t.connected}`)
      sim({ pause: false })
      const fim = Date.now() + 120_000
      while (!c.ev.some((e) => e.code === 'Orbit' && e.body === 'moon')) {
        verdade(Date.now() < fim && m().status !== 'failed', `não chegou: ${JSON.stringify(m())} ${c.events}`)
        sim('skip')
        await sleep(700)
      }
      verdade(c.ev.some((e) => e.code === 'Influence' && e.body === 'moon') && c.events.filter((e) => e === 'BurnStart').length >= 2, 'queimas e esfera de influência')
      await c.until(() => c.t.sat?.body === 'moon' && c.t.sat.height < 300 && c.last.flights.flights.at(-1).outcome === 'arrived', 20_000, 'em volta da Lua')
      igual(c.last.flights.flights.length, 1, 'um voo só no diário')
      verdade(c.t.t_flight > 3 * 86_400, `T+${c.t.t_flight}`)
      sim({ restart: 'primeiro' })
      await c.until(() => c.last.station.site.lat === -15.875 && c.t.kind === 'rocket' && c.t.state === 'Ground' && !c.t.t_flight, 15_000, 'outro cenário')
      s.veiculo.kill()
      await c.until(() => c.last.sim.sim === null && c.last.station.site === null, 15_000, 'a configuração de verdade devia voltar')
    } finally { s.stop() }
  }],

  ['treino: quem mexe no plano assume a nave', () => com({ preset: 'lua', sim: ['--in-orbit', '--time-scale', '1'] }, async (s, c) => {
    c.send({ cmd: 'config_set', patch: { profile: c.last.hello.presets.find((p) => p.id === 'lua').profile, site: SITE } })
    await c.until(() => c.last.station.profile.kind === 'spacecraft' && c.last.sim?.sim?.mission?.autopilot && c.t.sat?.r, 10_000, 'piloto automático')
    const { r, v } = c.t.sat
    const p = c.last.station.profile
    const nodes = [{ t: c.t.t + 400_000, dv: [100, 0, 0] }]
    c.send({ cmd: 'config_set', patch: { profile: { ...p, space: { ...p.space, plan: { t0: c.t.t, r, v, nodes } } } } })
    await c.until(() => !c.last.sim.sim.mission.autopilot && c.last.sim.sim.mission.next, 5_000, 'comando com a estação')
    c.send({ cmd: 'sim', do: { speed: 60 } })
    await c.until(() => c.events.includes('BurnStart') && c.events.includes('BurnEnd'), 40_000, 'queima')
    await c.until(() => Math.abs(c.t.sat.rel_speed - Math.hypot(...v) - 0.1) < 0.03, 5_000, 'mais 100 m/s')
    c.send({ cmd: 'sim', do: { autopilot: true } })
    await c.until(() => c.last.sim.sim.mission.autopilot, 3_000, 'piloto de volta')
  })],

  ['pilotar: alinha, empurra, para e o piloto automático acopla', () => com({ preset: 'capsula', sim: ['--scenario', 'acoplagem'] }, async (s, c) => {
    await c.until(() => c.t.craft && c.t.dock?.state === 'Free' && c.t.state === 'Nominal', 10_000, 'nave perto do porto')
    igual([c.t.craft.mode, c.last.sim.sim.mission.autopilot, c.last.sim.sim.scenario], ['Manual', false, 'acoplagem'], 'começo')
    verdade(Math.abs(c.t.dock.pos[0] - 180) < 2 && Math.abs(c.t.dock.vel[0]) < 0.05 && c.t.traj.r.length === 3, `de longe e parada: ${JSON.stringify(c.t.dock)}`)
    // Modo que não existe, e empurrão que não cabe no pacote.
    c.send({ cmd: 'point', mode: 'Sideways' })
    c.send({ cmd: 'translate', v: [50, 0, 0] })
    await c.until(() => c.texts.filter((t) => t.startsWith('ERRO')).length === 2, 3_000, 'recusas')
    c.send({ cmd: 'point', mode: 'Dock' })
    await c.until(() => c.t.craft.mode === 'Dock' && c.t.space.point_err < 0.2, 30_000, 'alinhada')
    c.send({ cmd: 'translate', v: [0.3, 0, 0] })
    await c.until(() => Math.abs(c.t.dock.vel[0] - 0.3) < 0.03, 10_000, 'andando para o porto')
    c.send({ cmd: 'translate', v: [0, 0, 0] })
    await c.until(() => Math.hypot(...c.t.dock.vel) < 0.01, 20_000, 'parada de novo')
    c.send({ cmd: 'turn', axis: 1, deg: 5 })
    await c.until(() => { const [a, b] = [c.t.craft.q, c.t.dock.q]; return Math.abs(2 * Math.acos(Math.min(1, Math.abs(a.reduce((x, v, i) => x + v * b[i], 0)))) * 57.29578 - 5) < 0.2 }, 15_000, 'cinco graus fora do porto')
    c.send({ cmd: 'spin', axis: 0, rate: 1 })
    await c.until(() => c.t.craft.mode === 'Manual' && Math.abs(c.t.craft.rate[0] - 1) < 0.05, 10_000, 'rolando')
    c.send({ cmd: 'sim', do: { autopilot: true } })
    c.send({ cmd: 'sim', do: { speed: 20 } })
    await c.until(() => c.t.dock.state === 'Docked' && c.events.includes('Docked'), 60_000, 'acoplada')
    await c.until(() => c.last.sim.sim.mission.status === 'done', 5_000, 'missão cumprida')
    c.send({ cmd: 'uplink', name: 'Undock' })
    await c.until(() => c.events.includes('Undocked') && c.t.dock.pos[0] > 0.5, 20_000, 'solta')
  })],

  ['volta da estação: solta, freia, escudo na frente, paraquedas na área e nota', () => com({ preset: 'capsula', sim: ['--scenario', 'volta'] }, async (s, c) => {
    const m = () => c.last.sim?.sim?.mission
    await c.until(() => m()?.phase === 'docked' && c.t.dock?.state === 'Docked', 15_000, 'presa na estação')
    await c.until(() => c.events.includes('Undocked'), 40_000, 'soltou')
    await c.until(() => m().phase === 'home' && m().zone && m().brake, 60_000, 'área e queima escolhidas')
    const zone = m().zone
    await c.until(() => c.events.includes('Entry'), 60_000, 'atmosfera')
    await c.until(() => c.t.state === 'Entry' && c.t.craft.mode === 'Entry', 3_000, 'escudo para a frente')
    c.send({ cmd: 'sim', do: { speed: 20 } })
    // Cedo demais para o pano.
    igual((await c.uplink('Deploy', 0)).reason, 'BadState', 'paraquedas recusado no alto')
    await c.until(() => c.t.entry?.flux > 50 && c.t.entry.shield > 600, 60_000, 'calor')
    await c.until(() => c.t.entry.g > 2 && c.t.splash, 60_000, 'força G e queda prevista')
    igual(c.t.splash.zone.id, zone, 'área')
    await c.until(() => c.t.state === 'Mains' && c.t.entry.mains === 4, 120_000, 'quatro paraquedas')
    await c.until(() => c.t.state === 'Down' && m().status === 'done' && m().score, 90_000, 'na água')
    const i = Object.fromEntries(m().score.items.map((x) => [x.id, x.value]))
    verdade(m().score.kind === 'splash' && m().score.auto && i.miss_km < 15 && i.max_g < 8, JSON.stringify(m().score))
  })],

  ['missão tripulada: da rampa até acoplar', async () => {
    const s = await pilha({ sim: ['--scenario', 'tripulada'] })
    try {
      const c = await s.cliente(), m = () => c.last.sim.sim.mission
      await c.until(() => c.last.sim?.sim?.mission && c.last.station.profile.space?.capsule && c.last.ascent?.climb && c.last.station.launch.count_s, 15_000, 'cenário aplicado')
      verdade(c.last.ascent.climb.ok, 'subida prevista')
      c.send({ cmd: 'config_set', patch: { launch: { ...c.last.station.launch, count_s: 12, holds: [], checklist: [], polls: [] } } })
      await c.until(() => c.last.station.launch.count_s === 12, 3_000, 'contagem curta')
      igual((await c.uplink('Arm')).result, 'Ok', 'armar')
      await c.until(() => c.t.armed, 3_000, 'armado')
      c.send({ cmd: 'count_start' })
      await c.until(() => c.events.includes('Liftoff'), 30_000, 'decolagem')
      c.send({ cmd: 'sim', do: { speed: 0 } })
      await c.until(() => m().phase === 'chase' && m().station?.r.length === 3, 90_000, 'atrás da estação')
      const fim = Date.now() + 150_000
      while (!c.events.includes('Docked')) {
        verdade(Date.now() < fim && m().status !== 'failed', `não acoplou: ${m().phase} ${c.events}`)
        if (m().phase === 'chase') c.send({ cmd: 'sim', do: 'skip' })
        await sleep(700)
      }
      verdade(c.events.filter((e) => e === 'BurnStart').length >= 2, 'queimas do encontro')
    } finally { s.stop() }
  }],

  ['pouso na Lua: assume, muda a velocidade pedida, para no ar e devolve', () => com({ preset: 'modulo_lunar', sim: ['--scenario', 'pouso_lua'] }, async (s, c) => {
    const m = () => c.last.sim?.sim?.mission, l = () => c.t.lander
    await c.until(() => l() && m()?.phase === 'landing' && m().autopilot, 15_000, 'descendo')
    igual(c.t.craft.mode, 'Land', 'modo de apontar')
    c.send({ cmd: 'sim', do: { speed: 20 } })
    await c.until(() => l().h < 500 && Math.abs(l().v[0]) < 40, 90_000, 'perto do chão')
    c.send({ cmd: 'sim', do: { speed: 4 } })
    c.send({ cmd: 'translate', v: [0, 0, 0] })
    await c.until(() => !m().autopilot && Math.hypot(...l().v) < 0.6, 40_000, 'parada no ar')
    c.send({ cmd: 'translate', v: [0, 2, 0] })
    await c.until(() => Math.abs(l().v[1] - 2) < 0.4 && Math.abs(l().want[1] - 2) < 0.1, 20_000, 'andando para a direita')
    verdade(c.t.prop === undefined || c.t.space, 'nave')
    c.send({ cmd: 'sim', do: { autopilot: true } })
    await c.until(() => l().contact === 'Down' && c.t.state === 'Down' && m().score, 60_000, 'no chão')
    // Quem mexeu no meio não leva a nota do piloto automático como recorde.
    verdade(m().score.kind === 'moon' && m().score.total > 60, JSON.stringify(m().score))
  })],

  ['falhas na acoplagem: sensor torto e propulsor emperrado, contornados pela estação', () => com({ preset: 'capsula', sim: ['--scenario', 'acoplagem'] }, async (s, c) => {
    const m = () => c.last.sim?.sim?.mission, sim = (x) => c.send({ cmd: 'sim', do: x })
    await c.until(() => c.t.dock?.state === 'Free' && m(), 10_000, 'perto do porto')
    c.send({ cmd: 'point', mode: 'Dock' })
    await c.until(() => c.t.space.point_err < 0.2, 30_000, 'alinhada')
    sim({ fails: ['thruster'] })
    await c.until(() => Math.hypot(...c.t.dock.vel) > 0.08, 30_000, 'jato emperrado empurrando')
    c.send({ cmd: 'switch', what: 'thrusters', to: 1 })
    await c.until(() => m().closed === 1, 5_000, 'grupo A fechado')
    c.send({ cmd: 'switch', what: 'thrusters', to: 3 })
    await c.until(() => c.texts.some((t) => t.startsWith('Switch: Invalid')), 3_000, 'grupo que não existe')
    c.send({ cmd: 'switch', what: 'thrusters', to: 2 })
    await c.until(() => m().closed === 2, 5_000, 'grupo B fechado')
    sim({ fails: ['camera', 'sensor'] })
    await c.until(() => m().camera?.on === false, 5_000, 'câmera apagada')
    c.send({ cmd: 'switch', what: 'sensor', to: 1 })
    await c.until(() => m().reserve === true, 5_000, 'sensor reserva')
    sim({ autopilot: true })
    sim({ speed: 20 })
    await c.until(() => c.t.dock.state === 'Docked' && m().score, 60_000, 'acoplada')
    igual([m().score.kind, m().score.items.map((i) => i.id).join()], ['dock', 'off,closing,drift,tilt,hits,minutes,spent'], 'nota')
  })],

  ['rastreador GPS simples (NMEA) aparece no mapa', async () => {
    const { createSocket } = await import('node:dgram')
    const s = await pilha({ veiculo: false })
    const u = createSocket('udp4')
    try {
      const c = await new Ponte(s.url).connect()
      const frase = (b) => `$${b}*${[...b].reduce((a, x) => a ^ x.charCodeAt(0), 0).toString(16).toUpperCase().padStart(2, '0')}\r\n`
      for (let i = 0; i < 5; i++) {
        u.send(frase(`GPGGA,12351${i},0222.398,S,04423.784,W,1,08,0.9,${100 + i * 10}.0,M,0,M,,`), s.radio, '127.0.0.1')
        await sleep(300)
      }
      await c.until(() => c.t.tracker && c.t.connected && Math.abs(c.t.lat + 2.3733) < 1e-3 && Math.abs(c.t.lon + 44.3964) < 1e-3, 3_000, 'posição')
    } finally { u.close(); s.stop() }
  }],

  ['motor: importa .eng e recusa arquivo ruim; configuração sobrevive', async () => {
    const s = await pilha({ veiculo: false })
    try {
      const c = await new Ponte(s.url).connect()
      await c.until(() => c.last.station, 3_000, 'configuração')
      c.send({ cmd: 'motors_import', text: '; inventado\nX200 54 300 0 0.2 0.5 Teste\n0.1 250\n0.9 180\n1.2 0\n' })
      await c.until(() => c.last.station.motors.length === 1, 3_000, 'motor')
      c.send({ cmd: 'motors_import', text: 'isto não é um motor' })
      await c.next('error', 3_000)
      c.send({ cmd: 'config_set', patch: { key: 'x1', site: SITE } })
      await c.until(() => c.last.station.site, 3_000, 'local')
      s.stop()
      const salvo = JSON.parse(readFileSync(join(s.dir, 'estacao.json'), 'utf8'))
      igual([salvo.motors[0].name, salvo.key, salvo.site.elev], ['Teste X200', 'x1', 40], 'arquivo')
      writeFileSync(join(s.dir, 'voos.json'), '{estragado')
      const n = await pilha({ veiculo: false, dir: s.dir })
      const d = await new Ponte(n.url).connect()
      await d.until(() => d.last.station?.motors.length === 1 && d.last.flights, 3_000, 'configuração relida')
      n.stop()
    } finally { s.stop() }
  }],
])
process.exit(falhas ? 1 : 0)
