//! Mensagens da Boitatá. Inteiros e floats em big-endian, como manda o CCSDS.
//! O formato está descrito em `docs/protocolo.md`.

use crate::frame::MAX_PAYLOAD;
use heapless::Vec;

pub const FW_VERSION: [u8; 3] = [0, 1, 0];

/// APIDs: telemetria do veículo é `TM_VEHICLE | id`, da caixa de ignição `TM_PAD | id`.
pub const TM_VEHICLE: u16 = 0x100;
pub const TM_PAD: u16 = 0x200;
pub const TC_VEHICLE: u16 = 0x010;
pub const TC_PAD: u16 = 0x020;

pub mod id {
    pub const STATUS: u16 = 1;
    pub const NAV: u16 = 2;
    pub const EVENT: u16 = 3;
    pub const ACK: u16 = 4;
    pub const PARAM: u16 = 5;
    pub const ENV: u16 = 6;
    pub const SPACE: u16 = 7;
    pub const ORBIT: u16 = 8;
    pub const PAD: u16 = 9;
    pub const LOG_INFO: u16 = 10;
    pub const LOG_DATA: u16 = 11;
    pub const TRAJECTORY: u16 = 12;
    pub const ATTITUDE: u16 = 13;
    pub const TARGET: u16 = 14;
    pub const ENTRY: u16 = 15;
    pub const LANDER: u16 = 16;
}

macro_rules! code_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $var:ident = $val:expr),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        #[repr(u8)]
        pub enum $name { $($(#[$vm])* $var = $val),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$var),+];
            pub fn from_u8(v: u8) -> Option<$name> {
                Self::ALL.iter().copied().find(|x| *x as u8 == v)
            }
            pub fn name(self) -> &'static str {
                match self { $($name::$var => stringify!($var)),+ }
            }
        }
    };
}

code_enum! {
    Class {
        /// Foguete: do modelismo ao de sondagem.
        Rocket = 1,
        /// Sonda atmosférica: balão, CanSat.
        Probe = 2,
        /// Nave em órbita: CubeSat, satélite, cápsula.
        Spacecraft = 3,
        /// Lançador com uma nave em cima: na rampa e na subida conta os estágios; depois da separação,
        /// vale como nave.
        Launcher = 4,
    }
}

code_enum! {
    /// Fase do voo (foguete e sonda) ou modo (nave).
    State {
        Boot = 0,
        /// No chão, desarmado.
        Ground = 1,
        /// Armado na rampa, esperando a decolagem.
        Armed = 2,
        /// Motor queimando.
        Boost = 3,
        /// Subindo sem motor.
        Coast = 4,
        /// Passou do apogeu, acima da altitude do paraquedas piloto.
        Ballistic = 5,
        /// Descendo no piloto.
        Drogue = 6,
        /// Descendo no principal.
        Main = 7,
        Landed = 8,
        /// Balão subindo.
        Ascent = 10,
        /// Sonda descendo.
        Descent = 11,
        /// Nave parando o giro depois da separação.
        Detumble = 20,
        Safe = 21,
        Nominal = 22,
        Science = 23,
        Downlink = 24,
        /// Cápsula atravessando a atmosfera.
        Entry = 25,
        /// Cápsula nos paraquedas de frenagem, e depois nos principais.
        Drogues = 26,
        Mains = 27,
        /// Nave pousada, na água ou noutro astro.
        Down = 28,
    }
}

code_enum! {
    EventCode {
        Boot = 1,
        Armed = 2,
        Disarmed = 3,
        Liftoff = 4,
        Burnout = 5,
        Staging = 6,
        StageIgnition = 7,
        Apogee = 8,
        DrogueCmd = 9,
        DrogueOk = 10,
        MainCmd = 11,
        MainOk = 12,
        Landed = 13,
        Burst = 14,
        Cutdown = 15,
        ModeChange = 16,
        LowBattery = 17,
        /// O temporizador de reserva abriu o paraquedas, não o estimador.
        BackupTimer = 18,
        ManualDeploy = 19,
        SafeMode = 20,
        /// Reiniciou em voo e continuou de onde estava (arg: fase retomada).
        Resumed = 21,
        /// Largou a coifa.
        Fairing = 22,
        /// A nave se soltou do último estágio do lançador.
        Separation = 23,
        /// Motor da nave ligado e desligado (arg: estágio da nave).
        BurnStart = 24,
        BurnEnd = 25,
        /// Prendeu no porto, soltou dele, ou encostou fora dos limites.
        Docked = 26,
        Undocked = 27,
        HardContact = 28,
        /// A cápsula chegou ao alto da atmosfera.
        Entry = 29,
    }
}

code_enum! {
    Cmd {
        Ping = 1,
        Arm = 2,
        Disarm = 3,
        /// Abre um paraquedas à mão (arg: 0 piloto, 1 principal).
        Deploy = 4,
        ParamSet = 5,
        ParamList = 6,
        Buzzer = 7,
        /// Zera a altitude e refaz o alinhamento, no chão.
        Zero = 8,
        Reboot = 9,
        /// Corta a linha do balão.
        Cutdown = 10,
        SetMode = 11,
        Payload = 12,
        /// Pede blocos da gravação de bordo (args: primeiro u16, quantos u8).
        LogRead = 13,
        /// Apaga a gravação de bordo.
        LogErase = 14,
        /// Nave: para onde apontar (arg: `Pointing`).
        Point = 15,
        /// Nave: gira o alvo num eixo do corpo (args: eixo u8, 0,01° i16).
        Turn = 16,
        /// Nave: muda a velocidade de giro num eixo do corpo (args: eixo u8, 0,001°/s i16).
        Spin = 17,
        /// Nave: empurra com os propulsores pequenos (args: x, y, z do corpo em mm/s, i16).
        Translate = 18,
        /// Nave: acende o motor principal para o lado do nariz (arg: m/s, f32).
        Burn = 19,
        /// Nave: apaga tudo o que estiver empurrando.
        EngineCut = 20,
        /// Nave: solta do porto.
        Undock = 21,
        /// Nave: isola propulsores ou troca de sensor (args: `Equipment`, posição u8).
        Switch = 22,
        PadArm = 32,
        PadDisarm = 33,
        PadFire = 34,
        PadSiren = 35,
    }
}

code_enum! {
    /// Para onde a nave aponta o nariz (eixo x). O eixo z fica para baixo, na direção do astro.
    Pointing {
        /// Ninguém segura: continua girando como está.
        Free = 0,
        /// Parada em relação às estrelas.
        Hold = 1,
        Prograde = 2,
        Retrograde = 3,
        Normal = 4,
        Antinormal = 5,
        RadialOut = 6,
        Nadir = 7,
        Sun = 8,
        Earth = 9,
        /// Direção da próxima queima.
        Burn = 10,
        /// Alinhada com o porto da estação.
        Dock = 11,
        /// Parada, ou girando como mandaram, em relação ao horizonte local (LVLH).
        Manual = 12,
        /// Escudo térmico para a frente, na reentrada; girar no eixo x inclina a sustentação.
        Entry = 13,
        /// Pouso com motor: o computador inclina a nave para dar a velocidade pedida.
        Land = 14,
    }
}

code_enum! {
    /// O que o `Switch` muda.
    Equipment {
        /// Grupos de propulsores: 0 os dois abertos, 1 fecha o A, 2 fecha o B.
        Thrusters = 0,
        /// Sensor de aproximação: 0 o principal, 1 o reserva.
        Sensor = 1,
    }
}

/// Posições que cada `Equipment` tem.
impl Equipment {
    pub fn positions(self) -> u8 {
        match self {
            Equipment::Thrusters => 3,
            Equipment::Sensor => 2,
        }
    }
}

code_enum! {
    AckResult {
        Ok = 0,
        Denied = 1,
        Invalid = 2,
        Unknown = 3,
    }
}

code_enum! {
    /// Por que um comando foi negado.
    Reason {
        None = 0,
        NotOnGround = 1,
        NotArmed = 2,
        NoSensors = 3,
        Continuity = 4,
        LowBattery = 5,
        KeyOff = 6,
        BadState = 7,
        Tilted = 8,
        StillOnGround = 9,
        WrongVehicle = 10,
    }
}

pub mod flag {
    pub const ARMED: u16 = 1;
    pub const GPS: u16 = 1 << 1;
    pub const BARO: u16 = 1 << 2;
    pub const IMU: u16 = 1 << 3;
    pub const LOG: u16 = 1 << 4;
    pub const LOW_BATT: u16 = 1 << 5;
    /// Barômetro ignorado (transônico).
    pub const LOCKOUT: u16 = 1 << 6;
    pub const BUZZER: u16 = 1 << 7;
    /// Ainda com a chave de comando de fábrica.
    pub const DEFAULT_KEY: u16 = 1 << 8;
    pub const PAYLOAD: u16 = 1 << 9;

    // Caixa de ignição
    pub const PAD_KEY: u16 = 1;
    pub const PAD_ARMED: u16 = 1 << 1;
    pub const PAD_CONT: u16 = 1 << 2;
    pub const PAD_SIREN: u16 = 1 << 3;
    pub const PAD_FIRING: u16 = 1 << 4;
    pub const PAD_FIRED: u16 = 1 << 5;
}

/// Bits de `Status::deploy`.
pub mod deploy {
    pub const DROGUE_CMD: u8 = 1;
    pub const MAIN_CMD: u8 = 1 << 1;
    pub const DROGUE_OK: u8 = 1 << 2;
    pub const MAIN_OK: u8 = 1 << 3;
    /// Circuito ou trava do piloto pronto (continuidade).
    pub const DROGUE_READY: u8 = 1 << 4;
    pub const MAIN_READY: u8 = 1 << 5;
}

pub type Buf = Vec<u8, MAX_PAYLOAD>;

/// Escrita em sequência; o tamanho das mensagens é fixo e cabe em `MAX_PAYLOAD`.
#[derive(Default)]
struct W(Buf);
/// Leitura em sequência; `None` no fim prematuro.
struct R<'a>(&'a [u8]);

macro_rules! prim {
    ($($t:ident),+) => {
        impl W { $(fn $t(mut self, v: $t) -> Self { let _ = self.0.extend_from_slice(&v.to_be_bytes()); self })+ }
        impl R<'_> { $(fn $t(&mut self) -> Option<$t> {
            const N: usize = core::mem::size_of::<$t>();
            if self.0.len() < N { return None; }
            let (a, b) = self.0.split_at(N);
            self.0 = b;
            Some($t::from_be_bytes(a.try_into().ok()?))
        })+ }
    };
}
prim!(u8, i8, u16, i16, u32, i32, u64, f32, f64);

/// Escala para inteiro com saturação (o `as` do Rust satura e leva NaN a 0).
fn si16(v: f32, k: f32) -> i16 {
    libm::roundf(v * k) as i16
}

macro_rules! message {
    ($(#[$m:meta])* $name:ident { $($f:ident : $t:ident),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Default)]
        pub struct $name { $(pub $f: $t),+ }
        impl $name {
            pub fn encode(&self) -> Buf {
                W::default()$(.$t(self.$f))+.0
            }
            /// Aceita bytes a mais no fim: versões novas podem acrescentar campos.
            pub fn decode(b: &[u8]) -> Option<$name> {
                let mut r = R(b);
                Some($name { $($f: r.$t()?),+ })
            }
        }
    };
}

message! {
    /// Saúde do computador de bordo, 1 Hz.
    Status {
        t_ms: u32, class: u8, state: u8, stage: u8, flags: u16,
        batt_mv: u16, batt_ma: i16, temp_c: i8, rssi: i8,
        tc_ok: u16, tc_bad: u16, deploy: u8,
        max_alt: f32, max_vel: f32, max_acc: f32,
        params_crc: u16, session: u32, fw_major: u8, fw_minor: u8, fw_patch: u8,
    }
}

message! {
    /// Navegação, `NAV_HZ` vezes por segundo. Escalas: posição 1e-7 grau;
    /// aceleração 0,1 m/s²; ângulos e taxa 0,1°.
    NavRaw {
        t_ms: u32, lat: i32, lon: i32, alt_msl: f32, alt: f32, vz: f32,
        vn: f32, ve: f32, ax: i16, ay: i16, az: i16, tilt: i16, tilt_az: i16, roll_rate: i16,
        pressure: f32, sats: u8, fix: u8,
    }
}

/// Navegação em unidades de engenharia.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Nav {
    pub t_ms: u32,
    pub lat: f64,
    pub lon: f64,
    /// Altitude do GPS acima do nível do mar, m.
    pub alt_msl: f32,
    /// Altitude estimada acima da rampa, m.
    pub alt: f32,
    /// Velocidade vertical estimada, m/s.
    pub vz: f32,
    pub vn: f32,
    pub ve: f32,
    /// Aceleração no corpo (x para o nariz), m/s².
    pub acc: [f32; 3],
    /// Ângulo do nariz com a vertical e para onde ele tomba, graus.
    pub tilt: f32,
    pub tilt_az: f32,
    pub roll_rate: f32,
    pub pressure: f32,
    pub sats: u8,
    /// 0 sem posição, 2 = 2D, 3 = 3D.
    pub fix: u8,
}

impl Nav {
    pub fn encode(&self) -> Buf {
        NavRaw {
            t_ms: self.t_ms,
            lat: libm::round(self.lat * 1e7) as i32,
            lon: libm::round(self.lon * 1e7) as i32,
            alt_msl: self.alt_msl,
            alt: self.alt,
            vz: self.vz,
            vn: self.vn,
            ve: self.ve,
            ax: si16(self.acc[0], 10.0),
            ay: si16(self.acc[1], 10.0),
            az: si16(self.acc[2], 10.0),
            tilt: si16(self.tilt, 10.0),
            tilt_az: si16(self.tilt_az, 10.0),
            roll_rate: si16(self.roll_rate, 10.0),
            pressure: self.pressure,
            sats: self.sats,
            fix: self.fix,
        }
        .encode()
    }
    pub fn decode(b: &[u8]) -> Option<Nav> {
        let r = NavRaw::decode(b)?;
        Some(Nav {
            t_ms: r.t_ms,
            lat: r.lat as f64 * 1e-7,
            lon: r.lon as f64 * 1e-7,
            alt_msl: r.alt_msl,
            alt: r.alt,
            vz: r.vz,
            vn: r.vn,
            ve: r.ve,
            acc: [r.ax as f32 / 10.0, r.ay as f32 / 10.0, r.az as f32 / 10.0],
            tilt: r.tilt as f32 / 10.0,
            tilt_az: r.tilt_az as f32 / 10.0,
            roll_rate: r.roll_rate as f32 / 10.0,
            pressure: r.pressure,
            sats: r.sats,
            fix: r.fix,
        })
    }
}

message! {
    /// Evento de voo. Vai repetido algumas vezes; `n` deixa o solo descartar as cópias.
    Event { t_ms: u32, n: u8, code: u8, arg: u8, alt: f32, vz: f32 }
}

message! {
    Ack { counter: u32, cmd: u8, result: u8, reason: u8 }
}

/// Um parâmetro, com o nome: a estação não depende da versão do firmware.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub index: u8,
    pub count: u8,
    pub value: f32,
    pub name: heapless::String<12>,
}

impl Param {
    pub fn encode(&self) -> Buf {
        let mut w = W::default().u8(self.index).u8(self.count).f32(self.value);
        let _ = w.0.extend_from_slice(self.name.as_bytes());
        w.0
    }
    pub fn decode(b: &[u8]) -> Option<Param> {
        let mut r = R(b);
        let (index, count, value) = (r.u8()?, r.u8()?, r.f32()?);
        let name = core::str::from_utf8(r.0).ok()?.try_into().ok()?;
        Some(Param { index, count, value, name })
    }
}

message! {
    /// Carga útil e ambiente, 1 Hz (sonda atmosférica; opcional no foguete). NaN = sem sensor.
    Env { t_ms: u32, temp_c: f32, humidity: f32, uv: f32, radiation: f32, light: f32 }
}

message! {
    /// Subsistemas da nave, 1 Hz. Taxas em 0,01°/s, erro de apontamento em 0,01°.
    Space {
        t_ms: u32, soc: u8, sunlit: u8, solar_mw: u16, load_mw: u16,
        rate_x: i16, rate_y: i16, rate_z: i16, point_err: u16,
        wheel_x: i16, wheel_y: i16, wheel_z: i16,
        stored_kb: u32, sent_kb: u32, panel_c: i8, boots: u16, antenna: u8,
    }
}

message! {
    /// Onde está e para onde vai, no referencial equatorial centrado na Terra (TEME): km e km/s.
    /// Vale em qualquer trajetória, também na subida e longe da Terra, onde elementos não servem.
    /// `thrust_n` é o empuxo de agora; `prop_kg`, o propelente que sobra no estágio do lançador ou,
    /// depois de solta, na nave; `engines`, quantos motores estão acesos (`ENGINES_UNKNOWN` = não se sabe).
    Trajectory {
        epoch_ms: u64, x: f64, y: f64, z: f64, vx: f64, vy: f64, vz: f64, thrust_n: f32, prop_kg: f32, mass_kg: f32, stage: u8, engines: u8,
    }
}

pub const ENGINES_UNKNOWN: u8 = 0xFF;

impl Trajectory {
    /// Aceita também as gravações de antes de `engines` existir.
    pub fn read(b: &[u8]) -> Option<Trajectory> {
        Self::decode(b).or_else(|| {
            let mut old = Buf::from_slice(b).ok()?;
            old.push(ENGINES_UNKNOWN).ok()?;
            Self::decode(&old)
        })
    }
}

/// Escala dos quaternions nas mensagens.
pub const Q: f32 = 32_767.0;

message! {
    /// Atitude da nave, 5 Hz. Quaternions (w, x, y, z; escala `Q`) que levam do corpo ao referencial
    /// do `Trajectory`: `q` é a de agora e `g`, a pedida. `rate` é o giro em relação ao referencial
    /// do modo, em 0,001°/s no corpo. `jets`: propulsores acesos, dois bits por eixo (+ e −), primeiro
    /// os de girar em x, y, z e depois os de empurrar.
    Attitude {
        t_ms: u32, mode: u8, qw: i16, qx: i16, qy: i16, qz: i16, gw: i16, gx: i16, gy: i16, gz: i16,
        rate_x: i16, rate_y: i16, rate_z: i16, jets: u16,
    }
}

message! {
    /// O porto onde a nave vai acoplar, 5 Hz, visto do anel dela: metros e m/s nos eixos do porto
    /// (x para dentro dele, y à direita, z para baixo). `x` positivo = ainda falta; `vx` positivo =
    /// chegando. `p`: atitude da nave acoplada, como em `Attitude`.
    Target {
        t_ms: u32, state: u8, x: f32, y: f32, z: f32, vx: f32, vy: f32, vz: f32, pw: i16, px: i16, py: i16, pz: i16,
    }
}

code_enum! {
    /// `Target::state`.
    Docking {
        Free = 0,
        Docked = 1,
        /// Encostou fora dos limites e voltou.
        Bounced = 2,
        Crashed = 3,
    }
}

message! {
    /// Reentrada, 5 Hz: força sentida (m/s²), calor no escudo (kW/m²), temperatura dele, e quantos
    /// paraquedas principais estão abertos, de quantos.
    Entry { t_ms: u32, acc: f32, flux: f32, shield_c: i16, mains: u8, fitted: u8 }
}

message! {
    /// Pouso com motor, 5 Hz. Eixos do lugar do pouso, fixos: x para a frente, y à direita, z para
    /// cima. `h`: altura do trem de pouso sobre o chão, pelo radar; `x` e `y`: quanto falta até o alvo;
    /// `v` e `w`: velocidade medida e pedida, m/s; `throttle`, %. `p`: quaternion que leva desses eixos
    /// (frente, direita, baixo) ao referencial do `Trajectory`.
    Lander {
        t_ms: u32, contact: u8, h: f32, x: f32, y: f32, vx: f32, vy: f32, vz: f32, wx: f32, wy: f32, wz: f32,
        throttle: u8, pw: i16, px: i16, py: i16, pz: i16,
    }
}

code_enum! {
    /// `Lander::contact`.
    Contact {
        Flying = 0,
        Down = 1,
        /// Tombou ou se desfez.
        Crashed = 2,
    }
}

message! {
    /// Elementos médios (TEME, para o SGP4) da órbita da nave, a cada 10 s.
    Orbit {
        epoch_ms: u64, mean_motion: f64, ecc: f32, inc: f32, raan: f32, argp: f32, mean_anomaly: f32, bstar: f32,
    }
}

message! {
    /// Caixa de ignição e estação meteorológica da rampa, 2 Hz.
    PadStatus {
        t_ms: u32, flags: u16, batt_mv: u16, wind: f32, wind_dir: u16, gust: f32,
        temp_c: f32, humidity: u8, pressure: f32, fired_ms: u32, session: u32,
    }
}

/// Um voo na memória de bordo, em blocos de `log::BLOCK` bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct LogFlight {
    pub n: u16,
    pub first: u16,
    pub blocks: u16,
}
pub const MAX_LOG_FLIGHTS: usize = 16;

/// O que há na memória de bordo.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LogInfo {
    pub total: u16,
    pub used: u16,
    /// Gravando agora.
    pub active: bool,
    pub flights: Vec<LogFlight, MAX_LOG_FLIGHTS>,
}

impl LogInfo {
    pub fn encode(&self) -> Buf {
        let mut w = W::default().u16(self.total).u16(self.used).u8(self.active as u8);
        for f in &self.flights {
            w = w.u16(f.n).u16(f.first).u16(f.blocks);
        }
        w.0
    }
    pub fn decode(b: &[u8]) -> Option<LogInfo> {
        let mut r = R(b);
        let mut i = LogInfo { total: r.u16()?, used: r.u16()?, active: r.u8()? != 0, flights: Vec::new() };
        while let (Some(n), Some(first), Some(blocks)) = (r.u16(), r.u16(), r.u16()) {
            i.flights.push(LogFlight { n, first, blocks }).ok()?;
        }
        Some(i)
    }
}

// ---------- telecomando ----------

/// Telecomando: `cmd u8, contador u32, args…, assinatura 8 bytes`.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub cmd: u8,
    pub counter: u32,
    pub args: Vec<u8, 16>,
}

impl Command {
    pub fn encode(&self, key: &crate::auth::Key, apid: u16, session: u32) -> Buf {
        let mut w = W::default().u8(self.cmd).u32(self.counter).0;
        let _ = w.extend_from_slice(&self.args);
        let mac = crate::auth::sign(key, apid, session, &w);
        let _ = w.extend_from_slice(&mac);
        w
    }
    /// Separa o comando da parte assinada e da assinatura; quem confere é o `Guard`.
    pub fn decode(b: &[u8]) -> Option<(Command, &[u8], &[u8])> {
        if b.len() < 5 + crate::auth::MAC_LEN {
            return None;
        }
        let (signed, mac) = b.split_at(b.len() - crate::auth::MAC_LEN);
        let mut r = R(signed);
        Some((Command { cmd: r.u8()?, counter: r.u32()?, args: Vec::from_slice(r.0).ok()? }, signed, mac))
    }
    pub fn arg_u8(&self) -> Option<u8> {
        self.args.first().copied()
    }
    /// Argumentos do `LogRead`: primeiro bloco e quantos.
    pub fn arg_blocks(&self) -> Option<(u16, u8)> {
        let mut r = R(&self.args);
        Some((r.u16()?, r.u8()?))
    }
    /// Argumentos do `ParamSet`: índice e valor.
    pub fn arg_param(&self) -> Option<(u8, f32)> {
        let mut r = R(&self.args);
        Some((r.u8()?, r.f32()?))
    }
    /// Argumentos do `Turn` e do `Spin`: eixo (0 a 2) e quanto.
    pub fn arg_axis(&self) -> Option<(u8, i16)> {
        let mut r = R(&self.args);
        Some((r.u8().filter(|a| *a < 3)?, r.i16()?))
    }
    /// Argumentos do `Switch`.
    pub fn arg_switch(&self) -> Option<(Equipment, u8)> {
        let mut r = R(&self.args);
        let e = Equipment::from_u8(r.u8()?)?;
        Some((e, r.u8().filter(|v| *v < e.positions())?))
    }
    /// Argumentos do `Translate`.
    pub fn arg_vec(&self) -> Option<[i16; 3]> {
        let mut r = R(&self.args);
        Some([r.i16()?, r.i16()?, r.i16()?])
    }
    /// Argumento do `Burn`.
    pub fn arg_f32(&self) -> Option<f32> {
        R(&self.args).f32().filter(|v| v.is_finite())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_ida_e_volta() {
        let n = Nav {
            t_ms: 123456, lat: -2.3733311, lon: -44.3964222, alt_msl: 1234.5, alt: 1190.25, vz: -12.5, vn: 3.0, ve: -4.0,
            acc: [98.1, -0.4, 0.3], tilt: 4.2, tilt_az: 271.0, roll_rate: -720.5, pressure: 87000.0, sats: 11, fix: 3,
        };
        let d = Nav::decode(&n.encode()).unwrap();
        assert!((d.lat - n.lat).abs() < 1e-7 && (d.lon - n.lon).abs() < 1e-7);
        assert_eq!((d.acc[0], d.tilt, d.roll_rate, d.sats), (98.1, 4.2, -720.5, 11));
    }

    #[test]
    fn satura_em_vez_de_dar_a_volta() {
        let n = Nav { acc: [9000.0, -9000.0, f32::NAN], ..Default::default() };
        let d = Nav::decode(&n.encode()).unwrap();
        assert_eq!(d.acc, [3276.7, -3276.8, 0.0]);
    }

    #[test]
    fn campos_a_mais_no_fim() {
        let e = Event { t_ms: 1, n: 2, code: 8, arg: 0, alt: 300.0, vz: 0.0 };
        let mut b = e.encode();
        b.push(99).unwrap();
        assert_eq!(Event::decode(&b), Some(e));
        assert_eq!(Event::decode(&b[..5]), None);
    }

    #[test]
    fn comando_assinado() {
        let key = crate::auth::key_from_phrase("k");
        let c = Command { cmd: Cmd::Deploy as u8, counter: 77, args: Vec::from_slice(&[1]).unwrap() };
        let b = c.encode(&key, TC_VEHICLE, 3);
        let (d, signed, mac) = Command::decode(&b).unwrap();
        assert_eq!(d, c);
        assert!(crate::auth::verify(&key, TC_VEHICLE, 3, signed, mac));
        assert!(!crate::auth::verify(&key, TC_PAD, 3, signed, mac));
    }
}

#[cfg(test)]
mod reference {
    //! Os quadros de exemplo de `docs/protocolo.md`: quem escreve outro firmware se guia por eles.
    use super::*;
    use crate::{auth, frame::Packet};

    fn hex(b: &[u8]) -> std::string::String {
        b.iter().map(|x| std::format!("{x:02x}")).collect::<std::vec::Vec<_>>().join(" ")
    }

    #[test]
    fn quadros_do_documento() {
        let doc = include_str!("../../../docs/protocolo.md");
        let ev = Event { t_ms: 18_250, n: 5, code: EventCode::Apogee as u8, arg: 1, alt: 1680.5, vz: -0.25 };
        let tm = Packet::new(false, TM_VEHICLE | id::EVENT, 42, &ev.encode()).unwrap().to_frame();
        let cmd = Command { cmd: Cmd::Arm as u8, counter: 7, args: Vec::new() };
        let tc = Packet::new(true, TC_VEHICLE, 7, &cmd.encode(&auth::key_from_phrase("boitata"), TC_VEHICLE, 0x1234_5678)).unwrap().to_frame();
        for (what, f) in [("armar", tc), ("evento", tm)] {
            assert!(doc.contains(&hex(&f)), "{what}: {}", hex(&f));
        }
    }
}
