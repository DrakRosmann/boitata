// Nomes legíveis para os identificadores que vêm do veículo e da ponte.

import type { Mission } from '../types'
import type { BodyId } from './astro'
import { t, tk } from './i18n'

const of = (m: Record<string, string>) => (k: string | null | undefined) => (k ? (m[k] ? t(m[k]) : k) : '—')

export const STATE: Record<string, string> = {
  Boot: tk('Ligando'), Ground: tk('No chão'), Armed: tk('Armado'), Boost: tk('Motor aceso'), Coast: tk('Subida livre'), Ballistic: tk('Queda livre'),
  Drogue: tk('No piloto'), Main: tk('No principal'), Landed: tk('Pousado'), Ascent: tk('Subindo'), Descent: tk('Descendo'),
  Detumble: tk('Estabilizando'), Safe: tk('Modo seguro'), Nominal: tk('Nominal'), Science: tk('Ciência'), Downlink: tk('Descarregando dados'),
}
export const EVENT: Record<string, string> = {
  Boot: tk('Computador ligado'), Armed: tk('Veículo armado'), Disarmed: tk('Veículo desarmado'), Liftoff: tk('Decolagem'), Burnout: tk('Fim da queima'),
  Staging: tk('Separação de estágio'), StageIgnition: tk('Ignição do estágio'), Apogee: tk('Apogeu'), DrogueCmd: tk('Comando do piloto'), DrogueOk: tk('Piloto aberto'),
  MainCmd: tk('Comando do principal'), MainOk: tk('Principal aberto'), Landed: tk('Pouso'), Burst: tk('Início da descida'), Cutdown: tk('Linha cortada'),
  ModeChange: tk('Mudança de modo'), LowBattery: tk('Bateria baixa'), BackupTimer: tk('Temporizador de reserva'), ManualDeploy: tk('Abertura à mão'), SafeMode: tk('Entrou em modo seguro'),
  Resumed: tk('Computador reiniciou em voo e continuou'),
}
export const CRITERION: Record<string, string> = {
  link: tk('Telemetria'), sensors: tk('Sensores de bordo'), battery: tk('Bateria de bordo'), gps: tk('Satélites de GPS'), logging: tk('Gravação a bordo'),
  wind: tk('Vento na rampa, m/s'), gust: tk('Rajada, m/s'), area: tk('Dispersão na área de segurança, m'), checklist: tk('Lista de verificação'), poll: tk('Votação'),
  recovery: tk('Paraquedas prontos'), tilt: tk('Inclinação, graus'), armed: tk('Veículo armado'), pad_link: tk('Caixa de ignição'), pad_key: tk('Chave da caixa'),
  pad_continuity: tk('Continuidade do ignitor'), pad_armed: tk('Caixa armada'),
}
export const HOLD: Record<string, string> = {
  manual: tk('pedida pelo operador'), planned: tk('espera programada'), nogo: tk('alguém votou NO-GO'), no_ui: tk('nenhuma estação aberta'), pad_denied: tk('a caixa recusou o comando'),
}
export const WARNING: Record<string, string> = {
  rail_speed: tk('Sai devagar da rampa: {v} m/s (o mínimo recomendado é {l} m/s).'),
  rail_tilt: tk('Rampa inclinada demais: {v}° (máximo {l}°).'),
  twr: tk('Empuxo fraco para o peso: {v} vezes (mínimo recomendado {l}).'),
  surface_wind: tk('Vento forte no chão: {v} m/s (limite usual {l} m/s).'),
  crosswind: tk('O vento na saída da rampa dá {v}° de ângulo de ataque (recomendado até {l}°).'),
  touchdown: tk('Pouso rápido: {v} m/s (recomendado até {l} m/s).'),
  drogue_speed: tk('O piloto abre a {v} m/s (recomendado até {l} m/s).'),
  main_above_apogee: tk('O principal está ajustado para {v} m, acima do apogeu de {l} m.'),
  no_wind: tk('Sem vento informado: a deriva e o pouso previstos não valem.'),
  no_apogee: tk('O voo não chegou ao fim na simulação.'),
}
export const CMD: Record<string, string> = {
  Ping: 'Ping', Arm: tk('Armar'), Disarm: tk('Desarmar'), Deploy: tk('Abrir paraquedas'), ParamSet: tk('Gravar parâmetro'), ParamList: tk('Ler parâmetros'), Buzzer: tk('Apito'),
  Zero: tk('Zerar altitude'), Reboot: tk('Reiniciar'), Cutdown: tk('Cortar a linha'), SetMode: tk('Mudar modo'), Payload: tk('Carga útil'), LogRead: tk('Ler a gravação de bordo'), LogErase: tk('Apagar a gravação de bordo'),
  PadArm: tk('Armar a caixa'), PadDisarm: tk('Desarmar a caixa'), PadFire: tk('Ignição'), PadSiren: tk('Sirene'),
}
export const RESULT: Record<string, string> = { Ok: tk('feito'), Denied: tk('recusado'), Invalid: tk('inválido'), Unknown: tk('comando desconhecido'), Timeout: tk('sem resposta do veículo') }
export const REASON: Record<string, string> = {
  NotOnGround: tk('o veículo não está no chão'), NotArmed: tk('não está armado'), NoSensors: tk('sensores com falha'), Continuity: tk('sem continuidade'), LowBattery: tk('bateria baixa'),
  KeyOff: tk('a chave física está desligada'), BadState: tk('não vale neste momento do voo'), Tilted: tk('inclinado demais'), StillOnGround: tk('ainda está no chão'), WrongVehicle: tk('não existe neste tipo de veículo'),
}
export const PARAM: Record<string, string> = {
  LIFTOFF_G: tk('Aceleração que conta como decolagem, g'), LIFTOFF_ALT: tk('Altitude que conta como decolagem, m'), STAGES: tk('Número de estágios'),
  DROGUE_DLY: tk('Espera entre o apogeu e o piloto, s'), DROGUE_ALT: tk('Só abre o piloto abaixo desta altitude, m (0 = no apogeu)'), MAIN_ALT: tk('Altitude do principal, m'),
  APOGEE_TMR: tk('Reserva: abre o piloto tantos segundos após a decolagem (0 = desligado)'), MACH_LOCK: tk('Ignora o barômetro acima desta velocidade, m/s'),
  PULSE: tk('Duração do pulso de abertura, s'), ARM_TILT: tk('Inclinação máxima para armar, graus'), BATT_LOW: tk('Bateria mínima para armar, V'),
  NAV_HZ: tk('Pacotes de navegação por segundo'), CUT_ALT: tk('Balão: corta a linha nesta altitude, m (0 = só por comando)'), SAFE_SOC: tk('Nave: carga que força o modo seguro, %'),
}
export const PRESET: Record<string, string> = {
  modelo: tk('Modelo pequeno (motor C)'), alta_potencia: tk('Alta potência (K)'), universitario: tk('Foguete universitário de 3 km'), sondagem: tk('Foguete de sondagem, 2 estágios'),
  balao: tk('Sonda em balão, 30 km'), nave: tk('CubeSat em órbita baixa'),
  iniciante: tk('Primeiro foguete (motor C)'), dois_estagios: tk('Alta potência, dois estágios (L e K)'), sondagem_leve: tk('Sondagem leve, 55 km'),
  observacao: tk('Observação da Terra, heliossíncrona'), geo: tk('Satélite geoestacionário'), lua: tk('Sonda em órbita da Lua'), lua_passagem: tk('Passagem pela Lua'),
  marte: tk('Sonda em órbita de Marte'), venus: tk('Sonda em órbita de Vênus'),
}

export const BODY_NAME: Record<BodyId, string> = { earth: t('Terra'), moon: t('Lua'), sun: t('Sol'), mars: t('Marte'), venus: t('Vênus') }
export const MISSION: Record<Mission, string> = { earth: tk('Órbita da Terra'), geo: tk('Geoestacionária'), moon: tk('Lua'), mars: tk('Marte'), venus: tk('Vênus') }

export const stateName = of(STATE)
export const eventName = of(EVENT)
export const criterionName = of(CRITERION)
/** Por que a contagem parou: motivo fixo ou o critério que falhou. */
export const holdReason = (r: string) => (HOLD[r] ? t(HOLD[r]) : CRITERION[r] ? t('critério: {c}', { c: t(CRITERION[r]) }) : r)
export const cmdName = of(CMD)
export const resultName = of(RESULT)
export const reasonName = of(REASON)
export const presetName = of(PRESET)
/** Mensagens da ponte que citam um critério ficam com o nome legível. */
export const bridgeError = (m: string) => m.replace(/critério não atendido: (\w+)/, (_, id: string) => t('critério não atendido: {c}', { c: criterionName(id) }))
/** Classe de evento para a cor da lista. */
export const eventLevel = (c: string) => (c === 'LowBattery' || c === 'Resumed' || c === 'BackupTimer' || c === 'SafeMode' || c === 'ManualDeploy' ? 'warn' : c === 'Landed' || c === 'DrogueOk' || c === 'MainOk' || c === 'Liftoff' ? 'ok' : '')
