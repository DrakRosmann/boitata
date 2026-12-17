//! Mundo simulado: transforma a física em leituras de sensores para o computador de voo.

use crate::astro;
use crate::mission::{Faults, Mission, Status};
use crate::physics::*;
use crate::planner::Site;
use crate::profile::*;
use crate::simctl::{Camera, MissionState, SimState};
use crate::{geo, now_ms, orbit, Rng};
use boitata_core::auth::Key;
use boitata_core::fc::{FlightComputer, Gps, Outputs, Sensors, TxQueue};
use boitata_core::log::{Medium, Recorder, BLOCK, WORD};
use boitata_core::msg::{self, Attitude, Class, Env, Space as SpaceTm, State, Target, Trajectory};
use boitata_core::pad::{PadInputs, PadOutputs};
use boitata_core::resume::{Snapshot, SIZE};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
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
    /// Lançador: um dos motores do primeiro estágio apaga.
    Engine,
    /// Lançador: o segundo estágio não acende.
    SecondStage,
    /// Nave: a próxima queima grande para no meio.
    Burn,
    /// Perto da estação: um propulsor emperra aberto.
    Thruster,
    /// O sensor de aproximação mede torto.
    Sensor,
    /// A câmera do porto apaga.
    Camera,
}

impl Fail {
    /// As que fazem sentido para cada tipo de veículo.
    pub fn of(p: &Profile) -> Vec<Fail> {
        use Fail::*;
        match p.kind {
            Kind::Rocket => vec![Ignition, Drogue, Main, Baro, Gps, Continuity, Radio, Reset],
            Kind::Probe => vec![Baro, Gps, Radio, Reset],
            Kind::Spacecraft if p.space.capsule.is_some() => vec![Ignition, Continuity, Radio, Engine, SecondStage, Burn, Thruster, Sensor, Camera, Drogue, Main],
            Kind::Spacecraft if p.space.stages.first().is_some_and(|s| s.engine.thrust_n > 20_000.0) => vec![],
            Kind::Spacecraft if p.space.launcher.is_some() => vec![Ignition, Continuity, Radio, Engine, SecondStage, Burn],
            Kind::Spacecraft => vec![Burn],
        }
    }
}

/// De onde a nave começa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub enum Start {
    /// Da rampa, ou em órbita se não houver lançador.
    #[default]
    Normal,
    /// Em órbita, a poucos metros de uma estação, para acoplar à mão.
    Near,
    /// Presa na estação, na hora de voltar.
    Docked,
    /// A 15 km do chão da Lua, descendo com motor.
    Moon,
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
    /// Nave com lançador: já começa em órbita, sem a subida.
    pub in_orbit: bool,
    pub from: Start,
    /// Hora em que o mundo simulado começa, ms Unix (`None` = agora).
    pub date: Option<f64>,
}

/// Atitude do corpo simulado, para os giroscópios.
struct Body {
    x: V3,
    y: V3,
    z: V3,
    roll: f64,
}

impl Body {
    /// `nose` em leste, norte, cima. Em pé, o eixo z da placa fica para o sul, como o estimador supõe.
    fn new(nose: V3) -> Self {
        let helper = if nose[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
        let y = cross(nose, helper);
        let y = scale(y, 1.0 / norm(y));
        Body { x: nose, y, z: cross(nose, y), roll: 0.0 }
    }
    /// Gira até o novo nariz, com rolamento; devolve o giro no corpo, rad/s.
    fn turn(&mut self, nose: V3, dt: f64) -> V3 {
        let c = cross(self.x, nose);
        let s = norm(c);
        // O ângulo, e não o seno dele: na troca de estágio o nariz vira bastante num passo só.
        let k = if s > 1e-9 { s.atan2(dot(self.x, nose)) / s } else { 1.0 };
        let w = add(scale(c, k / dt), scale(nose, self.roll));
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

/// A nave: a missão (`mission`) e os sistemas de bordo.
struct Craft {
    m: Mission,
    network: bool,
    /// Atitude na subida, no referencial do lugar onde ela está.
    body: Body,
    look: f64,
    soc: f64,
    wheels: V3,
    stored: f64,
    sent: f64,
    mode: State,
    /// Elementos de onde ela partiu, enquanto valem.
    orbit: Option<msg::Orbit>,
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
    start: f64,
    last: Outputs,
    state: State,
}

/// Vento em altura a partir do vento no chão: mais forte e girando um pouco, como costuma ser.
pub fn layers((from, speed): (f64, f64)) -> Vec<WindLayer> {
    [(10.0, 1.0, 0.0), (500.0, 1.6, 8.0), (1500.0, 2.0, 15.0), (5000.0, 2.6, 25.0), (12_000.0, 4.0, 35.0), (20_000.0, 1.5, 60.0), (35_000.0, 2.0, 90.0)]
        .iter()
        .map(|(alt, k, d)| WindLayer { alt: *alt, speed: speed * k, from: (from + d).rem_euclid(360.0) })
        .collect()
}

impl Sim {
    pub fn new(a: Config, p: Profile) -> anyhow::Result<Sim> {
        let site = a.site;
        let start = a.date.unwrap_or(now_ms() as f64);
        let (tilt, az) = a.rail;
        let wind = layers(a.wind);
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
                let (mut m, orbit) = match p.space.launcher.as_ref().filter(|_| !a.in_orbit && a.from == Start::Normal) {
                    Some(l) => (Mission::launch(&p.space, l, site, start + 600_000.0), None),
                    None => {
                        // Órbita que passa quase em cima da estação daqui a uns 5 min, para começar em visada.
                        let mut parking = p.space.parking;
                        if a.from != Start::Normal {
                            // À altura da estação.
                            (parking.perigee_km, parking.apogee_km) = (p.space.capture.pe, p.space.capture.pe);
                        }
                        let o = orbit::parking_over(&parking, (site.lat, site.lon), start as u64);
                        let (l1, l2) = orbit::tle_from_orbit(&o);
                        let (r, v) = orbit::Sat::from_tle("Simulada", &l1, &l2).ok().and_then(|s| s.teme(start)).ok_or_else(|| anyhow::anyhow!("órbita inicial impossível"))?;
                        let s = astro::State { r, v };
                        match a.from {
                            Start::Normal => (Mission::orbiting(&p.space, s, start), Some(o)),
                            Start::Near => (Mission::approach(&p.space, s, start), None),
                            Start::Docked => (Mission::docked(&p.space, s, start), None),
                            Start::Moon => (Mission::landing(&p.space, start), None),
                        }
                    }
                };
                let network = orbit.is_none();
                m.recovery(p.recovery);
                m.wind = wind.clone();
                World::Space(Box::new(Craft { m, network, body: Body::new([0.0, 0.0, 1.0]), look: -90.0, soc: 78.0, wheels: [0.0; 3], stored: 48_000.0, sent: 0.0, mode: if a.from == Start::Normal { State::Detumble } else { State::Nominal }, orbit }))
            }
        };
        Ok(Sim { rng: Rng::new(a.seed), batt: 8.3, a, p, site, wind, world, t: 0.0, armed_at: None, fire_at: None, opened: [false; 2], gps_next: 0.0, gust: 0.0, start, last: Outputs::default(), state: State::Boot })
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
            World::Space(c) => (c.m.ascent.as_ref().map_or(0.0, |a| a.place().2 * 1000.0 - self.site.elev), 0.0),
        }
    }

    /// Inclinação e rumo verdadeiros do nariz, graus.
    pub fn nose(&self) -> Option<(f64, f64)> {
        let n = match &self.world {
            World::Rocket(f, _) => f.nose,
            World::Balloon(_) => return None,
            World::Space(c) => c.body.x,
        };
        Some((n[0].hypot(n[1]).atan2(n[2]).to_degrees(), n[0].atan2(n[1]).to_degrees().rem_euclid(360.0)))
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
            && c.m.separated()
        {
            if c.mode != fc.state {
                c.mode = fc.state;
                // Da atmosfera em diante o modo é consequência do voo, e não manda na atitude.
                if fc.state <= State::Downlink {
                    c.m.set_mode(fc.state);
                }
            }
            if let Some(g) = out.guide {
                c.m.guide(g);
            }
        }
    }

    pub fn pad_inputs(&self) -> PadInputs {
        let (from, speed) = self.a.wind;
        PadInputs {
            t_ms: clock32(self.t),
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
        let mut s = Sensors { t_ms: clock32(t), batt_v: (self.batt + n(&mut self.rng, 0.01)) as f32, batt_a: 0.18, ready: [!self.opened[0], !self.opened[1]], opened: self.opened, ..Default::default() };
        // Só tem paraquedas quem está dentro de uma cápsula com eles.
        if self.p.kind == Kind::Spacecraft && !self.p.space.capsule.is_some_and(|_| self.mission().is_some_and(|m| m.reentry.is_some())) {
            s.ready = [false; 2];
        }
        let many = self.p.kind == Kind::Spacecraft;
        // A chave de confirmação e o paraquedas vêm depois do pulso.
        for (ch, f) in [(0, Fail::Drogue), (1, Fail::Main)] {
            // Dos principais da cápsula só um falha: os outros abrem.
            if self.last.deploy[ch] && (!self.fails(f) || (many && ch == 1)) {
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
                if self.fire_at.is_some_and(|x| t - x > 0.25 && !self.a.fail.contains(&Fail::Ignition)) || (self.a.no_pad_box && auto) {
                    c.m.ignite();
                }
                if let Some(a) = &mut c.m.ascent {
                    a.engine_out = self.a.fail.contains(&Fail::Engine);
                    a.no_second = self.a.fail.contains(&Fail::SecondStage);
                }
                if let Some(r) = &mut c.m.reentry {
                    r.cmd = self.opened;
                    r.stuck = [self.a.fail.contains(&Fail::Drogue), self.a.fail.contains(&Fail::Main)];
                }
                // A missão anda quanto dá: para na hora de cada queima.
                let used = c.m.step(dt);
                self.t += used - dt;
                s.t_ms = clock32(self.t);
                let dt = used;
                let (ms, st) = (c.m.ms, c.m.s);
                c.look = orbit::look_from((self.site.lat, self.site.lon, self.site.elev), st.r, st.v, ms).el;
                let mass = c.m.ascent.as_ref().map_or_else(|| c.m.craft.mass(), |a| a.mass());
                let prop = c.m.ascent.as_ref().map_or_else(|| c.m.craft.prop(), |a| a.prop);
                let stage = c.m.ascent.as_ref().map_or(c.m.craft.stage, |a| a.stage) as u8 + 1;
                s.trajectory = Some(Trajectory {
                    epoch_ms: ms as u64, x: st.r[0], y: st.r[1], z: st.r[2], vx: st.v[0], vy: st.v[1], vz: st.v[2],
                    thrust_n: c.m.thrust as f32, prop_kg: prop as f32, mass_kg: mass as f32, stage,
                    engines: c.m.ascent.as_ref().map_or(Some((c.m.thrust > 0.0) as u8), |a| a.engines_lit()).unwrap_or(msg::ENGINES_UNKNOWN),
                });
                let (r, v) = orbit::ecef(st.r, st.v, ms);
                let (lat, lon, alt) = orbit::geodetic(r);
                if t >= self.gps_next || t < self.gps_next - 2.0 {
                    self.gps_next = t + if c.m.separated() && c.m.reentry.is_none() { 1.0 } else { 0.2 };
                    let (sa, ca) = lat.to_radians().sin_cos();
                    let (so, co) = lon.to_radians().sin_cos();
                    let vel = |d: V3| (dot(v, d) * 1000.0) as f32;
                    s.gps = Some(Gps { lat, lon, alt_msl: (alt * 1000.0) as f32, vn: vel([-sa * co, -sa * so, ca]), ve: vel([-so, co, 0.0]), vu: vel([ca * co, ca * so, sa]), sats: if alt < 3000.0 { 11 } else { 5 }, fix: 3 });
                }
                if let Some(a) = &c.m.ascent {
                    let along = dot(a.felt, a.nose);
                    let side = norm(sub(a.felt, scale(a.nose, along)));
                    // O nariz em leste, norte, cima daqui: a unidade inercial já desconta a volta da Terra.
                    let up = a.up();
                    let east = astro::unit(cross([0.0, 0.0, 1.0], up));
                    let gyro = c.body.turn([dot(a.nose, east), dot(a.nose, cross(up, east)), dot(a.nose, up)], dt.max(1e-6));
                    s.acc = Some([along, side, 0.0].map(|v| (v + self.rng.gauss() * 0.08) as f32));
                    s.gyro = Some(gyro.map(|v| (v + self.rng.gauss() * 0.001) as f32));
                    s.pressure = Some((air(alt * 1000.0).p + self.rng.gauss() * 3.0) as f32);
                    s.temp_c = 24.0;
                    s.fairing = !a.fairing;
                    return s;
                }
                s.separated = true;
                let lit = orbit::sunlit(st.r, ms);
                let load = match c.mode {
                    State::Safe => 1400.0,
                    State::Science => 5200.0,
                    State::Downlink => 6800.0,
                    _ => 2600.0,
                };
                let w = c.m.gnc.w.map(f64::to_degrees);
                for (wheel, w) in c.wheels.iter_mut().zip(w) {
                    if c.m.gnc.wheels {
                        *wheel = (*wheel + (w * 40.0 + self.rng.gauss()) * dt.min(60.0)).clamp(-6000.0, 6000.0);
                    }
                }
                let noise = [(); 3].map(|_| self.rng.gauss() * 0.002);
                let spinning = norm(w) > 0.5;
                let solar = if lit { 8200.0 * if spinning { 0.45 } else { 0.95 } + 60.0 * self.rng.gauss() } else { 0.0 };
                // Passos maiores que um eclipse: vale a média da volta.
                let gain = if dt > 600.0 { 5000.0 } else { solar };
                c.soc = (c.soc + (gain - load) * dt / 3600.0 / 40_000.0 * 100.0).clamp(0.0, 100.0);
                if c.mode == State::Science {
                    c.stored = (c.stored + 220.0 * dt).min(32e6);
                }
                if c.mode == State::Downlink && c.look > 0.0 {
                    let d = (120.0 * dt).min(c.stored);
                    c.stored -= d;
                    c.sent += d;
                }
                s.space = Some(SpaceTm {
                    t_ms: 0, soc: c.soc as u8, sunlit: lit as u8, solar_mw: solar as u16, load_mw: load as u16,
                    rate_x: (w[0] * 100.0) as i16, rate_y: (w[1] * 100.0) as i16, rate_z: (w[2] * 100.0) as i16,
                    point_err: (c.m.gnc.error() * 100.0) as u16, wheel_x: c.wheels[0] as i16, wheel_y: c.wheels[1] as i16, wheel_z: c.wheels[2] as i16,
                    stored_kb: c.stored as u32, sent_kb: c.sent as u32, panel_c: if lit { 48 } else { -22 }, boots: 3, antenna: 1,
                });
                let g = &c.m.gnc;
                let ([qw, qx, qy, qz], [gw, gx, gy, gz]) = (g.q.pack(), g.goal.pack());
                let [rate_x, rate_y, rate_z] = [0, 1, 2].map(|i| ((g.rate[i].to_degrees() + noise[i]) * 1000.0) as i16);
                s.attitude = Some(Attitude { t_ms: 0, mode: g.mode as u8, qw, qx, qy, qz, gw, gx, gy, gz, rate_x, rate_y, rate_z, jets: g.jets });
                // O sensor de aproximação só alcança uns quilômetros.
                s.target = c.m.station.as_ref().zip(c.m.measured()).filter(|_| c.m.close()).map(|(st, v)| {
                    let [pw, px, py, pz] = st.port().0.pack();
                    let ([x, y, z], [vx, vy, vz]) = (v.pos.map(|p| p as f32), v.vel.map(|p| p as f32));
                    Target { t_ms: 0, state: st.state as u8, x, y, z, vx, vy, vz, pw, px, py, pz }
                });
                if let Some(r) = &c.m.reentry {
                    s.acc = Some(g.q.inv().out(r.felt).map(|v| (v + self.rng.gauss() * 0.05) as f32));
                    s.pressure = Some((air(alt * 1000.0).p + self.rng.gauss() * 3.0) as f32);
                    s.entry = Some(msg::Entry { t_ms: 0, acc: norm(r.felt) as f32, flux: r.flux as f32, shield_c: r.shield as i16, mains: r.mains(), fitted: r.c.mains });
                }
                if let (Some(l), Some(h)) = (&c.m.lander, c.m.local()) {
                    let [pw, px, py, pz] = l.frame().pack();
                    s.lander = Some(msg::Lander {
                        t_ms: 0, contact: l.contact as u8, h: h.h as f32, x: -h.x as f32, y: -h.y as f32, vx: h.v[0] as f32, vy: h.v[1] as f32, vz: h.v[2] as f32,
                        wx: l.want[0] as f32, wy: l.want[1] as f32, wz: l.want[2] as f32, throttle: (l.throttle * 100.0) as u8, pw, px, py, pz,
                    });
                }
                if c.m.burning() || g.jets >> 6 != 0 {
                    // Mudou de órbita: os elementos da partida já não valem.
                    c.orbit = None;
                }
                s.orbit = c.orbit;
                s.batt_v = (6.6 + c.soc / 100.0 * 1.7) as f32;
                s.temp_c = 21.0;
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

    // ---------- controles do treino ----------

    pub fn mission(&self) -> Option<&Mission> {
        if let World::Space(c) = &self.world { Some(&c.m) } else { None }
    }
    pub fn mission_mut(&mut self) -> Option<&mut Mission> {
        if let World::Space(c) = &mut self.world { Some(&mut c.m) } else { None }
    }
    pub fn set_wind(&mut self, from: f64, speed: f64) {
        self.a.wind = (from.rem_euclid(360.0), speed.clamp(0.0, 40.0));
        self.wind = layers(self.a.wind);
        let wind = self.wind.clone();
        if let Some(m) = self.mission_mut() {
            m.wind = wind;
        }
        if let World::Rocket(f, _) = &mut self.world {
            f.wind = self.wind.clone();
        }
    }
    pub fn set_fails(&mut self, f: Vec<Fail>) {
        self.a.fail = f;
        let on = self.fails(Fail::Burn);
        let faults = Faults { jet: self.fails(Fail::Thruster), sensor: self.fails(Fail::Sensor), camera: self.fails(Fail::Camera) };
        if let Some(m) = self.mission_mut() {
            m.cutoff = on;
            m.faults = faults;
        }
    }
    pub fn set_network(&mut self, on: bool) {
        if let World::Space(c) = &mut self.world {
            c.network = on;
        }
    }
    /// Hora no mundo simulado, ms Unix.
    pub fn epoch(&self) -> f64 {
        self.mission().map_or(self.start + self.t * 1000.0, |m| m.ms)
    }
    /// Segundos simulados por segundo, do pedido (`0` = automático) ao que dá agora.
    pub fn rate(&self, asked: f64) -> f64 {
        match self.mission() {
            Some(m) if asked <= 0.0 => m.pace(),
            Some(m) => asked.min(m.cap()),
            None => if asked <= 0.0 { 1.0 } else { asked.clamp(1.0, 60.0) },
        }
    }
    pub fn view(&self) -> SimState {
        let mission = if let World::Space(c) = &self.world {
            let m = &c.m;
            let (t0, s) = m.origin;
            let plan = (!m.nodes.is_empty()).then(|| FlightPlan { t0, r: s.r, v: s.v, nodes: m.nodes.clone() });
            let status = match m.status {
                Status::Pad => "pad",
                Status::Climb => "climb",
                Status::Cruise => "cruise",
                Status::Done => "done",
                Status::Failed => "failed",
            };
            Some(MissionState { status: status.into(), autopilot: m.auto, network: c.network, contact: self.contact(), burning: m.burning(), window: m.window, from: m.from, next: m.next(), dv: m.craft.dv(), rev: m.rev, plan,
                phase: m.phase().into(), station: m.station.as_ref().map(|s| s.s),
                camera: m.station.as_ref().filter(|_| m.close()).map(|s| Camera { on: !m.faults.camera, pos: s.view(&m.s, &m.gnc).pos }),
                closed: m.closed, reserve: m.reserve, zone: m.zone().map(|z| crate::entry::ZONES[z].0.into()), brake: m.brake(), score: m.score.clone(),
            })
        } else {
            None
        };
        SimState { epoch: self.epoch(), fails: self.a.fail.clone(), wind: self.a.wind, mission, ..Default::default() }
    }

    /// Em visada de alguma antena.
    fn contact(&self) -> bool {
        match &self.world {
            World::Space(c) => {
                let climbing = c.m.ascent.as_ref().map(|a| a.t);
                match climbing {
                    Some(t) => !(self.fails(Fail::Radio) && (20.0..140.0).contains(&t)),
                    // O ar em brasa em volta da cápsula só deixa passar o rádio por cima, pelos satélites.
                    None => !c.m.hidden() && (c.network || (c.look > 0.0 && c.m.reentry.as_ref().is_none_or(|r| r.flux < 120.0))),
                }
            }
            World::Rocket(f, _) => !(self.fails(Fail::Radio) && f.off_rail && f.vel[2] > 0.0),
            World::Balloon(b) => !(self.fails(Fail::Radio) && b.flying && b.up && b.pos[2] > 1000.0 && b.pos[2] < 4000.0),
        }
    }

    /// O rádio alcança a estação agora?
    pub fn radio(&mut self) -> bool {
        if self.a.loss > 0.0 && self.rng.uniform() * 100.0 < self.a.loss {
            return false;
        }
        self.contact()
    }
}

/// Relógio da placa: milissegundos em 32 bits, que dão a volta a cada 49 dias.
fn clock32(t: f64) -> u32 {
    (t * 1000.0) as u64 as u32
}

/// Computador de voo configurado para o perfil, como a estação faria pelo rádio.
pub fn flight_computer(p: &Profile, key: Key, session: u32) -> FlightComputer {
    let class = match p.kind {
        Kind::Rocket => Class::Rocket,
        Kind::Probe => Class::Probe,
        Kind::Spacecraft if p.space.launcher.is_some() => Class::Launcher,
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
    if p.space.capsule.is_some() && p.kind == Kind::Spacecraft {
        return vec![("MAIN_ALT", p.recovery.main_alt as f32), ("DROGUE_ALT", p.recovery.drogue_alt as f32)];
    }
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
        s.t_ms = s.t_ms.wrapping_sub(self.boot_ms);
        s.logging = !self.fc.craft() && self.log.ok();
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
