// Mensagens entre a ponte e a interface (ver docs/protocolo.md).

export interface LatLon { lat: number; lon: number }
export interface Site extends LatLon { elev: number }
export interface Rail { length_m: number; tilt: number; azimuth: number }
export interface WindLayer { alt: number; speed: number; from: number }
export interface Motor { name: string; curve: [number, number][]; propellant_kg: number; total_kg: number }
export interface Chute { diameter_m: number; cd: number }
export interface Stage { dry_kg: number; motor: Motor; diameter_m: number; cd: number; delay_s: number }
export type Kind = 'rocket' | 'probe' | 'spacecraft'

export type Mission = 'earth' | 'geo' | 'moon' | 'mars' | 'venus' | 'station'
export interface Launcher { name: string; stages: { dry_kg: number; prop_kg: number; thrust_n: number; isp_s: number; isp_sl: number; engines?: number }[]; diameter_m: number; cd: number; fairing_kg: number }
export interface Engine { name: string; thrust_n: number; isp_s: number }
export interface SpaceStage { dry_kg: number; prop_kg: number; engine: Engine }
/** Estado (TEME, km e km/s) e queimas em m/s: progrado, normal e radial. */
export interface SavedPlan { t0: number; r: [number, number, number]; v: [number, number, number]; nodes: { t: number; dv: [number, number, number] }[] }
export interface Space {
  name: string; tle1: string; tle2: string
  mission: Mission
  parking: { perigee_km: number; apogee_km: number; inc: number; raan: number; argp: number; epoch_ms: number }
  /** Alturas no destino, km; sem `ap`, só passa. */
  capture: { pe: number; ap: number | null }
  payload_kg: number
  stages: SpaceStage[]
  plan: SavedPlan | null
  /** Quem põe a nave na órbita de partida; sem ele, ela já está lá. */
  launcher: Launcher | null
  /** Cápsula que volta: escudo, sustentação e paraquedas. */
  capsule: { diameter_m: number; cd: number; ld: number; drogue: Chute; main: Chute; mains: number } | null
}

export interface Profile {
  name: string
  kind: Kind
  freq_mhz: number
  rocket: { stages: Stage[]; payload_kg: number; drogue: Chute; main: Chute }
  recovery: { main_alt: number; drogue_alt: number; drogue_delay: number }
  balloon: { payload_kg: number; ascent_rate: number; burst_alt: number; chute: Chute }
  space: Space
}

export interface LaunchConfig {
  ignition: 'pad_box' | 'manual'
  count_s: number
  holds: number[]
  max_wind: number
  max_gust: number
  min_sats: number
  require_log: boolean
  safe_radius: number
  /** A área vale também para a queda sem paraquedas. */
  safe_ballistic: boolean
  checklist: string[]
  polls: string[]
}

export interface StationMsg {
  site: Site | null
  rail: Rail
  profile: Profile
  launch: LaunchConfig
  wind: WindLayer[]
  wind_source: string
  wind_time: number
  motors: Motor[]
  rotator: { on: boolean; addr: string }
  has_key: boolean
}

export type Phase = 'idle' | 'counting' | 'hold' | 'ignition' | 'flight' | 'misfire'
export interface Criterion { id: string; ok: boolean; value: number | null; limit: number | null; from: number }
export interface LaunchMsg {
  phase: Phase
  left: number
  reason: string
  done: boolean[]
  votes: Record<string, boolean>
  criteria: Criterion[]
  safe_in: number
  arming: boolean
}

export interface Look { az: number; el: number; range_km: number; range_rate: number }
export interface SatNow {
  r: [number, number, number]; v: [number, number, number]
  lat: number; lon: number; alt_km: number; speed: number; sunlit: boolean
  /** Astro que manda ali, altura e velocidade em relação a ele, km e km/s. */
  body: 'earth' | 'moon' | 'sun' | 'mars' | 'venus'; height: number; rel_speed: number
  look: Look | null; doppler: number | null; freq_mhz: number; next_aos: number | null; next_los: number | null
}
export interface Pad {
  connected: boolean; key: boolean; armed: boolean; continuity: boolean; siren: boolean; firing: boolean; fired: boolean
  batt: number; wind: number | null; wind_dir: number; gust: number | null; temp: number | null; humidity: number; pressure: number | null
}
export interface SpaceNow {
  soc: number; sunlit: boolean; solar_w: number; load_w: number; rates: [number, number, number]; point_err: number
  wheels: [number, number, number]; stored_kb: number; sent_kb: number; panel_c: number; boots: number; antenna: boolean
}

/** Atitude da nave: quaternions (w, x, y, z) do corpo para o referencial de `traj`; `rate` em °/s no
 *  corpo, em relação ao referencial do modo; `jets`, um bit por propulsor (ver docs/protocolo.md). */
export interface CraftNow {
  t_ms: number; mode: Pointing | null; q: [number, number, number, number]; goal: [number, number, number, number]; rate: [number, number, number]; jets: number
}
export type Pointing = 'Free' | 'Hold' | 'Prograde' | 'Retrograde' | 'Normal' | 'Antinormal' | 'RadialOut' | 'Nadir' | 'Sun' | 'Earth' | 'Burn' | 'Dock' | 'Manual' | 'Entry' | 'Land'
/** O porto visto do anel da nave, nos eixos dele: m e m/s (x: quanto falta; à direita; para baixo). */
export interface DockPort {
  t_ms: number; state: 'Free' | 'Docked' | 'Bounced' | 'Crashed' | null; pos: [number, number, number]; vel: [number, number, number]; q: [number, number, number, number]
}

/** Cápsula na atmosfera: força em g, calor no escudo (kW/m²), face dele (°C) e principais abertos. */
export interface EntryNow { t_ms: number; g: number; flux: number; shield: number; mains: number; fitted: number }
/** Descida com motor. Eixos do lugar (`q`: frente, direita, baixo): quanto falta até o alvo, m, e velocidades, m/s, para a frente, para a direita e para cima. */
export interface LanderNow {
  t_ms: number; contact: 'Flying' | 'Down' | 'Crashed' | null; h: number; x: number; y: number; v: [number, number, number]; want: [number, number, number]
  throttle: number; q: [number, number, number, number]
}
/** Pouso previsto da cápsula: lugar, hora (ms Unix), a maior força no caminho e a que distância da área mais perto (km). */
export interface Splash extends LatLon { t: number; max_g: number; zone: LatLon & { id: string }; miss: number }

export interface Telemetry {
  t: number
  connected: boolean; known: boolean; tracker: boolean
  kind: Kind | 'launcher' | null; state: string | null; stage: number; armed: boolean
  gps: boolean; baro: boolean; imu: boolean; logging: boolean
  low_batt: boolean; lockout: boolean; buzzer: boolean; default_key: boolean; payload_on: boolean
  deploy: { drogue_cmd: boolean; main_cmd: boolean; drogue_ok: boolean; main_ok: boolean; drogue_ready: boolean; main_ready: boolean }
  batt: number; current: number; temp: number; tc_ok: number; tc_bad: number
  max_alt: number; max_v: number; max_g: number; fw: string
  t_ms: number; t_flight: number | null
  lat: number | null; lon: number | null; alt_msl: number; alt: number; vz: number; vn: number; ve: number
  speed: number; mach: number | null; g: number; acc: [number, number, number]; tilt: number; tilt_az: number; roll_rate: number
  pressure: number | null; sats: number; fix: number; pos_at: number | null
  dist: number | null; bearing: number | null; look: { az: number; el: number; range: number } | null
  landing: (LatLon & { eta: number; dist: number | null }) | null
  /** Onde cai se nada abrir. */
  impact: (LatLon & { eta: number; v: number; dist: number | null }) | null
  loss: number; rate: number; received: number; lost: number
  pad: Pad | null
  env: { temp: number | null; humidity: number | null; uv: number | null; radiation: number | null; light: number | null } | null
  space: SpaceNow | null
  craft: CraftNow | null
  dock: DockPort | null
  entry: EntryNow | null
  lander: LanderNow | null
  splash: Splash | null
  sat: SatNow | null
  /** O estado que o lançador ou a nave manda; `speed` é a inercial, km/s. */
  traj: { ms: number; r: [number, number, number]; v: [number, number, number]; thrust: number; prop: number; mass: number; stage: number; speed: number } | null
  prop: Propulsion | null
  att: Attitude | null
  /** Se o motor parar agora: apogeu do foguete (m, s) ou órbita do lançador (km, graus). */
  coast: { apogee?: number; eta?: number; pe?: number; ap?: number | null; inc?: number } | null
  /** Pressão dinâmica, Pa; `max_q_t` em segundos de voo. */
  q: number | null; max_q: number; max_q_t: number | null
  link: { down: string | null; rx_bytes: number; errors: number }
}

/** Motores e propelente por estágio (ver bridge/src/propulsion.rs). */
export interface Propulsion {
  measured: boolean; stage: number; thrust: number; mass: number; twr: number; power: number | null; dv: number | null
  stages: StageNow[]
}
export interface StageNow {
  state: 'ready' | 'lit' | 'empty' | 'off' | 'gone'; prop: number; full: number; thrust: number; max: number
  lit: number | null; engines: number | null; left_s: number | null
}
/** Graus. `path` e `track`: para onde ele vai; `off`: entre o nariz e o caminho. */
export interface Attitude { pitch: number; heading: number; roll_rate: number; path: number | null; track: number | null; off: number | null }

export interface FlightEvent { n: number; t_ms: number; t: number | null; code: string; arg: number; alt: number; vz: number; at: number; body?: SatNow['body'] | null }
/** [s de bordo, lat, lon, altura, velocidade vertical] */
export type TrackPoint = [number, number, number, number, number]

export interface Plan {
  apogee: number; t_apogee: number; max_v: number; max_mach: number; max_q: number; max_g: number
  rail_speed: number; twr: number; flight_s: number; touchdown_v: number; mass: number; impulse: number; motor_class: string
  landing: [number, number]; landing_dist: number; landing_bearing: number
  events: { t: number; code: string; alt: number }[]
  track: { t: number; lat: number; lon: number; alt: number; v: number; g: number }[]
  points: [number, number][]
  center: [number, number]; r50: number; r95: number; max_range: number
  warnings: { id: string; level: 'warn' | 'crit'; value: number; limit: number }[]
  ballistic: Ballistic | null
}
/** Queda sem paraquedas: onde, com que velocidade e a energia do impacto. */
export interface Ballistic {
  impact: [number, number]; dist: number; bearing: number; flight_s: number; v: number; mass: number; energy_kj: number
  points: [number, number][]; center: [number, number]; r95: number; max_range: number
}
/** Voos guardados na memória do veículo. */
export interface OnboardMsg { total: number; used: number; flights: { n: number; bytes: number }[]; download: { n: number; done: number; total: number } | null }

export interface Pass { aos: number; los: number; tca: number; max_el: number; az_aos: number; az_los: number; sunlit: boolean; track: [number, number, number][] }
export interface OrbitMsg { name: string | null; tle: [string, string] | null; onboard: boolean; planned: boolean; passes: Pass[]; ground: [number, number, number][] }

export interface Flight {
  n: number; at: number; vehicle: string; kind: string; max_alt: number; max_v: number; max_g: number; duration_s: number
  predicted_apogee: number | null; landing: [number, number] | null; landing_dist: number | null; outcome: string; log_file: string | null; onboard_file: string | null; notes: string
}

export interface ReplayState { file: string; t: number; duration: number; speed: number; paused: boolean; start_ms: number }
export interface ParamDef { name: string; default: number; min: number; max: number }
export interface Hello { bridge: string; version: string; link: string; replay: boolean; log_file: string | null; presets: { id: string; profile: Profile }[]; motors: Motor[]; engines: Engine[]; launchers: Launcher[]; scenarios: ScenarioInfo[] }

export interface ScenarioInfo { id: string; group: string; preset: string; place: string }
/** O que o simulador conta de si (ver bridge/src/simctl.rs). */
export interface Score { kind: 'dock' | 'splash' | 'moon'; total: number; auto: boolean; items: { id: string; value: number; points: number; max: number }[] }
export interface SimMsg {
  run: number; scenario: string | null; epoch: number; rate: number; speed: number; paused: boolean; fails: string[]; wind: [number, number]
  mission: {
    status: 'pad' | 'climb' | 'cruise' | 'done' | 'failed'; autopilot: boolean; network: boolean; contact: boolean; burning: boolean
    window: number; from: number; next: number | null; dv: number; rev: number; plan: SavedPlan | null
    phase: 'climb' | 'cruise' | 'chase' | 'approach' | 'docked' | 'home' | 'entry' | 'landing' | ''
    /** A estação a alcançar, km e km/s, na hora `epoch`. */
    station: { r: [number, number, number]; v: [number, number, number] } | null
    /** O que a câmera do porto mostra, mesmo com o sensor medindo torto. */
    camera: { on: boolean; pos: [number, number, number] } | null
    closed: number; reserve: boolean; zone: string | null; brake: [number, number] | null; score: Score | null
  } | null
}
/** Subida prevista do lançador; vazia sem lançador. */
export interface AscentMsg {
  window?: number; payload?: number
  climb?: {
    ok: boolean
    /** s, km, km/s inercial, latitude, longitude, g, km/s em relação ao chão */
    points: [number, number, number, number, number, number, number][]; marks: { t: number; code: string; alt: number; v: number }[]; drops: [string, number, number][]
    max_q: number; max_g: number; left_kg: number; left_dv: number; mass: number; thrust_weight: number; pe: number; ap: number; inc: number
  }
}

export type ServerMessage =
  | ({ type: 'hello' } & Hello)
  | ({ type: 'station' } & StationMsg)
  | ({ type: 'telemetry' } & Telemetry)
  | ({ type: 'launch' } & LaunchMsg)
  | { type: 'events'; events: FlightEvent[] }
  | { type: 'event'; event: FlightEvent }
  | { type: 'track_reset' }
  | { type: 'track'; points: TrackPoint[] }
  | { type: 'ack'; cmd: string; result: string; reason: string }
  | { type: 'params'; values: Record<string, number>; defs: ParamDef[] }
  | { type: 'param'; name: string; value: number }
  | { type: 'plan'; plan: Plan | null; error?: string | null }
  | ({ type: 'orbit' } & OrbitMsg)
  | ({ type: 'onboard' } & OnboardMsg)
  | { type: 'flights'; flights: Flight[] }
  | ({ type: 'replay' } & ReplayState)
  | { type: 'sim'; sim: SimMsg | null }
  | ({ type: 'ascent' } & AscentMsg)
  | { type: 'notice'; key: string; names: string[] }
  | { type: 'error'; message: string }

export type Patch = Partial<Pick<StationMsg, 'site' | 'rail' | 'profile' | 'launch' | 'wind' | 'rotator'>> & { key?: string }
