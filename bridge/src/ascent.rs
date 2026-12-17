//! Subida de um lançador até a órbita, para o simulador e para a previsão em Planejar.
//!
//! O piloto automático daqui dirige só o lançador de mentira: nada disto existe no programa de
//! bordo, que apenas observa. Os lançadores são genéricos, com números típicos de cada porte.

use crate::astro::{accel, advance, elements, unit, Body, Elements, State};
use crate::orbit::{geodetic, gmst, OMEGA};
use crate::physics::{add, air, cross, dot, mach_factor, norm, scale, sub, G0, V3};
use crate::planner::Site;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaunchStage {
    pub dry_kg: f64,
    pub prop_kg: f64,
    /// No vácuo.
    pub thrust_n: f64,
    pub isp_s: f64,
    /// Impulso específico ao nível do mar.
    pub isp_sl: f64,
    /// Quantos motores; 0 = não informado.
    #[serde(default)]
    pub engines: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Launcher {
    pub name: String,
    pub stages: Vec<LaunchStage>,
    pub diameter_m: f64,
    pub cd: f64,
    pub fairing_kg: f64,
}

impl Launcher {
    pub fn check(&self) -> Result<(), String> {
        let ok = |v: f64, a: f64, b: f64| v.is_finite() && v >= a && v <= b;
        let stage = |s: &LaunchStage| ok(s.dry_kg, 1.0, 1e6) && ok(s.prop_kg, 1.0, 1e7) && ok(s.thrust_n, 1.0, 1e8) && ok(s.isp_s, 50.0, 500.0) && ok(s.isp_sl, 10.0, s.isp_s);
        if self.name.len() > 80 || !(2..=3).contains(&self.stages.len()) || !self.stages.iter().all(stage) || !ok(self.diameter_m, 0.1, 20.0) || !ok(self.cd, 0.05, 3.0) || !ok(self.fairing_kg, 0.0, 1e5) {
            return Err("lançador: massa, empuxo ou impulso específico inválido".into());
        }
        Ok(())
    }
}

pub fn launchers() -> Vec<Launcher> {
    let s = |dry_kg, prop_kg, thrust_n, isp_s, isp_sl, engines| LaunchStage { dry_kg, prop_kg, thrust_n, isp_s, isp_sl, engines };
    vec![
        Launcher { name: "Lançador leve (600 kg em órbita baixa)".into(), stages: vec![s(2200.0, 25_000.0, 500e3, 311.0, 283.0, 9), s(480.0, 5600.0, 66e3, 345.0, 100.0, 1)], diameter_m: 1.8, cd: 0.35, fairing_kg: 120.0 },
        Launcher { name: "Lançador médio (7 t em órbita baixa)".into(), stages: vec![s(13_500.0, 240_000.0, 4.9e6, 311.0, 283.0, 9), s(2800.0, 62_000.0, 580e3, 347.0, 100.0, 1)], diameter_m: 3.4, cd: 0.35, fairing_kg: 1500.0 },
        Launcher { name: "Lançador pesado (20 t em órbita baixa)".into(), stages: vec![s(24_000.0, 410_000.0, 8.2e6, 311.0, 283.0, 9), s(4000.0, 107_000.0, 980e3, 348.0, 100.0, 1)], diameter_m: 3.7, cd: 0.35, fairing_kg: 1900.0 },
    ]
}

/// Órbita em que o lançador larga a nave, no perigeu dela.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    /// Normal do plano.
    pub n: V3,
    pub pe: f64,
    pub ap: f64,
}

const SPIN: V3 = [0.0, 0.0, OMEGA];

/// Rampa no referencial inercial: posição e velocidade (a da rotação da Terra).
pub fn site_state(site: Site, ms: f64) -> State {
    let (la, lo) = (site.lat.to_radians(), site.lon.to_radians() + gmst(ms));
    let (a, f) = (6378.137, 1.0 / 298.257_223_563);
    let e2 = f * (2.0 - f);
    let n = a / (1.0 - e2 * la.sin().powi(2)).sqrt();
    let h = site.elev / 1000.0;
    let r = [(n + h) * la.cos() * lo.cos(), (n + h) * la.cos() * lo.sin(), (n * (1.0 - e2) + h) * la.sin()];
    State { r, v: cross(SPIN, r) }
}

/// Plano com a inclinação pedida (ou a menor que dá para alcançar) saindo da rampa para o norte.
pub fn plane_from(site: Site, inc: f64, ms: f64) -> V3 {
    let d = unit(site_state(site, ms).r);
    let min = d[2].asin().abs() + 1e-4;
    let i = inc.to_radians().clamp(min, std::f64::consts::PI - min);
    let (z, q) = (i.cos(), d[0].hypot(d[1]));
    let x = -z * d[2] / q;
    let y = (1.0 - z * z - x * x).max(0.0).sqrt();
    let e = [d[0] / q, d[1] / q];
    let n = unit([x * e[0] + y * e[1], x * e[1] - y * e[0], z]);
    debug_assert!(cross(n, d)[2] >= -1e-6);
    n
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Pad,
    Climb,
    /// Desligou na órbita certa, com a nave ainda presa.
    Orbit,
    /// Caiu.
    Lost,
}

#[derive(Clone)]
pub struct Ascent {
    pub l: Launcher,
    pub site: Site,
    pub target: Target,
    /// Nave inteira, kg.
    pub payload: f64,
    /// Ângulo da curva inicial, graus: acha-se por tentativa.
    pub kick: f64,
    pub phase: Phase,
    /// Segundos desde a decolagem.
    pub t: f64,
    pub ms: f64,
    pub r: V3,
    pub v: V3,
    pub nose: V3,
    pub stage: usize,
    pub prop: f64,
    pub lit: bool,
    next_at: f64,
    pub fairing: bool,
    /// N.
    pub thrust: f64,
    /// Força específica, m/s², inercial.
    pub felt: V3,
    pub q: f64,
    pub mach: f64,
    /// Falhas para treinar.
    pub engine_out: bool,
    pub no_second: bool,
    lift: f64,
}

const THROTTLE_G: f64 = 4.2 * G0;

impl Ascent {
    pub fn new(l: Launcher, payload: f64, site: Site, target: Target, kick: f64, ms: f64) -> Ascent {
        let s = site_state(site, ms);
        let prop = l.stages[0].prop_kg;
        Ascent { l, site, target, payload, kick, phase: Phase::Pad, t: 0.0, ms, r: s.r, v: s.v, nose: unit(s.r), stage: 0, prop, lit: false, next_at: 0.0, fairing: true, thrust: 0.0, felt: scale(unit(s.r), G0), q: 0.0, mach: 0.0, engine_out: false, no_second: false, lift: 0.1 }
    }

    /// Na rampa, gira com a Terra.
    pub fn wait(&mut self, ms: f64) {
        let s = site_state(self.site, ms);
        (self.ms, self.r, self.v, self.nose) = (ms, s.r, s.v, self.up());
        self.felt = scale(self.nose, G0);
    }
    pub fn ignite(&mut self) {
        if self.phase == Phase::Pad {
            (self.phase, self.lit) = (Phase::Climb, true);
        }
    }

    pub fn mass(&self) -> f64 {
        self.l.stages[self.stage].dry_kg + self.prop + self.l.stages[self.stage + 1..].iter().map(|s| s.dry_kg + s.prop_kg).sum::<f64>() + if self.fairing { self.l.fairing_kg } else { 0.0 } + self.payload
    }
    /// Vertical do lugar (a do elipsoide, como a da rampa).
    pub fn up(&self) -> V3 {
        unit([self.r[0], self.r[1], self.r[2] * 1.006_739_5])
    }
    /// Latitude, longitude e altitude (km).
    pub fn place(&self) -> (f64, f64, f64) {
        place(self.r, self.ms)
    }
    /// Em relação ao ar, que gira com a Terra; km/s.
    pub fn airspeed(&self) -> V3 {
        sub(self.v, cross(SPIN, self.r))
    }
    pub fn state(&self) -> State {
        State { r: self.r, v: self.v }
    }

    /// Para onde apontar agora.
    fn steer(&mut self, acc: f64, ve: f64) -> V3 {
        let out = unit(self.r);
        let n = self.target.n;
        let along = unit(cross(n, out));
        if self.stage == 0 {
            let air = self.airspeed();
            let up = self.up();
            // Para o lado em que a órbita vai, já tirando a velocidade que sobra fora do plano.
            let side = unit(add(along, scale(n, (-dot(self.v, n) / 2.5).clamp(-0.5, 0.5))));
            let (start, over) = (8.0, 14.0);
            if self.t < start {
                return up;
            }
            let a = if self.t < start + over {
                self.kick * (self.t - start) / over
            } else {
                // Curva por gravidade: o nariz segue o vento relativo.
                let s = unit(air);
                dot(s, up).clamp(-1.0, 1.0).acos().to_degrees().clamp(self.kick * 0.5, 80.0)
            };
            let a = a.to_radians();
            return unit(add(scale(up, a.cos()), scale(side, a.sin())));
        }
        // Daí em diante, malha fechada: chega à altura e ao plano com a velocidade vertical em zero.
        let (rm, vr, vt) = (norm(self.r), dot(self.v, out), dot(self.v, along));
        let mu = Body::Earth.mu();
        let (rp, ra) = (Body::Earth.radius() + self.target.pe, Body::Earth.radius() + self.target.ap.max(self.target.pe));
        let want = (2.0 * mu * ra / (rp * (rp + ra))).sqrt();
        let gain = (want - vt).max(0.0) * 1000.0 / (1.0 - self.lift * self.lift).sqrt().max(0.3);
        let tgo = (ve / acc * (1.0 - (-gain / ve).exp())).max(1.0);
        let g = (mu / (rm * rm) - vt * vt / rm) * 1000.0;
        let solve = |x: f64, v: f64| 6000.0 * (x - v * tgo) / (tgo * tgo) + 2000.0 * v / tgo;
        if tgo > 6.0 {
            self.lift = ((solve(rp - rm, vr) + g) / acc).clamp(-0.6, 0.88);
        }
        let yaw = if tgo > 6.0 { (solve(-dot(self.r, n), dot(self.v, n)) / acc).clamp(-0.4, 0.4) } else { 0.0 };
        let fwd = (1.0 - self.lift * self.lift - yaw * yaw).max(0.05).sqrt();
        unit(add(scale(along, fwd), add(scale(out, self.lift), scale(n, yaw))))
    }

    pub fn step(&mut self, dt: f64) {
        if matches!(self.phase, Phase::Pad | Phase::Lost) {
            return self.wait(self.ms + dt * 1000.0);
        }
        let (_, _, h) = self.place();
        // Estágio vazio: solta e, 3 s depois, acende o seguinte.
        if self.phase == Phase::Climb && !self.lit && self.t >= self.next_at && self.stage + 1 < self.l.stages.len() {
            self.stage += 1;
            self.prop = self.l.stages[self.stage].prop_kg;
            self.lit = !self.no_second;
            if self.no_second {
                self.next_at = f64::MAX;
            }
        }
        if self.fairing && h > 112.0 {
            self.fairing = false;
        }
        let a = air(h * 1000.0);
        let va = scale(self.airspeed(), 1000.0);
        let s = norm(va);
        (self.mach, self.q) = (s / a.sound, 0.5 * a.rho * s * s);
        let m = self.mass();
        let st = self.l.stages[self.stage].clone();
        self.thrust = 0.0;
        let mut dt = dt;
        if self.lit {
            let (full, isp) = st.at(a.p);
            let full = if self.lost_engine() { full * (1.0 - 1.0 / if st.engines > 1 { st.engines as f64 } else { 9.0 }) } else { full };
            self.thrust = full.min(THROTTLE_G * m);
            let ve = isp * G0;
            let aim = self.steer(self.thrust / m, ve);
            // Vira no máximo 5° por segundo: o foguete é comprido e pesado.
            let (c, max) = (dot(self.nose, aim).clamp(-1.0, 1.0), 5f64.to_radians() * dt);
            self.nose = if c >= max.cos() { aim } else {
                let side = unit(sub(aim, scale(self.nose, c)));
                add(scale(self.nose, max.cos()), scale(side, max.sin()))
            };
            let flow = self.thrust / ve;
            if self.stage > 0 {
                // No último passo, só o tempo que falta para a velocidade certa.
                let (rm, along) = (norm(self.r), unit(cross(self.target.n, self.r)));
                let mu = Body::Earth.mu();
                let ra = Body::Earth.radius() + self.target.ap.max(self.target.pe);
                let want = (2.0 * mu * ra / (rm * (rm + ra.max(rm)))).sqrt();
                let left = (want - dot(self.v, along)) * 1000.0 / (self.thrust / m * dot(self.nose, along).max(0.1));
                if left <= dt {
                    dt = left.max(0.0);
                    (self.lit, self.phase) = (false, Phase::Orbit);
                }
            }
            self.prop -= flow * dt;
            if self.prop <= 0.0 {
                self.prop = 0.0;
                self.lit = false;
                self.next_at = self.t + 3.0;
            }
        }
        let area = st.cd_area(&self.l) * mach_factor(self.mach);
        let drag = if s > 1.0 { scale(va, -0.5 * a.rho * s * area / m) } else { [0.0; 3] };
        self.felt = add(scale(self.nose, self.thrust / m), drag);
        let (mut f, mut g) = (scale(self.felt, 1e-3), accel(self.r, self.ms, None));
        if self.t < 4.0 && h * 1000.0 - self.site.elev < 0.5 && dot(add(f, g), self.up()) < 0.0 {
            // Ainda sem força para sair: a rampa segura.
            (f, g) = ([0.0; 3], cross(SPIN, self.v));
        }
        let v = add(self.v, scale(add(f, g), dt));
        self.r = add(self.r, scale(add(self.v, v), dt / 2.0));
        self.v = v;
        self.t += dt;
        self.ms += dt * 1000.0;
        if self.t > 5.0 && self.place().2 < self.site.elev.min(0.0) / 1000.0 {
            self.phase = Phase::Lost;
            self.thrust = 0.0;
            self.lit = false;
        }
    }

    fn lost_engine(&self) -> bool {
        self.engine_out && self.stage == 0 && self.t > 70.0
    }
    /// Motores acesos, se o lançador diz quantos tem.
    pub fn engines_lit(&self) -> Option<u8> {
        let n = self.l.stages[self.stage].engines;
        (n > 0).then(|| if self.lit { n - (self.lost_engine() && n > 1) as u8 } else { 0 })
    }

    pub fn orbit(&self) -> Elements {
        elements(&self.state(), Body::Earth)
    }
}

impl LaunchStage {
    /// Empuxo máximo (N) e impulso específico (s) com a pressão do ar `p`, Pa.
    pub fn at(&self, p: f64) -> (f64, f64) {
        let isp = self.isp_s + (self.isp_sl - self.isp_s) * (p / 101_325.0).min(1.0);
        (self.thrust_n * isp / self.isp_s, isp)
    }
    fn cd_area(&self, l: &Launcher) -> f64 {
        l.cd * std::f64::consts::PI * l.diameter_m.powi(2) / 4.0
    }
}

pub fn place(r: V3, ms: f64) -> (f64, f64, f64) {
    let (s, c) = gmst(ms).sin_cos();
    geodetic([c * r[0] + s * r[1], -s * r[0] + c * r[1], r[2]])
}

/// Onde cai o que se soltou em `s`, com o arrasto de um tubo vazio: latitude e longitude.
fn falls(s: State, ms: f64, kg_m2: f64) -> Option<(f64, f64)> {
    let (mut s, mut t) = (s, ms);
    for _ in 0..6000 {
        let (la, lo, h) = place(s.r, t);
        if h <= 0.0 {
            return Some((la, lo));
        }
        if h > 2000.0 {
            return None;
        }
        let va = sub(s.v, cross(SPIN, s.r));
        let dt = if h > 90.0 { 2.0 } else { 0.25 };
        // Implícito: na reentrada o arrasto cresce depressa.
        let k = 0.5 * air(h * 1000.0).rho * norm(va) * 1000.0 / kg_m2 * dt;
        let g = scale(accel(s.r, t, None), dt);
        let w = sub(s.v, va);
        let v = add(w, scale(add(va, g), 1.0 / (1.0 + k)));
        s = State { r: add(s.r, scale(add(s.v, v), dt / 2.0)), v };
        t += dt * 1000.0;
    }
    None
}

#[derive(Clone, Debug, Serialize)]
pub struct Mark {
    pub t: f64,
    pub code: &'static str,
    /// km.
    pub alt: f64,
    /// Inercial, km/s.
    pub v: f64,
}

/// Subida prevista, para a tela de planejamento.
#[derive(Clone, Debug, Serialize)]
pub struct Climb {
    pub kick: f64,
    pub ok: bool,
    /// (s, km, km/s inercial, latitude, longitude, g, km/s em relação ao chão).
    pub points: Vec<(f64, f64, f64, f64, f64, f64, f64)>,
    pub marks: Vec<Mark>,
    /// Onde caem o primeiro estágio e a coifa.
    pub drops: Vec<(&'static str, f64, f64)>,
    pub max_q: f64,
    pub max_g: f64,
    /// Propelente que sobra no último estágio: kg e m/s.
    pub left_kg: f64,
    pub left_dv: f64,
    pub mass: f64,
    pub thrust_weight: f64,
    pub pe: f64,
    pub ap: f64,
    pub inc: f64,
}

/// Voa a subida inteira com uma curva inicial dada.
pub fn fly(mut a: Ascent, dt: f64, full: bool) -> Climb {
    let mass = a.mass();
    let sea = a.l.stages[0].thrust_n * a.l.stages[0].isp_sl / a.l.stages[0].isp_s;
    let mut c = Climb { kick: a.kick, ok: false, points: vec![], marks: vec![], drops: vec![], max_q: 0.0, max_g: 0.0, left_kg: 0.0, left_dv: 0.0, mass, thrust_weight: sea / (mass * G0), pe: 0.0, ap: 0.0, inc: 0.0 };
    a.ignite();
    let mark = |c: &mut Climb, a: &Ascent, code| c.marks.push(Mark { t: a.t, code, alt: a.place().2, v: norm(a.v) });
    mark(&mut c, &a, "Liftoff");
    let mut next = 0.0;
    let mut q_at = (0.0, 0.0);
    while a.phase == Phase::Climb && a.t < 1500.0 {
        let (lit, fairing, stage) = (a.lit, a.fairing, a.stage);
        a.step(dt);
        if a.q > q_at.0 {
            q_at = (a.q, a.t);
        }
        c.max_g = c.max_g.max(norm(a.felt) / G0);
        // Caindo com o último estágio vazio: não vai chegar.
        if a.prop <= 0.0 && a.stage + 1 == a.l.stages.len() {
            break;
        }
        if full {
            if a.stage > stage {
                mark(&mut c, &a, "StageIgnition");
                let st = &a.l.stages[stage];
                if let Some((la, lo)) = falls(a.state(), a.ms, st.dry_kg / st.cd_area(&a.l) / 2.0) {
                    c.drops.push(("stage", la, lo));
                }
            } else if lit && !a.lit && a.phase == Phase::Climb {
                mark(&mut c, &a, "Burnout");
            }
            if fairing && !a.fairing {
                mark(&mut c, &a, "Fairing");
                if let Some((la, lo)) = falls(a.state(), a.ms, 40.0) {
                    c.drops.push(("fairing", la, lo));
                }
            }
            if a.t >= next {
                next += 4.0;
                let (la, lo, h) = a.place();
                c.points.push((a.t, h, norm(a.v), la, lo, norm(a.felt) / G0, norm(a.airspeed())));
            }
        }
    }
    let e = a.orbit();
    (c.pe, c.ap, c.inc, c.max_q) = (e.pe, if e.ap.is_finite() { e.ap } else { 1e9 }, e.inc, q_at.0);
    c.ok = a.phase == Phase::Orbit && e.pe > a.target.pe - 25.0;
    c.left_kg = a.prop;
    let end = a.mass();
    c.left_dv = a.l.stages[a.stage].isp_s * G0 * (end / (end - a.prop)).ln();
    if full {
        c.marks.push(Mark { t: q_at.1, code: "MaxQ", alt: c.points.iter().min_by(|x, y| (x.0 - q_at.1).abs().total_cmp(&(y.0 - q_at.1).abs())).map_or(0.0, |p| p.1), v: 0.0 });
        let end = if c.ok { "Orbit" } else { "Lost" };
        mark(&mut c, &a, end);
        c.marks.sort_by(|x, y| x.t.total_cmp(&y.t));
        let (la, lo, h) = a.place();
        c.points.push((a.t, h, norm(a.v), la, lo, norm(a.felt) / G0, norm(a.airspeed())));
    }
    c
}

/// Procura a curva inicial que deixa mais propelente, e voa com ela.
pub fn plan(l: &Launcher, payload: f64, site: Site, target: Target, ms: f64) -> Climb {
    let run = |kick: f64| fly(Ascent::new(l.clone(), payload, site, target, kick, ms), 0.2, false);
    // Sem chegar, vale quem passou mais perto da velocidade certa.
    let score = |c: &Climb| if c.ok { c.left_kg } else { -1e6 + c.pe.max(-6000.0) };
    let best = |ks: &mut dyn Iterator<Item = f64>| ks.map(|k| (k, score(&run(k)))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
    let k = best(&mut (1..=16).map(|i| i as f64));
    let k = best(&mut (-4..=4).map(|i| (k + i as f64 * 0.2).max(0.3)));
    fly(Ascent::new(l.clone(), payload, site, target, k, ms), 0.05, true)
}

/// Hora de lançar, a partir de `from`, para o plano da órbita conter a direção `d(hora)`.
pub fn window(site: Site, inc: f64, from: f64, d: &dyn Fn(f64) -> V3) -> f64 {
    let off = |ms: f64| dot(plane_from(site, inc, ms), unit(d(ms)));
    let step = 4.0 * 60_000.0;
    let mut best = (f64::MAX, from);
    let mut i = 0.0;
    while i < 361.0 {
        let (a, b) = (from + i * step, from + (i + 1.0) * step);
        let (x, y) = (off(a), off(b));
        if x * y <= 0.0 {
            let (mut lo, mut hi) = (a, b);
            for _ in 0..30 {
                let m = (lo + hi) / 2.0;
                if off(m) * x > 0.0 { lo = m } else { hi = m }
            }
            return (lo + hi) / 2.0;
        }
        if x.abs() < best.0 {
            best = (x.abs(), a);
        }
        i += 1.0;
    }
    // O destino passa mais ao norte do que a órbita alcança: o momento em que fica mais perto.
    best.1
}

/// Estado depois de `s` segundos sem motor.
pub fn coast(s: &State, ms: f64, secs: f64) -> State {
    advance(s, ms, ms + secs * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: f64 = 1_797_422_400_000.0;
    const CLA: Site = Site { lat: -2.3733, lon: -44.3964, elev: 40.0 };
    const CAPE: Site = Site { lat: 28.5623, lon: -80.5774, elev: 3.0 };

    #[test]
    fn chega_a_orbita_pedida() {
        let l = launchers();
        for (i, payload, site, inc, pe, ap) in [(0, 5.2, CLA, 97.4, 500.0, 500.0), (0, 175.0, CLA, 97.5, 520.0, 520.0), (0, 600.0, CAPE, 28.5, 200.0, 200.0), (1, 3540.0, CLA, 28.5, 200.0, 200.0), (1, 6450.0, CAPE, 28.5, 300.0, 300.0), (1, 3600.0, CLA, 6.0, 250.0, 35_786.0), (2, 18_000.0, CLA, 10.0, 250.0, 250.0)] {
            let n = plane_from(site, inc, T);
            let c = plan(&l[i], payload, site, Target { n, pe, ap }, T);
            println!("{i} {payload} inc {inc}: kick {:.1} ok {} pe {:.1} ap {:.1} inc {:.2} sobra {:.0} kg {:.0} m/s q {:.0} kPa g {:.1} T/W {:.2} t {:.0}", c.kick, c.ok, c.pe, c.ap, c.inc, c.left_kg, c.left_dv, c.max_q / 1000.0, c.max_g, c.thrust_weight, c.points.last().unwrap().0);
            for m in &c.marks { println!("   {:6.1} {:14} {:.1} km {:.2} km/s", m.t, m.code, m.alt, m.v) }
            println!("   {:?}", c.drops);
            assert!(c.ok, "{payload}");
            assert!((c.pe - pe).abs() < 15.0 && (c.ap - ap).abs() < 15.0 + ap * 0.01 && (c.inc - inc).abs() < 0.2);
            assert!(c.left_dv > 100.0 && c.max_q < 60_000.0);
            assert_eq!(c.drops.len(), 2);
        }
    }

    #[test]
    fn pesado_demais_nao_chega() {
        let c = plan(&launchers()[0], 2500.0, CAPE, Target { n: plane_from(CAPE, 28.6, T), pe: 300.0, ap: 300.0 }, T);
        assert!(!c.ok);
    }

    #[test]
    fn a_rampa_gira_com_a_terra() {
        let s = site_state(CLA, T);
        let (la, lo, h) = place(s.r, T);
        assert!((la - CLA.lat).abs() < 1e-6 && (lo - CLA.lon).abs() < 1e-6 && (h - 0.04).abs() < 1e-3);
        assert!((norm(s.v) - 0.465).abs() < 0.002);
    }

    #[test]
    fn janela_poe_a_lua_no_plano() {
        let d = |ms: f64| crate::astro::moon(ms + 4.0 * crate::astro::DAY);
        let t = window(CLA, 30.0, T, &d);
        assert!(t >= T && t < T + 1.01 * 86_400_000.0);
        assert!(dot(plane_from(CLA, 30.0, t), unit(d(t))).abs() < 1e-3);
    }
}
