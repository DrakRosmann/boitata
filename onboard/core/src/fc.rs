//! Computador de voo: recebe os sensores, decide a fase e quando abrir os paraquedas,
//! responde aos comandos e gera a telemetria.
//!
//! Não há guiamento: a Boitatá só observa a trajetória e cuida da recuperação. Numa nave, confere os
//! pedidos de atitude e de empurrão e os entrega a quem controla a atitude (`Outputs::guide`).

use crate::auth::{Guard, Key, Verdict, DEFAULT_KEY};
use crate::estimator::{pressure_altitude, Estimator, Meas};
use crate::frame::Packet;
use crate::msg::{self, deploy, flag, id, Ack, AckResult, Attitude, Class, Cmd, Command, Contact, Docking, Entry, Env, Equipment, Event, EventCode, Lander, Nav, Orbit, Param, Pointing, Reason, Space, State, Status, Target, Trajectory};
use crate::params::{self, Params};
use crate::resume::{self, Snapshot};
use crate::G0;
use heapless::{Deque, Vec};
use libm::fabsf;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gps {
    pub lat: f64,
    pub lon: f64,
    pub alt_msl: f32,
    pub vn: f32,
    pub ve: f32,
    /// Velocidade vertical, para cima.
    pub vu: f32,
    pub sats: u8,
    pub fix: u8,
}

/// Sensores de um passo. `None` = sensor ausente ou com defeito.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sensors {
    pub t_ms: u32,
    /// Força específica no corpo, m/s² (parado em pé: +g em x).
    pub acc: Option<[f32; 3]>,
    /// Giro no corpo, rad/s.
    pub gyro: Option<[f32; 3]>,
    pub pressure: Option<f32>,
    pub temp_c: f32,
    /// Só quando chega posição nova.
    pub gps: Option<Gps>,
    pub batt_v: f32,
    pub batt_a: f32,
    /// Circuito de abertura pronto (piloto, principal).
    pub ready: [bool; 2],
    /// Chave que confirma a abertura.
    pub opened: [bool; 2],
    pub logging: bool,
    pub env: Option<Env>,
    /// Só naves.
    pub space: Option<Space>,
    pub orbit: Option<Orbit>,
    pub trajectory: Option<Trajectory>,
    /// Do controle de atitude; sem ele, a nave recusa os pedidos de apontar e empurrar.
    pub attitude: Option<Attitude>,
    /// Do sensor de aproximação, com um porto à vista.
    pub target: Option<Target>,
    /// Do escudo térmico, na reentrada.
    pub entry: Option<Entry>,
    /// Do radar de pouso.
    pub lander: Option<Lander>,
    /// Chaves do lançador: coifa largada, nave solta.
    pub fairing: bool,
    pub separated: bool,
}

/// O que a estação pediu ao controle de atitude da nave. Ângulos em graus, nos eixos do corpo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Guide {
    Point(Pointing),
    Turn { axis: usize, deg: f32 },
    Spin { axis: usize, deg_s: f32 },
    /// m/s.
    Translate([f32; 3]),
    Burn(f32),
    Cut,
    Undock,
    Switch(Equipment, u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outputs {
    /// Abrir piloto / principal (na sonda, a saída 0 corta a linha do balão).
    pub deploy: [bool; 2],
    pub buzzer: bool,
    pub payload: bool,
    /// Modo pedido à nave.
    pub mode: Option<State>,
    pub guide: Option<Guide>,
    pub reboot: bool,
}

pub type TxQueue = Deque<Packet, 32>;

pub struct FlightComputer {
    pub class: Class,
    pub state: State,
    pub stage: u8,
    pub params: Params,
    guard: Guard,
    est: Estimator,
    s: Sensors,
    gps: Option<Gps>,
    gps_at: u32,
    t_liftoff: u32,
    t_state: u32,
    t_apogee: Option<u32>,
    /// Há quantos ms a condição que leva à próxima fase está valendo.
    hold_ms: u32,
    hold2_ms: u32,
    pulse: [Option<u32>; 2],
    commanded: [bool; 2],
    confirmed: [bool; 2],
    pub max_alt: f32,
    max_vel: f32,
    max_acc: f32,
    land_ref: (u32, f32),
    buzzer: bool,
    payload: bool,
    low_batt: bool,
    lockout: bool,
    last_ack: Option<Ack>,
    tc_ok: u16,
    tc_bad: u16,
    event_n: u8,
    /// Eventos ainda a repetir: (evento, vezes que faltam, quando).
    pending: Vec<(Event, u8, u32), 8>,
    param_next: Option<u8>,
    seq: u16,
    next_nav: u32,
    next_status: u32,
    next_env: u32,
    next_orbit: u32,
    next_param: u32,
    next_traj: u32,
    next_att: u32,
    next_entry: u32,
    docking: u8,
    contact: u8,
    /// Estágio da nave no passo anterior.
    craft_stage: u8,
    fairing: bool,
    burning: bool,
    out: Outputs,
    guide: Option<Guide>,
    started: bool,
    /// Somado ao relógio da placa: um voo retomado continua no tempo em que estava.
    clock: u32,
    waking: Option<Waking>,
    /// Quantas vezes este voo já foi retomado.
    pub resumes: u8,
    log_seq: u16,
    next_log: [u32; 3],
    /// O que vai para a gravação de bordo: quem chama esvazia a cada passo.
    pub journal: Deque<Packet, 8>,
    /// Pedido sobre a gravação de bordo, para quem cuida da memória.
    pub log_cmd: Option<LogCmd>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LogCmd {
    Read { first: u16, count: u8 },
    Erase,
}

/// Ligou com uma foto de voo na memória e ainda não sabe se ela vale.
#[derive(Clone, Copy)]
struct Waking {
    snap: Snapshot,
    warm: bool,
    since: u32,
    /// Primeira leitura da janela: instante e altura.
    from: Option<(u32, f32)>,
}

/// Cada evento é transmitido este número de vezes: pode ser a única notícia do apogeu.
const EVENT_REPEAT: u8 = 4;

impl FlightComputer {
    pub fn new(class: Class, key: Key, session: u32) -> Self {
        FlightComputer {
            class,
            state: State::Boot,
            stage: 1,
            params: Params::default(),
            guard: Guard::new(key, session),
            est: Estimator::new(),
            s: Sensors::default(),
            gps: None,
            gps_at: 0,
            t_liftoff: 0,
            t_state: 0,
            t_apogee: None,
            hold_ms: 0,
            hold2_ms: 0,
            pulse: [None; 2],
            commanded: [false; 2],
            confirmed: [false; 2],
            max_alt: 0.0,
            max_vel: 0.0,
            max_acc: 0.0,
            land_ref: (0, 0.0),
            buzzer: false,
            payload: false,
            low_batt: false,
            lockout: false,
            last_ack: None,
            tc_ok: 0,
            tc_bad: 0,
            event_n: 0,
            pending: Vec::new(),
            param_next: None,
            seq: 0,
            next_nav: 0,
            next_status: 0,
            next_env: 0,
            next_orbit: 0,
            next_param: 0,
            next_traj: 0,
            next_att: 0,
            next_entry: 0,
            docking: 0,
            contact: 0,
            craft_stage: 0,
            fairing: false,
            burning: false,
            out: Outputs::default(),
            guide: None,
            started: false,
            clock: 0,
            waking: None,
            resumes: 0,
            log_seq: 0,
            next_log: [0; 3],
            journal: Deque::new(),
            log_cmd: None,
        }
    }

    /// Entrega a foto achada ao ligar, antes do primeiro passo. `warm`: a alimentação não chegou a
    /// faltar, então a foto é deste voo; serve quando não há barômetro para confirmar.
    pub fn wake(&mut self, snap: Snapshot, warm: bool) {
        if snap.class == self.class {
            self.clock = snap.t_ms.wrapping_add(resume::BOOT_MS);
            self.waking = Some(Waking { snap, warm, since: 0, from: None });
        }
    }

    /// O que guardar para o caso de reiniciar agora. `None`: nada, e a foto anterior pode ser
    /// apagada. Enquanto a dúvida da partida não se resolve, devolve a própria foto.
    pub fn snapshot(&self) -> Option<Snapshot> {
        if let Some(w) = self.waking {
            return Some(w.snap);
        }
        if !resume::survives(self.state) {
            return None;
        }
        let (p0, gps_alt0) = self.est.reference();
        Some(Snapshot {
            class: self.class,
            state: self.state,
            stage: self.stage,
            commanded: self.commanded,
            confirmed: self.confirmed,
            resumes: self.resumes,
            event_n: self.event_n,
            t_ms: self.s.t_ms,
            t_liftoff: self.t_liftoff,
            t_apogee: self.t_apogee,
            p0,
            gps_alt0,
            h: self.est.h,
            v: self.est.v,
            max_alt: self.max_alt,
            max_vel: self.max_vel,
            max_acc: self.max_acc,
        })
    }

    pub fn alt(&self) -> f32 {
        self.est.h
    }
    pub fn vz(&self) -> f32 {
        self.est.v
    }
    /// Relógio de bordo, ms; continua o do voo depois de uma retomada.
    pub fn now(&self) -> u32 {
        self.s.t_ms
    }

    /// Está valendo como nave: nasceu em órbita ou já se soltou do lançador.
    pub fn craft(&self) -> bool {
        self.class == Class::Spacecraft || (self.class == Class::Launcher && self.state >= State::Detumble)
    }
    fn on_ground(&self) -> bool {
        matches!(self.state, State::Boot | State::Ground | State::Armed)
    }
    fn p(&self, i: usize) -> f32 {
        self.params.get(i)
    }

    fn event(&mut self, code: EventCode, arg: u8) {
        self.event_n = self.event_n.wrapping_add(1);
        let e = Event { t_ms: self.s.t_ms, n: self.event_n, code: code as u8, arg, alt: self.est.h, vz: self.est.v };
        if self.pending.is_full() {
            self.pending.remove(0);
        }
        let _ = self.pending.push((e, EVENT_REPEAT, self.s.t_ms));
        self.log(id::EVENT, &e.encode());
    }

    fn enter(&mut self, st: State) {
        self.state = st;
        self.t_state = self.s.t_ms;
        self.hold_ms = 0;
        self.hold2_ms = 0;
    }

    /// Um passo, com os sensores de agora. Chamar entre 50 e 1000 Hz.
    pub fn step(&mut self, s: &Sensors, tx: &mut TxQueue) -> Outputs {
        let t = s.t_ms.wrapping_add(self.clock);
        let dt_ms = if self.started { t.wrapping_sub(self.s.t_ms).min(1000) } else { 0 };
        self.s = Sensors { t_ms: t, ..*s };
        if let Some(g) = s.gps {
            self.gps = Some(g);
            self.gps_at = t;
        }
        if let Some(w) = self.waking {
            if !self.wake_up(w) {
                // Ainda na dúvida: nada de saídas, e a estação vê que ele está ligando.
                self.telemetry(tx);
                return Outputs::default();
            }
            self.waking = None;
        }
        if !self.started {
            self.started = true;
            self.event(EventCode::Boot, 0);
            self.enter(if self.craft() || s.separated { State::Detumble } else { State::Ground });
        }
        self.out.mode = None;
        self.out.guide = self.guide.take();
        self.out.reboot = false;
        let dt = dt_ms as f32 / 1000.0;

        if self.craft() {
            self.step_space(dt_ms);
        } else {
            self.estimate(dt);
            match self.class {
                Class::Rocket => self.step_rocket(dt_ms),
                Class::Launcher => self.step_launcher(dt_ms),
                _ => self.step_probe(dt_ms),
            }
            self.step_deploy();
            self.step_landing();
        }
        self.battery();
        self.telemetry(tx);
        self.write_journal();
        self.out.buzzer = self.buzzer;
        self.out.payload = self.payload;
        self.out
    }

    /// Confere a foto contra o barômetro. `true` quando decidiu, retomando ou não.
    fn wake_up(&mut self, mut w: Waking) -> bool {
        let t = self.s.t_ms;
        if w.since == 0 {
            w.since = t;
        }
        let waited = t.wrapping_sub(w.since);
        let speed = match (self.s.pressure, w.from) {
            (Some(p), None) => {
                w.from = Some((t, pressure_altitude(p, w.snap.p0)));
                None
            }
            (Some(p), Some((t0, h0))) if t.wrapping_sub(t0) >= resume::WINDOW_MS => {
                let h = pressure_altitude(p, w.snap.p0);
                w.from = Some((t, h));
                Some((h, (h - h0) * 1000.0 / t.wrapping_sub(t0) as f32))
            }
            _ => None,
        };
        self.waking = Some(w);
        if let Some((h, v)) = speed {
            // Armado, só uma subida conta: descer a rampa no colo não é voo.
            let flying = if w.snap.state == State::Armed { v > 5.0 } else { fabsf(v) > resume::MOVING };
            if flying {
                self.resume(&w.snap, h, v);
                return true;
            }
        }
        // Sem barômetro, vale a palavra da foto se a energia não faltou.
        if w.from.is_none() && w.warm && waited >= resume::WINDOW_MS && w.snap.state != State::Armed {
            self.resume(&w.snap, w.snap.h, w.snap.v);
            return true;
        }
        if waited >= resume::GIVE_UP_MS {
            self.clock = 0;
            self.s.t_ms = t.wrapping_sub(w.snap.t_ms.wrapping_add(resume::BOOT_MS));
            // O relógio voltou: sem isto a telemetria só sairia quando ele alcançasse a foto.
            (self.next_nav, self.next_status, self.next_env, self.next_orbit) = (0, 0, 0, 0);
            return true;
        }
        false
    }

    fn resume(&mut self, s: &Snapshot, h: f32, v: f32) {
        let t = self.s.t_ms;
        self.started = true;
        self.stage = s.stage;
        self.commanded = s.commanded;
        self.confirmed = s.confirmed;
        self.resumes = s.resumes.saturating_add(1);
        self.event_n = s.event_n;
        self.t_liftoff = s.t_liftoff;
        self.t_apogee = s.t_apogee;
        (self.max_alt, self.max_vel, self.max_acc) = (s.max_alt, s.max_vel, s.max_acc);
        self.land_ref = (t, h);
        self.est.resume(s.p0, s.gps_alt0, h, v);
        let state = if s.state != State::Armed {
            s.state
        } else {
            self.t_liftoff = t;
            self.max_alt = 0.0;
            if self.class == Class::Probe { State::Ascent } else { State::Boost }
        };
        self.enter(state);
        self.event(EventCode::Resumed, state as u8);
        if s.state == State::Armed {
            self.event(EventCode::Liftoff, 1);
        }
        // O reinício pode ter cortado o pulso no meio: repete a saída que devia ter aberto o
        // paraquedas desta fase. Já confirmada, ou depois de várias quedas seguidas, não.
        let ch = match state {
            // Na sonda, a saída 0 corta a linha do balão.
            State::Drogue | State::Ascent => Some(0),
            State::Main => Some(1),
            _ => None,
        };
        if let Some(ch) = ch.filter(|c| s.commanded[*c] && !s.confirmed[*c] && s.resumes < resume::MAX_REPULSE) {
            self.pulse[ch] = Some(t);
        }
    }

    fn fresh_gps(&self) -> Option<Gps> {
        self.gps.filter(|g| g.fix >= 3 && self.s.t_ms.wrapping_sub(self.gps_at) < 3000)
    }

    fn estimate(&mut self, dt: f32) {
        let rising = matches!(self.state, State::Boost | State::Coast) && self.class == Class::Rocket;
        self.lockout = rising && self.est.v > self.p(params::MACH_LOCK) && self.s.acc.is_some();
        let m = Meas {
            acc: self.s.acc.unwrap_or([G0, 0.0, 0.0]),
            gyro: self.s.gyro.unwrap_or([0.0; 3]),
            pressure: self.s.pressure,
            gps: self.s.gps.filter(|g| g.fix >= 3).map(|g| (g.alt_msl, g.vu)),
            on_pad: self.on_ground() && self.s.acc.is_none_or(Estimator::still),
            ref_tau: match (self.class, self.state) {
                (Class::Probe, _) => 120.0,
                (_, State::Armed) => 60.0,
                _ => 5.0,
            },
            lockout: self.lockout,
            use_acc: rising && self.s.acc.is_some() && self.s.gyro.is_some(),
        };
        self.est.step(&m, dt);
        if self.class == Class::Launcher
            && !self.on_ground()
            && let Some(g) = self.fresh_gps()
        {
            // Acima de uns 50 km não há pressão para medir: vale a navegação por satélite.
            self.est.h = g.alt_msl - self.est.reference().1;
            self.est.v = g.vu;
        }
        if !self.on_ground() && self.state != State::Landed {
            self.max_alt = self.max_alt.max(self.est.h);
            self.max_vel = self.max_vel.max(self.est.v);
            if let Some(a) = self.s.acc {
                self.max_acc = self.max_acc.max(libm::sqrtf(a.iter().map(|v| v * v).sum()));
            }
        }
    }

    /// Acumula o tempo em que a condição vale; zera quando deixa de valer.
    fn held(counter: &mut u32, cond: bool, dt_ms: u32, need: u32) -> bool {
        *counter = if cond { *counter + dt_ms.max(1) } else { 0 };
        *counter >= need
    }

    fn step_rocket(&mut self, dt_ms: u32) {
        let t = self.s.t_ms;
        let ax = self.s.acc.map(|a| a[0]);
        let kick = ax.is_some_and(|a| a - G0 > self.p(params::LIFTOFF_G) * G0);
        match self.state {
            State::Ground | State::Armed => {
                // Só armado: no chão, desarmado, carregar o foguete não pode virar "voo".
                let armed = self.state == State::Armed;
                let up = self.est.h > self.p(params::LIFTOFF_ALT) && self.est.v > 5.0;
                let a = Self::held(&mut self.hold_ms, armed && kick, dt_ms, 100);
                let b = Self::held(&mut self.hold2_ms, armed && up, dt_ms, 200);
                if a || b {
                    self.t_liftoff = t;
                    self.stage = 1;
                    self.max_alt = 0.0;
                    self.enter(State::Boost);
                    self.event(EventCode::Liftoff, 1);
                }
            }
            State::Boost => {
                // Sem empuxo, o acelerômetro só sente o arrasto (negativo) ou quase nada.
                let off = match ax {
                    Some(a) => a < 3.0,
                    None => t.wrapping_sub(self.t_state) > 3000,
                };
                if Self::held(&mut self.hold_ms, off && t.wrapping_sub(self.t_state) > 200, dt_ms, 100) {
                    self.enter(State::Coast);
                    self.event(EventCode::Burnout, self.stage);
                }
                // Acelerômetro travado num valor alto: se já está caindo, o motor não está queimando.
                let fell = !self.lockout && self.est.v < 0.0 && self.max_alt - self.est.h > 5.0;
                if Self::held(&mut self.hold2_ms, fell, dt_ms, 300) {
                    self.apogee();
                }
            }
            State::Coast => {
                if (self.stage as f32) < self.p(params::STAGES) && Self::held(&mut self.hold2_ms, kick, dt_ms, 100) {
                    self.stage += 1;
                    self.enter(State::Boost);
                    self.event(EventCode::StageIgnition, self.stage);
                    return;
                }
                let falling = self.est.v < 0.0 && !self.lockout;
                // Segunda opinião: já caiu 5 m do máximo.
                let fell = !self.lockout && self.max_alt - self.est.h > 5.0;
                if Self::held(&mut self.hold_ms, falling || fell, dt_ms, 100) {
                    self.apogee();
                }
            }
            State::Ballistic => {
                let limit = self.p(params::DROGUE_ALT);
                let low = limit <= 0.0 || self.est.h < limit;
                let waited = self.t_apogee.is_some_and(|a| t.wrapping_sub(a) as f32 >= self.p(params::DROGUE_DLY) * 1000.0);
                if low && waited {
                    self.open(0, EventCode::DrogueCmd);
                    self.enter(State::Drogue);
                }
            }
            State::Drogue
                // O principal espera o pulso do piloto terminar, para não somar as correntes.
                if self.est.h < self.p(params::MAIN_ALT) && self.pulse[0].is_none() => {
                    self.open(1, EventCode::MainCmd);
                    self.enter(State::Main);
                }
            _ => {}
        }
        // Temporizador de reserva: vale em qualquer fase de subida.
        let timer = self.p(params::APOGEE_TMR);
        if timer > 0.0 && matches!(self.state, State::Boost | State::Coast) && t.wrapping_sub(self.t_liftoff) as f32 > timer * 1000.0 {
            self.event(EventCode::BackupTimer, 0);
            self.apogee();
        }
    }

    /// Só observa: quem dirige o lançador é o computador dele.
    fn step_launcher(&mut self, dt_ms: u32) {
        let ax = self.s.acc.map_or(0.0, |a| a[0]);
        if self.s.fairing && !self.fairing {
            self.fairing = true;
            self.event(EventCode::Fairing, 0);
        }
        match self.state {
            State::Ground | State::Armed => {
                let up = self.state == State::Armed && self.est.h > self.p(params::LIFTOFF_ALT) && self.est.v > 5.0;
                if Self::held(&mut self.hold_ms, up, dt_ms, 200) {
                    self.t_liftoff = self.s.t_ms;
                    self.stage = 1;
                    self.max_alt = 0.0;
                    self.fairing = false;
                    self.enter(State::Boost);
                    self.event(EventCode::Liftoff, 1);
                }
            }
            State::Boost if Self::held(&mut self.hold_ms, ax < 1.5, dt_ms, 100) => {
                self.enter(State::Coast);
                self.event(EventCode::Burnout, self.stage);
            }
            State::Coast => {
                if self.s.separated {
                    self.event(EventCode::Separation, 0);
                    self.enter(State::Detumble);
                } else if Self::held(&mut self.hold_ms, ax > 2.0, dt_ms, 100) {
                    self.stage += 1;
                    self.enter(State::Boost);
                    self.event(EventCode::StageIgnition, self.stage);
                }
            }
            _ => {}
        }
    }

    fn apogee(&mut self) {
        self.t_apogee = Some(self.s.t_ms);
        self.enter(State::Ballistic);
        self.event(EventCode::Apogee, self.stage);
    }

    fn step_probe(&mut self, dt_ms: u32) {
        match self.state {
            State::Ground | State::Armed => {
                let up = self.est.h > self.p(params::LIFTOFF_ALT) && self.est.v > 0.5;
                if Self::held(&mut self.hold_ms, up, dt_ms, 2000) {
                    self.t_liftoff = self.s.t_ms;
                    self.max_alt = 0.0;
                    self.enter(State::Ascent);
                    self.event(EventCode::Liftoff, 0);
                }
            }
            State::Ascent => {
                let cut = self.p(params::CUT_ALT);
                if cut > 0.0 && self.est.h > cut && !self.commanded[0] {
                    self.open(0, EventCode::Cutdown);
                }
                let falling = self.est.v < -2.0 && self.max_alt - self.est.h > 20.0;
                if Self::held(&mut self.hold_ms, falling, dt_ms, 1000) {
                    self.t_apogee = Some(self.s.t_ms);
                    self.enter(State::Descent);
                    self.event(EventCode::Burst, 0);
                }
            }
            _ => {}
        }
    }

    fn open(&mut self, ch: usize, why: EventCode) {
        if !self.commanded[ch] {
            self.commanded[ch] = true;
            self.pulse[ch] = Some(self.s.t_ms);
            self.event(why, ch as u8);
        }
    }

    fn step_deploy(&mut self) {
        let ms = (self.p(params::PULSE) * 1000.0) as u32;
        for ch in 0..2 {
            if self.pulse[ch].is_some_and(|t| self.s.t_ms.wrapping_sub(t) >= ms) {
                self.pulse[ch] = None;
            }
            if self.commanded[ch] && self.s.opened[ch] && !self.confirmed[ch] {
                self.confirmed[ch] = true;
                if self.class != Class::Probe {
                    self.event(if ch == 0 { EventCode::DrogueOk } else { EventCode::MainOk }, 0);
                }
            }
            self.out.deploy[ch] = self.pulse[ch].is_some();
        }
    }

    fn step_landing(&mut self) {
        if !matches!(self.state, State::Drogue | State::Main | State::Ballistic | State::Descent | State::Entry | State::Drogues | State::Mains) {
            self.land_ref = (self.s.t_ms, self.est.h);
            return;
        }
        if (self.est.h - self.land_ref.1).abs() > 5.0 {
            self.land_ref = (self.s.t_ms, self.est.h);
        } else if self.s.t_ms.wrapping_sub(self.land_ref.0) > 10_000 {
            self.enter(if self.craft() { State::Down } else { State::Landed });
            // O apito ajuda a achar no mato.
            self.buzzer = true;
            self.event(EventCode::Landed, 0);
        }
    }

    /// Cápsula voltando: reconhece a atmosfera e abre os paraquedas pela altitude.
    fn step_entry(&mut self, dt_ms: u32) {
        if let Some(p) = self.s.pressure.filter(|p| *p > 20_000.0) {
            // Aqui embaixo o barômetro é mais rápido que o GPS.
            self.est.h = pressure_altitude(p, 101_325.0);
        }
        let chutes = self.s.ready[0] || self.s.ready[1] || self.commanded[0];
        let h = self.est.h;
        let (drogue, main) = (self.p(params::DROGUE_ALT).max(1000.0), self.p(params::MAIN_ALT));
        match self.state {
            State::Detumble | State::Safe | State::Nominal | State::Science | State::Downlink => {
                if Self::held(&mut self.hold_ms, chutes && h < 122_000.0 && self.est.v < -30.0, dt_ms, 1000) {
                    self.payload = false;
                    self.enter(State::Entry);
                    self.event(EventCode::Entry, 0);
                }
            }
            State::Entry if Self::held(&mut self.hold_ms, h < drogue, dt_ms, 200) => {
                self.enter(State::Drogues);
                self.open(0, EventCode::DrogueCmd);
            }
            State::Drogues if Self::held(&mut self.hold_ms, h < main, dt_ms, 200) => {
                self.enter(State::Mains);
                self.open(1, EventCode::MainCmd);
            }
            _ => {}
        }
        if self.state >= State::Entry {
            self.step_deploy();
            self.step_landing();
        }
    }

    fn step_space(&mut self, dt_ms: u32) {
        if let Some(g) = self.s.gps.filter(|g| g.fix >= 3) {
            (self.est.h, self.est.v) = (g.alt_msl, g.vu);
        }
        if let Some(t) = self.s.trajectory {
            let on = t.thrust_n > 0.0;
            if on != self.burning {
                self.burning = on;
                self.event(if on { EventCode::BurnStart } else { EventCode::BurnEnd }, t.stage);
            }
            let was = core::mem::replace(&mut self.craft_stage, t.stage);
            if was > 0 && t.stage > was {
                self.event(EventCode::Staging, was);
            }
        }
        if let Some(t) = self.s.target.filter(|t| t.state != self.docking) {
            let was = core::mem::replace(&mut self.docking, t.state);
            match Docking::from_u8(t.state) {
                Some(Docking::Docked) => self.event(EventCode::Docked, 0),
                Some(Docking::Bounced | Docking::Crashed) => self.event(EventCode::HardContact, t.state),
                _ if was == Docking::Docked as u8 => self.event(EventCode::Undocked, 0),
                _ => {}
            }
        }
        if let Some(l) = self.s.lander.filter(|l| l.contact != self.contact) {
            self.contact = l.contact;
            match Contact::from_u8(l.contact) {
                Some(Contact::Down) => {
                    self.enter(State::Down);
                    self.event(EventCode::Landed, 0);
                }
                Some(Contact::Crashed) => self.event(EventCode::HardContact, Docking::Crashed as u8),
                _ => {}
            }
        }
        self.step_entry(dt_ms);
        if self.state > State::Downlink {
            return;
        }
        let Some(sp) = self.s.space else { return };
        let rate = [sp.rate_x, sp.rate_y, sp.rate_z].iter().map(|r| (*r as i32).abs()).max().unwrap_or(0);
        if (sp.soc as f32) < self.p(params::SAFE_SOC) && self.state != State::Safe {
            self.set_mode(State::Safe);
            self.event(EventCode::SafeMode, sp.soc);
        } else if self.state == State::Detumble && rate < 50 {
            self.set_mode(State::Nominal);
        }
    }

    fn set_mode(&mut self, m: State) {
        if m != self.state {
            self.enter(m);
            self.payload = m == State::Science;
            self.event(EventCode::ModeChange, m as u8);
        }
        self.out.mode = Some(m);
    }

    fn battery(&mut self) {
        let lim = self.p(params::BATT_LOW);
        let low = self.s.batt_v < lim && self.s.batt_v > 0.5;
        if low && !self.low_batt {
            self.event(EventCode::LowBattery, 0);
        }
        // Histerese: só volta ao normal com 0,3 V de folga.
        self.low_batt = low || (self.low_batt && self.s.batt_v < lim + 0.3);
    }

    // ---------- telecomando ----------

    pub fn command(&mut self, p: &Packet, tx: &mut TxQueue) {
        if !p.tc || p.apid != msg::TC_VEHICLE {
            return;
        }
        let Some((c, signed, mac)) = Command::decode(&p.payload) else { return };
        let ack = match self.guard.check(p.apid, c.counter, signed, mac) {
            Verdict::Rejected => {
                // Não responde: quem não tem a chave não fica sabendo de nada.
                self.tc_bad = self.tc_bad.wrapping_add(1);
                return;
            }
            Verdict::Repeat => self.last_ack,
            Verdict::Fresh => {
                self.tc_ok = self.tc_ok.wrapping_add(1);
                let (result, reason) = match self.run(&c) {
                    Ok(()) => (AckResult::Ok, Reason::None),
                    Err(Reason::None) => (AckResult::Invalid, Reason::None),
                    Err(r) => (AckResult::Denied, r),
                };
                let result = if Cmd::from_u8(c.cmd).is_none() { AckResult::Unknown } else { result };
                self.last_ack = Some(Ack { counter: c.counter, cmd: c.cmd, result: result as u8, reason: reason as u8 });
                self.last_ack
            }
        };
        if let Some(a) = ack {
            self.send(tx, id::ACK, &a.encode());
        }
    }

    /// Confere se pode armar; também é o que a estação mostra antes de tentar.
    pub fn arm_check(&self) -> Result<(), Reason> {
        if self.state != State::Ground {
            return Err(Reason::NotOnGround);
        }
        if self.s.acc.is_none() || self.s.gyro.is_none() || self.s.pressure.is_none() {
            return Err(Reason::NoSensors);
        }
        if self.low_batt {
            return Err(Reason::LowBattery);
        }
        if self.class == Class::Rocket {
            if !(self.s.ready[0] && self.s.ready[1]) {
                return Err(Reason::Continuity);
            }
            if self.est.tilt().0 > self.p(params::ARM_TILT) {
                return Err(Reason::Tilted);
            }
        }
        Ok(())
    }

    /// `Err(Reason::None)` = argumento inválido.
    fn run(&mut self, c: &Command) -> Result<(), Reason> {
        let invalid = Reason::None;
        match Cmd::from_u8(c.cmd).ok_or(invalid)? {
            Cmd::Ping => Ok(()),
            Cmd::Arm => {
                if self.craft() {
                    return Err(Reason::WrongVehicle);
                }
                self.arm_check()?;
                self.max_alt = 0.0;
                self.max_vel = 0.0;
                self.max_acc = 0.0;
                self.commanded = [false; 2];
                self.confirmed = [false; 2];
                self.t_apogee = None;
                self.buzzer = false;
                self.enter(State::Armed);
                self.event(EventCode::Armed, 0);
                Ok(())
            }
            Cmd::Disarm => match self.state {
                State::Armed | State::Landed => {
                    self.buzzer = false;
                    self.enter(State::Ground);
                    self.event(EventCode::Disarmed, 0);
                    Ok(())
                }
                State::Ground => Ok(()),
                _ => Err(Reason::BadState),
            },
            Cmd::Deploy => {
                let ch = c.arg_u8().filter(|v| *v < 2).ok_or(invalid)? as usize;
                if self.class != Class::Rocket && !self.craft() {
                    return Err(Reason::WrongVehicle);
                }
                // Nunca no chão nem com o motor queimando.
                match self.state {
                    // Alto demais, o ar rasga o paraquedas.
                    State::Entry | State::Drogues | State::Mains if self.est.h < 9000.0 => {}
                    _ if self.craft() => return Err(Reason::BadState),
                    State::Coast | State::Ballistic | State::Drogue | State::Main => {}
                    State::Boost => return Err(Reason::BadState),
                    _ => return Err(Reason::StillOnGround),
                }
                self.commanded[ch] = false;
                self.event(EventCode::ManualDeploy, ch as u8);
                self.open(ch, if ch == 0 { EventCode::DrogueCmd } else { EventCode::MainCmd });
                self.enter(match (self.craft(), ch) {
                    (true, 0) => State::Drogues,
                    (true, _) => State::Mains,
                    (false, 0) => State::Drogue,
                    (false, _) => State::Main,
                });
                Ok(())
            }
            Cmd::ParamSet => {
                let (i, v) = c.arg_param().ok_or(invalid)?;
                if !self.craft() && self.state != State::Ground {
                    return Err(Reason::NotOnGround);
                }
                if !self.params.set(i as usize, v) {
                    return Err(invalid);
                }
                self.param_next = Some(0);
                Ok(())
            }
            Cmd::ParamList => {
                self.param_next = Some(0);
                Ok(())
            }
            Cmd::Buzzer => {
                self.buzzer = c.arg_u8().ok_or(invalid)? == 1;
                Ok(())
            }
            Cmd::Zero => {
                if self.state != State::Ground {
                    return Err(Reason::NotOnGround);
                }
                self.est.zero();
                Ok(())
            }
            Cmd::Reboot => {
                if !matches!(self.state, State::Ground | State::Landed) && !self.craft() {
                    return Err(Reason::NotOnGround);
                }
                self.out.reboot = true;
                Ok(())
            }
            Cmd::Cutdown => {
                if self.class != Class::Probe {
                    return Err(Reason::WrongVehicle);
                }
                if self.state != State::Ascent {
                    return Err(Reason::BadState);
                }
                self.commanded[0] = false;
                self.open(0, EventCode::Cutdown);
                Ok(())
            }
            Cmd::SetMode => {
                if !self.craft() {
                    return Err(Reason::WrongVehicle);
                }
                let m = c.arg_u8().and_then(State::from_u8).filter(|m| (State::Detumble..=State::Downlink).contains(m)).ok_or(invalid)?;
                if self.state > State::Downlink {
                    return Err(Reason::BadState);
                }
                let soc = self.s.space.map_or(100, |s| s.soc) as f32;
                if m > State::Safe && soc < self.p(params::SAFE_SOC) + 5.0 {
                    return Err(Reason::LowBattery);
                }
                self.set_mode(m);
                Ok(())
            }
            Cmd::Point | Cmd::Turn | Cmd::Spin | Cmd::Translate | Cmd::Burn | Cmd::EngineCut | Cmd::Undock | Cmd::Switch => {
                if !self.craft() {
                    return Err(Reason::WrongVehicle);
                }
                if self.s.attitude.is_none() {
                    return Err(Reason::NoSensors);
                }
                let g = guide(c).ok_or(invalid)?;
                // Apagar o motor vale sempre. Parando o giro da separação, mais nada; em segurança, só apontar.
                let fine = match g {
                    Guide::Cut | Guide::Switch(..) => true,
                    Guide::Translate(_) | Guide::Burn(_) | Guide::Undock => self.state > State::Safe && self.state <= State::Downlink,
                    // Na reentrada ainda dá para girar; pendurada no paraquedas ou pousada, não.
                    _ => self.state > State::Detumble && self.state <= State::Entry,
                };
                if !fine {
                    return Err(Reason::BadState);
                }
                self.guide = Some(g);
                Ok(())
            }
            Cmd::LogRead | Cmd::LogErase => {
                // Em voo o rádio é da telemetria, e apagar com o foguete armado tiraria a gravação.
                if !matches!(self.state, State::Ground | State::Landed) && !self.craft() {
                    return Err(Reason::NotOnGround);
                }
                self.log_cmd = Some(if c.cmd == Cmd::LogErase as u8 {
                    LogCmd::Erase
                } else {
                    let (first, count) = c.arg_blocks().ok_or(invalid)?;
                    LogCmd::Read { first, count }
                });
                Ok(())
            }
            Cmd::Payload => {
                self.payload = c.arg_u8().ok_or(invalid)? == 1;
                Ok(())
            }
            Cmd::PadArm | Cmd::PadDisarm | Cmd::PadFire | Cmd::PadSiren => Err(Reason::WrongVehicle),
        }
    }

    // ---------- telemetria ----------

    /// Manda uma mensagem pronta: o que a placa lê da gravação de bordo.
    pub fn send(&mut self, tx: &mut TxQueue, id: u16, payload: &[u8]) {
        self.seq = self.seq.wrapping_add(1) & 0x3FFF;
        if let Some(p) = Packet::new(false, msg::TM_VEHICLE | id, self.seq, payload) {
            if tx.is_full() {
                tx.pop_front();
            }
            let _ = tx.push_back(p);
        }
    }

    pub fn status(&self) -> Status {
        let f = |on: bool, b: u16| if on { b } else { 0 };
        let d = |on: bool, b: u8| if on { b } else { 0 };
        let armed = !self.craft() && !matches!(self.state, State::Boot | State::Ground | State::Landed);
        Status {
            t_ms: self.s.t_ms,
            class: self.class as u8,
            state: self.state as u8,
            stage: self.stage,
            flags: f(armed, flag::ARMED)
                | f(self.fresh_gps().is_some(), flag::GPS)
                | f(self.s.pressure.is_some(), flag::BARO)
                | f(self.s.acc.is_some() && self.s.gyro.is_some(), flag::IMU)
                | f(self.s.logging, flag::LOG)
                | f(self.low_batt, flag::LOW_BATT)
                | f(self.lockout, flag::LOCKOUT)
                | f(self.buzzer, flag::BUZZER)
                | f(self.guard.key == DEFAULT_KEY, flag::DEFAULT_KEY)
                | f(self.payload, flag::PAYLOAD),
            batt_mv: (self.s.batt_v * 1000.0) as u16,
            batt_ma: (self.s.batt_a * 1000.0) as i16,
            temp_c: self.s.temp_c as i8,
            rssi: 0,
            tc_ok: self.tc_ok,
            tc_bad: self.tc_bad,
            deploy: d(self.commanded[0], deploy::DROGUE_CMD)
                | d(self.commanded[1], deploy::MAIN_CMD)
                | d(self.confirmed[0], deploy::DROGUE_OK)
                | d(self.confirmed[1], deploy::MAIN_OK)
                | d(self.s.ready[0], deploy::DROGUE_READY)
                | d(self.s.ready[1], deploy::MAIN_READY),
            max_alt: self.max_alt,
            max_vel: self.max_vel,
            max_acc: self.max_acc,
            params_crc: self.params.crc(),
            session: self.guard.session,
            fw_major: msg::FW_VERSION[0],
            fw_minor: msg::FW_VERSION[1],
            fw_patch: msg::FW_VERSION[2],
        }
    }

    fn nav(&self) -> Nav {
        let g = self.gps.unwrap_or_default();
        let (tilt, tilt_az) = self.est.tilt();
        Nav {
            t_ms: self.s.t_ms,
            lat: g.lat,
            lon: g.lon,
            alt_msl: g.alt_msl,
            alt: if self.craft() { g.alt_msl } else { self.est.h },
            vz: if self.craft() { g.vu } else { self.est.v },
            vn: g.vn,
            ve: g.ve,
            acc: self.s.acc.unwrap_or([0.0; 3]),
            tilt,
            tilt_az,
            roll_rate: self.s.gyro.map_or(0.0, |w| w[0].to_degrees()),
            pressure: self.s.pressure.unwrap_or(f32::NAN),
            sats: g.sats,
            fix: if self.fresh_gps().is_some() { g.fix } else { 0 },
        }
    }

    fn log(&mut self, id: u16, payload: &[u8]) {
        self.log_seq = self.log_seq.wrapping_add(1) & 0x3FFF;
        if let Some(p) = Packet::new(false, msg::TM_VEHICLE | id, self.log_seq, payload) {
            let _ = self.journal.push_back(p);
        }
    }

    /// O mesmo conteúdo do rádio, mais denso onde o voo muda depressa.
    fn write_journal(&mut self) {
        let t = self.s.t_ms;
        let (nav_ms, slow_ms) = match self.state {
            State::Armed | State::Boost => (20, 1000),
            // Primeiro minuto da subida livre; num voo de sondagem o resto é queda no vácuo.
            State::Coast if t.wrapping_sub(self.t_state) < 60_000 => (20, 1000),
            // Balão leva horas.
            State::Ascent | State::Descent => (2000, 4000),
            _ => (200, 1000),
        };
        let [mut nav, mut status, mut env] = self.next_log;
        if due(&mut nav, t, nav_ms) {
            let n = self.nav();
            self.log(id::NAV, &n.encode());
        }
        if due(&mut status, t, slow_ms) {
            let s = self.status();
            self.log(id::STATUS, &s.encode());
        }
        if due(&mut env, t, slow_ms)
            && let Some(e) = self.s.env
        {
            self.log(id::ENV, &Env { t_ms: t, ..e }.encode());
        }
        self.next_log = [nav, status, env];
    }

    fn telemetry(&mut self, tx: &mut TxQueue) {
        let t = self.s.t_ms;
        // Eventos primeiro: são raros e importam mais.
        for i in 0..self.pending.len() {
            let (e, left, at) = self.pending[i];
            if t.wrapping_sub(at) < u32::MAX / 2 && left > 0 {
                self.send(tx, id::EVENT, &e.encode());
                self.pending[i] = (e, left - 1, t.wrapping_add(400));
            }
        }
        self.pending.retain(|(_, left, _)| *left > 0);

        let nav_ms = if self.craft() { if matches!(self.state, State::Entry | State::Drogues | State::Mains) { 200 } else { 1000 } } else { (1000.0 / self.p(params::NAV_HZ)) as u32 };
        if due(&mut self.next_nav, t, nav_ms) {
            let n = self.nav();
            self.send(tx, id::NAV, &n.encode());
        }
        if due(&mut self.next_status, t, 1000) {
            let s = self.status();
            self.send(tx, id::STATUS, &s.encode());
        }
        if due(&mut self.next_env, t, 1000) {
            if let Some(e) = self.s.env {
                self.send(tx, id::ENV, &Env { t_ms: t, ..e }.encode());
            }
            if let Some(s) = self.s.space {
                self.send(tx, id::SPACE, &Space { t_ms: t, ..s }.encode());
            }
        }
        if let Some(o) = self.s.orbit
            && due(&mut self.next_orbit, t, 10_000)
        {
            self.send(tx, id::ORBIT, &o.encode());
        }
        if let Some(j) = self.s.trajectory
            && due(&mut self.next_traj, t, 250)
        {
            self.send(tx, id::TRAJECTORY, &j.encode());
        }
        if self.craft() && due(&mut self.next_att, t, 200) {
            if let Some(a) = self.s.attitude {
                self.send(tx, id::ATTITUDE, &Attitude { t_ms: t, ..a }.encode());
            }
            if let Some(a) = self.s.target {
                self.send(tx, id::TARGET, &Target { t_ms: t, ..a }.encode());
            }
        }
        if self.craft() && (self.s.entry.is_some() || self.s.lander.is_some()) && due(&mut self.next_entry, t, 200) {
            if let Some(e) = self.s.entry {
                self.send(tx, id::ENTRY, &Entry { t_ms: t, ..e }.encode());
            }
            if let Some(l) = self.s.lander {
                self.send(tx, id::LANDER, &Lander { t_ms: t, ..l }.encode());
            }
        }
        if let Some(i) = self.param_next
            && due(&mut self.next_param, t, 40)
        {
            let d = &params::DEFS[i as usize];
            let p = Param { index: i, count: params::COUNT as u8, value: self.params.get(i as usize), name: d.name.try_into().unwrap_or_default() };
            self.send(tx, id::PARAM, &p.encode());
            self.param_next = (i as usize + 1 < params::COUNT).then_some(i + 1);
        }
    }
}

/// Lê e confere os argumentos de um pedido ao controle de atitude.
fn guide(c: &Command) -> Option<Guide> {
    Some(match Cmd::from_u8(c.cmd)? {
        Cmd::Point => Guide::Point(c.arg_u8().and_then(Pointing::from_u8)?),
        Cmd::Turn => c.arg_axis().filter(|(_, v)| v.unsigned_abs() <= 18_000).map(|(a, v)| Guide::Turn { axis: a as usize, deg: v as f32 / 100.0 })?,
        Cmd::Spin => c.arg_axis().map(|(a, v)| Guide::Spin { axis: a as usize, deg_s: v as f32 / 1000.0 })?,
        Cmd::Translate => Guide::Translate(c.arg_vec()?.map(|v| v as f32 / 1000.0)),
        Cmd::Burn => Guide::Burn(c.arg_f32().filter(|v| *v > 0.0 && *v <= 20_000.0)?),
        Cmd::EngineCut => Guide::Cut,
        Cmd::Undock => Guide::Undock,
        Cmd::Switch => c.arg_switch().map(|(e, v)| Guide::Switch(e, v))?,
        _ => return None,
    })
}

/// Passou da hora? Marca a próxima sem acumular atraso. O relógio dá a volta a cada 49 dias, e uma
/// nave passa por isso em voo.
fn due(next: &mut u32, t: u32, every: u32) -> bool {
    if (t.wrapping_sub(*next) as i32) < 0 {
        return false;
    }
    *next = if t.wrapping_sub(*next) > every { t } else { *next }.wrapping_add(every);
    true
}
