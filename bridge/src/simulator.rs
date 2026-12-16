//! Mundo simulado: transforma a física em leituras de sensores para o computador de voo.

use crate::physics::*;
use crate::planner::Site;
use crate::profile::*;
use crate::{geo, now_ms, orbit, Rng};
use boitata_core::auth::Key;
use boitata_core::fc::{FlightComputer, Gps, Outputs, Sensors, TxQueue};
use boitata_core::log::{Medium, Recorder, BLOCK, WORD};
use boitata_core::msg::{self, Class, Env, Space as SpaceTm, State};
use boitata_core::pad::{PadInputs, PadOutputs};
use boitata_core::resume::{Snapshot, SIZE};
use clap::ValueEnum;

#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
pub enum Fail {
    /// O ignitor queima e o motor não acende.
    Ignition,
    /// O paraquedas piloto não abre.
    Drogue,
    /// O principal não abre.
    Main,
    /// Barômetro morto.
    Baro,
    /// Sem GPS.
    Gps,
    /// Circuito do ignitor aberto.
    Continuity,
    /// O rádio some durante a subida.
    Radio,
    /// O computador de bordo reinicia no meio da subida.
    Reset,
}

pub struct Config {
    pub site: Site,
    /// Vento no chão: de onde sopra, graus, e m/s.
    pub wind: (f64, f64),
    /// Inclinação da rampa e para onde, graus.
    pub rail: (f64, f64),
    pub fail: Vec<Fail>,
    /// Sem caixa de ignição: decola sozinho `release_after` segundos depois de armar.
    pub no_pad_box: bool,
    pub release_after: f64,
    /// Pacotes perdidos no rádio, %.
    pub loss: f64,
    pub seed: u64,
}

/// Atitude do corpo simulado, para os giroscópios.
struct Body {
    x: V3,
    y: V3,
    z: V3,
    roll: f64,
}

impl Body {
    fn new(nose: V3) -> Self {
        let helper = if nose[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let y = cross(nose, helper);
        let y = scale(y, 1.0 / norm(y));
        Body { x: nose, y, z: cross(nose, y), roll: 0.0 }
    }
    /// Gira até o novo nariz, com rolamento; devolve o giro no corpo, rad/s.
    fn turn(&mut self, nose: V3, dt: f64) -> V3 {
        let w = add(scale(cross(self.x, nose), 1.0 / dt), scale(nose, self.roll));
        let out = [dot(w, self.x), dot(w, self.y), dot(w, self.z)];
        let rot = |v: V3| add(v, scale(cross(w, v), dt));
        (self.x, self.y) = (nose, rot(self.y));
        // Reortogonaliza.
        self.y = sub(self.y, scale(self.x, dot(self.x, self.y)));
        self.y = scale(self.y, 1.0 / norm(self.y));
        self.z = cross(self.x, self.y);
        out
    }
    fn to_body(&self, v: V3) -> V3 {
        [dot(v, self.x), dot(v, self.y), dot(v, self.z)]
    }
}

struct Balloon3 {
    pos: V3,
    vel: V3,
    up: bool,
    flying: bool,
    landed: bool,
    burst_alt: f64,
}

struct Craft {
    look: f64,
    soc: f64,
    rates: V3,
    wheels: V3,
    err: f64,
    stored: f64,
    sent: f64,
    mode: State,
    sat: orbit::Sat,
    orbit: msg::Orbit,
}

enum World {
    Rocket(Box<Flight>, Body),
    Balloon(Balloon3),
    Space(Box<Craft>),
}

pub struct Sim {
    pub a: Config,
    p: Profile,
    site: Site,
    wind: Vec<WindLayer>,
    world: World,
    rng: Rng,
    t: f64,
    armed_at: Option<f64>,
    fire_at: Option<f64>,
    opened: [bool; 2],
    batt: f64,
    gps_next: f64,
    gust: f64,
    start_ms: u64,
    last: Outputs,
    state: State,
}

impl Sim {
    pub fn new(a: Config, p: Profile) -> anyhow::Result<Sim> {
        let site = a.site;
        let (from, speed) = a.wind;
        let (tilt, az) = a.rail;
        // Mais forte e girando um pouco com a altura, como costuma ser.
        let wind: Vec<WindLayer> = [(10.0, 1.0, 0.0), (500.0, 1.6, 8.0), (1500.0, 2.0, 15.0), (5000.0, 2.6, 25.0), (12_000.0, 4.0, 35.0), (20_000.0, 1.5, 60.0), (35_000.0, 2.0, 90.0)]
            .iter()
            .map(|(alt, k, d)| WindLayer { alt: *alt, speed: speed * k, from: from + d })
            .collect();
        let world = match p.kind {
            Kind::Rocket => {
                let big = p.rocket.stages[0].diameter_m > 0.3;
                let rail = Rail { length_m: if big { 12.0 } else { 5.0 }, tilt, azimuth: az };
                let mut f = Flight::new(p.rocket.clone(), rail, wind.clone(), site.elev);
                f.hold = true;
                let b = Body::new(f.nose);
                World::Rocket(Box::new(f), b)
            }
            Kind::Probe => World::Balloon(Balloon3 { pos: [0.0; 3], vel: [0.0; 3], up: true, flying: false, landed: false, burst_alt: p.balloon.burst_alt }),
            Kind::Spacecraft => {
                // Órbita que passa quase em cima da estação daqui a uns 5 min, para começar em visada.
                let now = now_ms();
                let o = orbit::orbit_over((site.lat, site.lon + 2.5), now + 240_000, now, 500.0, 97.4);
                let (l1, l2) = orbit::tle_from_orbit(&o);
                let sat = orbit::Sat::from_tle("Simulada", &l1, &l2).map_err(anyhow::Error::msg)?;
                World::Space(Box::new(Craft { look: -90.0, soc: 78.0, rates: [3.2, -2.1, 4.0], wheels: [0.0; 3], err: 90.0, stored: 48_000.0, sent: 0.0, mode: State::Detumble, sat, orbit: o }))
            }
        };
        Ok(Sim { rng: Rng::new(a.seed), batt: if p.kind == Kind::Spacecraft { 8.0 } else { 8.3 }, a, p, site, wind, world, t: 0.0, armed_at: None, fire_at: None, opened: [false; 2], gps_next: 0.0, gust: 0.0, start_ms: now_ms(), last: Outputs::default(), state: State::Boot })
    }

    pub fn fails(&self, f: Fail) -> bool {
        self.a.fail.contains(&f)
    }
    pub fn t(&self) -> f64 {
        self.t
    }
    /// Altura verdadeira sobre a rampa e velocidade vertical.
    pub fn truth(&self) -> (f64, f64) {
        match &self.world {
            World::Rocket(f, _) => (f.pos[2], f.vel[2]),
            World::Balloon(b) => (b.pos[2], b.vel[2]),
            World::Space(_) => (0.0, 0.0),
        }
    }

    /// O que o computador de voo fez depois de ler os sensores.
    pub fn feedback(&mut self, fc: &FlightComputer, out: Outputs) {
        self.last = out;
        if fc.state != self.state {
            self.state = fc.state;
            self.armed_at = (fc.state == State::Armed).then_some(self.t);
            if fc.state == State::Ground {
                // Desarmado no chão: paraquedas dobrados de novo para o próximo voo.
                self.opened = [false; 2];
            }
        }
        if let World::Space(c) = &mut self.world
            && fc.state >= State::Detumble
        {
            c.mode = fc.state;
        }
    }

    pub fn pad_inputs(&self) -> PadInputs {
        let (from, speed) = self.a.wind;
        PadInputs {
            t_ms: (self.t * 1000.0) as u32,
            key: true,
            continuity: !self.fails(Fail::Continuity) && self.fire_at.is_none(),
            batt_v: 12.6,
            wind: (speed + self.gust).max(0.0) as f32,
            wind_dir: (from + self.gust * 6.0).rem_euclid(360.0) as f32,
            gust: (speed * 1.25 + self.gust.abs()) as f32,
            temp_c: 28.5,
            humidity: 71.0,
            pressure: air(self.site.elev).p as f32,
        }
    }

    pub fn pad_feedback(&mut self, o: PadOutputs) {
        if o.fire && self.fire_at.is_none() {
            tracing::info!("corrente no ignitor");
            self.fire_at = Some(self.t);
        }
    }

    /// Avança a física e mede.
    pub fn step(&mut self, dt: f64) -> Sensors {
        self.t += dt;
        let t = self.t;
        self.gust += (self.rng.gauss() * 0.8 - self.gust) * dt * 0.5;
        self.batt -= dt * 2e-5;
        let n = |r: &mut Rng, s: f64| r.gauss() * s;
        let mut s = Sensors { t_ms: (t * 1000.0) as u32, batt_v: (self.batt + n(&mut self.rng, 0.01)) as f32, batt_a: 0.18, ready: [!self.opened[0], !self.opened[1]], opened: self.opened, ..Default::default() };
        // A chave de confirmação e o paraquedas vêm depois do pulso.
        for (ch, f) in [(0, Fail::Drogue), (1, Fail::Main)] {
            if self.last.deploy[ch] && !self.fails(f) {
                self.opened[ch] = true;
            }
        }
        let auto = self.armed_at.is_some_and(|a| t - a > self.a.release_after);
        let (pos, vel, acc, gyro) = match &mut self.world {
            World::Rocket(f, b) => {
                if f.hold && !self.a.fail.contains(&Fail::Ignition) && (self.fire_at.is_some_and(|x| t - x > 0.25) || (self.a.no_pad_box && auto)) {
                    f.ignite();
                }
                if self.opened[1] {
                    f.canopy = Canopy::Main;
                } else if self.opened[0] && f.canopy == Canopy::None {
                    f.canopy = Canopy::Drogue;
                }
                let k = (dt / 0.005).round().max(1.0) as usize;
                for _ in 0..k {
                    f.step(dt / k as f64);
                }
                let (acc, gyro);
                if f.canopy != Canopy::None && !f.landed {
                    // Pendurado no paraquedas, balançando.
                    let w = t * 1.7;
                    let tumble = [0.3 * w.sin(), 0.5, 0.8 * (w * 0.7).cos()];
                    acc = scale(tumble, norm(f.felt) / norm(tumble));
                    gyro = [0.6 * w.cos(), 1.1 * (w * 1.3).sin(), 0.4];
                } else if f.landed {
                    acc = [0.4, 9.79, 0.2];
                    gyro = [0.0; 3];
                } else {
                    b.roll = if f.off_rail { (norm(f.vel) * 0.03).min(12.0) } else { 0.0 };
                    gyro = b.turn(f.nose, dt);
                    acc = b.to_body(f.felt);
                }
                (f.pos, f.vel, acc, gyro)
            }
            World::Balloon(b) => {
                if !b.flying && auto {
                    b.flying = true;
                }
                if b.flying && !b.landed {
                    let (wu, wv) = wind_at(&self.wind, b.pos[2]);
                    if b.up && (b.pos[2] > b.burst_alt || self.opened[0]) {
                        b.up = false;
                    }
                    let bal = &self.p.balloon;
                    let target = if b.up { bal.ascent_rate + 0.4 * (t / 40.0).sin() } else { -terminal(bal.payload_kg, bal.chute.cda(), self.site.elev + b.pos[2]) };
                    b.vel = [wu, wv, b.vel[2] + (target - b.vel[2]) * (dt / 1.5).min(1.0)];
                    b.pos = add(b.pos, scale(b.vel, dt));
                    if !b.up && b.pos[2] <= 0.0 {
                        b.pos[2] = 0.0;
                        b.vel = [0.0; 3];
                        b.landed = true;
                    }
                }
                let h = self.site.elev + b.pos[2];
                let a = air(h);
                let day = (h / 1000.0).min(35.0);
                s.env = Some(Env {
                    t_ms: 0,
                    temp_c: (a.t - 273.15 + self.rng.gauss() * 0.1) as f32,
                    humidity: (75.0 * (-h / 5000.0).exp() + self.rng.gauss() * 0.3).clamp(0.0, 100.0) as f32,
                    uv: (6.0 + day * 0.35) as f32,
                    // Raios cósmicos secundários: máximo de Pfotzer perto de 20 km.
                    radiation: (12.0 + 480.0 * (-((h - 20_000.0) / 7000.0).powi(2)).exp() + self.rng.gauss() * 4.0).max(0.0) as f32,
                    light: f32::NAN,
                });
                let w = t * 0.8;
                (b.pos, b.vel, [9.8, 0.5 * w.sin(), 0.5 * w.cos()], [0.2, 0.05 * w.cos(), 0.05 * w.sin()])
            }
            World::Space(c) => {
                let ms = self.start_ms + (t * 1000.0) as u64;
                let site = (self.site.lat, self.site.lon, self.site.elev);
                let lit = c.sat.sunlit(ms).unwrap_or(true);
                if let Some(l) = c.sat.look(site, ms as f64) {
                    c.look = l.el;
                }
                let load = match c.mode {
                    State::Safe => 1400.0,
                    State::Science => 5200.0,
                    State::Downlink => 6800.0,
                    _ => 2600.0,
                };
                let settle = if c.mode == State::Detumble { 18.0 } else { 40.0 };
                for i in 0..3 {
                    c.rates[i] += (0.004 * self.rng.gauss() - c.rates[i]) * dt / settle;
                    c.wheels[i] = (c.wheels[i] + (c.rates[i] * 40.0 + self.rng.gauss()) * dt).clamp(-6000.0, 6000.0);
                }
                let spinning = norm(c.rates) > 0.5;
                c.err += (if spinning { 60.0 } else { 0.12 } - c.err) * dt / 15.0;
                let solar = if lit { 8200.0 * if spinning { 0.45 } else { 0.95 } + 60.0 * self.rng.gauss() } else { 0.0 };
                c.soc = (c.soc + (solar - load) * dt / 3600.0 / 40_000.0 * 100.0).clamp(0.0, 100.0);
                if c.mode == State::Science {
                    c.stored += 220.0 * dt;
                }
                if c.mode == State::Downlink && c.look > 0.0 {
                    let d = (120.0 * dt).min(c.stored);
                    c.stored -= d;
                    c.sent += d;
                }
                s.space = Some(SpaceTm {
                    t_ms: 0, soc: c.soc as u8, sunlit: lit as u8, solar_mw: solar as u16, load_mw: load as u16,
                    rate_x: (c.rates[0] * 100.0) as i16, rate_y: (c.rates[1] * 100.0) as i16, rate_z: (c.rates[2] * 100.0) as i16,
                    point_err: (c.err * 100.0) as u16, wheel_x: c.wheels[0] as i16, wheel_y: c.wheels[1] as i16, wheel_z: c.wheels[2] as i16,
                    stored_kb: c.stored as u32, sent_kb: c.sent as u32, panel_c: if lit { 48 } else { -22 }, boots: 3, antenna: 1,
                });
                s.orbit = Some(c.orbit);
                s.batt_v = (6.6 + c.soc / 100.0 * 1.7) as f32;
                s.temp_c = 21.0;
                if t >= self.gps_next
                    && let Some((lat, lon, alt)) = c.sat.subpoint(ms)
                {
                    self.gps_next = t + 1.0;
                    s.gps = Some(Gps { lat, lon, alt_msl: (alt * 1000.0) as f32, sats: 9, fix: 3, ..Default::default() });
                }
                return s;
            }
        };
        let a = air(self.site.elev + pos[2]);
        s.acc = Some(acc.map(|v| (v + self.rng.gauss() * 0.08) as f32));
        s.gyro = Some(gyro.map(|v| (v + self.rng.gauss() * 0.002) as f32));
        s.temp_c = 28.0;
        if !self.fails(Fail::Baro) {
            // Perto de Mach 1 a onda de choque engana o barômetro.
            let mach = norm(vel) / a.sound;
            let shock = if (0.85..1.2).contains(&mach) { 0.03 * (mach * 60.0).sin() } else { 0.0 };
            s.pressure = Some((a.p * (1.0 + shock) + self.rng.gauss() * 3.0) as f32);
        }
        if t >= self.gps_next && !self.fails(Fail::Gps) {
            self.gps_next = t + 0.2;
            // Alta aceleração derruba o rastreio dos receptores comuns.
            if norm(acc) < 80.0 {
                let (lat, lon) = geo::offset(self.site.lat, self.site.lon, pos[0] + self.rng.gauss() * 0.8, pos[1] + self.rng.gauss() * 0.8);
                let v = |x: f64, r: &mut Rng| (x + r.gauss() * 0.05) as f32;
                s.gps = Some(Gps { lat, lon, alt_msl: (self.site.elev + pos[2] + self.rng.gauss() * 1.5) as f32, vn: v(vel[1], &mut self.rng), ve: v(vel[0], &mut self.rng), vu: v(vel[2], &mut self.rng), sats: 12, fix: 3 });
            }
        }
        s
    }

    /// O rádio alcança a estação agora?
    pub fn radio(&mut self) -> bool {
        if self.a.loss > 0.0 && self.rng.uniform() * 100.0 < self.a.loss {
            return false;
        }
        match &self.world {
            World::Space(c) => c.look > 0.0,
            World::Rocket(f, _) => !(self.fails(Fail::Radio) && f.off_rail && f.vel[2] > 0.0),
            _ => true,
        }
    }
}

/// Computador de voo configurado para o perfil, como a estação faria pelo rádio.
pub fn flight_computer(p: &Profile, key: Key, session: u32) -> FlightComputer {
    let class = match p.kind {
        Kind::Rocket => Class::Rocket,
        Kind::Probe => Class::Probe,
        Kind::Spacecraft => Class::Spacecraft,
    };
    let mut fc = FlightComputer::new(class, key, session);
    for (name, v) in onboard_params(p) {
        if let Some(i) = boitata_core::params::Params::index(name) {
            fc.params.set(i, v);
        }
    }
    fc
}

/// Parâmetros de bordo que saem do perfil do veículo.
pub fn onboard_params(p: &Profile) -> Vec<(&'static str, f32)> {
    if p.kind != Kind::Rocket {
        return vec![];
    }
    vec![
        ("STAGES", p.rocket.stages.len() as f32),
        ("MAIN_ALT", p.recovery.main_alt as f32),
        ("DROGUE_ALT", p.recovery.drogue_alt as f32),
        ("DROGUE_DLY", p.recovery.drogue_delay as f32),
    ]
}

/// Memória de gravação com as regras da flash da placa: só se escreve onde está apagado.
struct Memory(Vec<u8>);

impl Medium for Memory {
    fn size(&self) -> u32 {
        self.0.len() as u32
    }
    fn read(&mut self, at: u32, b: &mut [u8]) -> bool {
        let at = at as usize;
        self.0.get(at..at + b.len()).map(|s| b.copy_from_slice(s)).is_some()
    }
    fn write(&mut self, at: u32, b: &[u8; WORD]) -> bool {
        let at = at as usize;
        let Some(s) = self.0.get_mut(at..at + WORD).filter(|s| s.iter().all(|x| *x == 0xFF)) else { return false };
        s.copy_from_slice(b);
        true
    }
}

/// O mesmo que a placa reserva: sete setores de 128 KB.
const MEMORY: usize = 7 * 128 * 1024;

/// A placa em volta do computador de voo: o que sobrevive a um reinício e a gravação a bordo.
pub struct Board {
    pub fc: FlightComputer,
    profile: Profile,
    key: Key,
    session: Rng,
    snapshot: Option<[u8; SIZE]>,
    memory: Memory,
    log: Recorder,
    /// Reinício em andamento: segundos que faltam, e o relógio da placa em que ligou.
    down: f64,
    boot_ms: u32,
    /// Falha `reset`: já aconteceu.
    failed: bool,
}

impl Board {
    pub fn new(p: &Profile, key: Key, seed: u64) -> Board {
        let mut session = Rng::new(seed);
        let fc = flight_computer(p, key, session.next_u64() as u32);
        let mut b = Board { fc, profile: p.clone(), key, session, snapshot: None, memory: Memory(vec![0xFF; MEMORY]), log: Recorder::empty(), down: 0.0, boot_ms: 0, failed: false };
        b.log.open(&mut b.memory);
        b
    }

    /// Quadros de cada voo na memória, para conferir a gravação sem passar pelo rádio.
    pub fn recorded(&self) -> Vec<Vec<boitata_core::frame::Packet>> {
        let block = |i: u16| self.memory.0[i as usize * BLOCK..][..BLOCK].try_into().unwrap();
        self.log.info().flights.iter().map(|f| crate::onboard::packets(&(f.first..f.first + f.blocks).map(block).collect::<Vec<_>>(), f.n).0).collect()
    }
    pub fn memory_used(&self) -> f64 {
        1.0 - self.log.free() as f64 * BLOCK as f64 / MEMORY as f64
    }

    pub fn reset(&mut self, down: f64) {
        tracing::info!("reiniciando o computador de voo");
        // Os parâmetros ficam na flash.
        let params = self.fc.params.clone();
        self.fc = flight_computer(&self.profile, self.key, self.session.next_u64() as u32);
        self.fc.params = params;
        if let Some(s) = self.snapshot.as_ref().and_then(Snapshot::decode) {
            self.fc.wake(s, true);
        }
        self.log.open(&mut self.memory);
        self.down = down;
    }

    /// Um passo de `dt` segundos da placa, com os sensores do mundo simulado.
    pub fn step(&mut self, sim: &mut Sim, dt: f64, tx: &mut TxQueue) {
        let mut s = sim.step(dt);
        if self.down > 0.0 {
            self.down -= dt;
            self.boot_ms = s.t_ms;
            sim.feedback(&self.fc, Outputs { payload: self.fc.status().flags & msg::flag::PAYLOAD != 0, ..Default::default() });
            return;
        }
        s.t_ms -= self.boot_ms;
        s.logging = self.fc.class != Class::Spacecraft && self.log.ok();
        let out = self.fc.step(&s, tx);
        self.snapshot = self.fc.snapshot().map(|s| s.encode());
        if self.log.step(&mut self.fc, tx, &mut self.memory) {
            self.memory.0.fill(0xFF);
            self.log.open(&mut self.memory);
        }
        for _ in 0..4 {
            self.log.write(&mut self.memory);
        }
        sim.feedback(&self.fc, out);
        if out.reboot {
            self.reset(1.0);
        } else if sim.fails(Fail::Reset) && !self.failed && matches!(self.fc.state, State::Coast | State::Ascent) && self.fc.vz() < if self.fc.class == Class::Rocket { 60.0 } else { f32::MAX } {
            self.failed = true;
            self.reset(0.8);
        }
    }
}
