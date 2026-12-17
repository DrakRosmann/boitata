//! Volta para casa: a queima que tira da órbita, a atmosfera e os paraquedas.
//!
//! A cápsula é um ponto com arrasto e um pouco de sustentação, que ela aponta girando em torno do
//! próprio eixo. A mesma conta serve à física do simulador, ao piloto automático dele e à previsão de
//! pouso que a estação mostra.

use crate::adcs::Quat;
use crate::ascent::place;
use crate::astro::{self, accel, propagate, unit, Body, State};
use crate::geo;
use crate::orbit::OMEGA;
use crate::physics::{add, air, cross, dot, norm, scale, sub, wind_at, WindLayer, G0, V3};
use crate::profile::{Capsule, Recovery};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Altura em que a atmosfera começa a contar, km.
pub const EDGE: f64 = 122.0;
/// Ponto mais baixo da órbita depois da queima de volta, km: define o ângulo de entrada.
pub const DIP: f64 = 45.0;
/// Inclinação com que se planeja, rad: sobra sustentação para encurtar e para esticar.
pub const NOMINAL: f64 = 1.0;
const SPIN: V3 = [0.0, 0.0, OMEGA];

/// Áreas de pouso no mar. O nome de cada uma fica na interface.
pub const ZONES: [(&str, f64, f64); 14] = [
    ("santos", -26.0, -42.0),
    ("natal", -4.0, -31.0),
    ("golfo", 26.0, -90.0),
    ("florida", 29.5, -77.0),
    ("california", 30.0, -121.0),
    ("chile", -32.0, -77.0),
    ("portugal", 38.0, -14.0),
    ("perth", -31.0, 110.0),
    ("japao", 32.0, 146.0),
    ("mocambique", -28.0, 39.0),
    ("havai", 17.0, -160.0),
    ("arabico", 14.0, 64.0),
    ("fiji", -24.0, 173.0),
    ("cabo", -38.0, 10.0),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub lat: f64,
    pub lon: f64,
}

/// Velocidade em relação ao ar, km/s.
pub fn airspeed(s: &State) -> V3 {
    sub(s.v, cross(SPIN, s.r))
}

/// Calor no escudo, kW/m² (Sutton e Graves, com o raio do nariz do escudo).
pub fn heating(rho: f64, v: f64, diameter_m: f64) -> f64 {
    1.7415e-4 * (rho / (diameter_m * 1.2)).sqrt() * v.powi(3) / 1000.0
}

/// Inclinação da sustentação para uma atitude, rad.
pub fn bank(q: Quat, s: &State) -> f64 {
    let level = Quat::look(scale(airspeed(s), -1.0), scale(s.r, -1.0));
    -level.inv().then(q).angles()[0]
}

/// Desaceleração pelo ar, m/s²: arrasto e sustentação. `lift`, para que lado ela puxa.
fn drag(c: &Capsule, mass: f64, rho: f64, va: V3, cloth: f64) -> f64 {
    0.5 * rho * dot(va, va) * 1e6 * (c.cd * PI * c.diameter_m.powi(2) / 4.0 + cloth) / mass
}

/// Um passo de `dt` s. Arrasto implícito: no paraquedas e na parte densa ele domina.
fn fall(c: &Capsule, mass: f64, s: &State, ms: f64, lift: V3, ld: f64, cloth: f64, wind: V3, dt: f64) -> (State, V3) {
    let va = sub(airspeed(s), wind);
    let v = norm(va);
    let rho = air(place(s.r, ms).2 * 1000.0).rho;
    let d = drag(c, mass, rho, va, cloth);
    let side = scale(lift, d * ld * 1e-3 * dt);
    let k = if v > 0.0 { d / (v * 1000.0) * dt } else { 0.0 };
    let carried = sub(s.v, va);
    let free = add(add(va, scale(accel(s.r, ms, None), dt)), side);
    let after = scale(free, 1.0 / (1.0 + k));
    let nv = add(carried, after);
    let felt = scale(sub(sub(nv, s.v), scale(accel(s.r, ms, None), dt)), 1000.0 / dt);
    (State { r: add(s.r, scale(add(s.v, nv), dt / 2.0)), v: nv }, felt)
}

/// Para que lado puxa a sustentação com a inclinação `bank`.
fn lift_dir(s: &State, bank: f64) -> V3 {
    let va = unit(airspeed(s));
    let up = unit(sub(s.r, scale(va, dot(s.r, va))));
    add(scale(up, bank.cos()), scale(cross(va, up), bank.sin()))
}

/// Pouso previsto: onde, quando e a maior força no caminho.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Splash {
    pub lat: f64,
    pub lon: f64,
    /// ms Unix.
    pub t: f64,
    /// g.
    pub max_g: f64,
}

/// Desce dali até o mar com a inclinação constante. `None`: não entra na atmosfera.
pub fn predict(c: &Capsule, rec: &Recovery, mass: f64, s: &State, ms: f64, bank: f64) -> Option<Splash> {
    let (mut s, mut t) = (*s, ms);
    if place(s.r, t).2 > EDGE + 5.0 {
        let e = astro::elements(&s, Body::Earth);
        if e.pe > 85.0 {
            return None;
        }
        let path = propagate(&s, t, t + 6.0 * 3_600_000.0, None, |p| place(p.r, p.t).2 < EDGE);
        let p = path.last()?;
        (s, t) = (p.state(), p.t);
    }
    let mut max_g = 0.0_f64;
    for _ in 0..6000 {
        let (lat, lon, h) = place(s.r, t);
        if h <= 0.0 {
            return Some(Splash { lat, lon, t, max_g });
        }
        // Escapou de novo: não volta nesta passagem.
        if h > EDGE + 40.0 {
            return None;
        }
        let m = h * 1000.0;
        let cloth = if m < rec.main_alt { c.main.cda() } else if m < rec.drogue_alt { c.drogue.cda() } else { 0.0 };
        let dt = if cloth > 0.0 { 2.0 } else { 1.0 };
        let (n, felt) = fall(c, mass, &s, t, lift_dir(&s, bank), if cloth > 0.0 { 0.0 } else { c.ld }, cloth, [0.0; 3], dt);
        if cloth == 0.0 {
            max_g = max_g.max(norm(felt) / G0);
        }
        (s, t) = (n, t + dt * 1000.0);
    }
    None
}

/// Quanto o ponto `got` passou de `want` no sentido do voo, e quanto caiu à direita, km.
pub fn miss(want: Spot, got: Spot, s: &State, ms: f64) -> (f64, f64) {
    let here = place(s.r, ms);
    let (d, b) = geo::dist_bearing((want.lat, want.lon), (got.lat, got.lon));
    // Rumo do voo em cima do alvo: quem está perto dele usa a própria velocidade.
    let (far, to) = geo::dist_bearing((want.lat, want.lon), (here.0, here.1));
    let track = if far > 60_000.0 { to + 180.0 } else { heading(s, ms) };
    let a = (b - track).to_radians();
    (d * a.cos() / 1000.0, d * a.sin() / 1000.0)
}

/// Rumo em relação ao chão, graus.
fn heading(s: &State, ms: f64) -> f64 {
    let (la, lo, _) = place(s.r, ms);
    let n = State { r: add(s.r, scale(airspeed(s), 1.0)), v: s.v };
    let (lb, lc, _) = place(n.r, ms);
    geo::dist_bearing((la, lo), (lb, lc)).1
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Return {
    /// Meio da queima, ms Unix, e Δv inercial, km/s.
    pub t: f64,
    pub dv: V3,
    pub zone: usize,
    /// O que falta para passar em cima, km: a sustentação cobre.
    pub off: f64,
}

/// Escolhe a hora de frear para cair numa das áreas de pouso, a partir de uns minutos depois de `from`.
pub fn plan(c: &Capsule, rec: &Recovery, mass: f64, s: &State, from: f64) -> Option<Return> {
    let path = propagate(s, from, from + 36.0 * 3_600_000.0, None, |_| false);
    let after = |t: f64| {
        let p = astro::at(&path, t).state();
        let dv = astro::raise(&p, DIP, Body::Earth);
        (p, dv, State { r: p.r, v: add(p.v, dv) })
    };
    // Uma volta de referência: quanto tempo e quantos graus à frente ela cai.
    let (p, _, gone) = after(from);
    let ref_fall = predict(c, rec, mass, &gone, from, NOMINAL)?;
    let n = unit(cross(p.r, p.v));
    let (la, lo) = (ref_fall.lat.to_radians(), ref_fall.lon.to_radians() + crate::orbit::gmst(ref_fall.t));
    let end = [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()];
    let here = unit(p.r);
    let angle = dot(cross(here, end), n).atan2(dot(here, end)).rem_euclid(2.0 * PI);
    let wait = ref_fall.t - from;
    // Cada passagem perto de uma área, pela conta rápida.
    let mut near: Vec<(f64, f64, usize)> = vec![];
    let mut last = [(f64::MAX, f64::MAX); ZONES.len()];
    let mut t = from + 600_000.0;
    while t < path.last()?.t {
        let p = astro::at(&path, t);
        let (u, n) = (unit(p.r), unit(cross(p.r, p.v)));
        let d = add(scale(u, angle.cos()), scale(cross(n, u), angle.sin()));
        let (lat, lon, _) = place(scale(d, 6378.0), t + wait);
        for (i, z) in ZONES.iter().enumerate() {
            let off = geo::dist_bearing((lat, lon), (z.1, z.2)).0 / 1000.0;
            let (a, b) = last[i];
            if b < a && b < off && b < 330.0 {
                near.push((t - 20_000.0, b, i));
            }
            last[i] = (b, off);
        }
        t += 20_000.0;
    }
    // Acerta a hora na conta inteira: a altura do chão muda com a latitude, e muda bastante o alcance.
    let refine = |mut t: f64, zone: usize| {
        let want = Spot { lat: ZONES[zone].1, lon: ZONES[zone].2 };
        for _ in 0..8 {
            let (p, dv, gone) = after(t);
            let fall = |b: f64| predict(c, rec, mass, &gone, t, b);
            let got = fall(NOMINAL)?;
            let look = got.t - 1_100_000.0;
            let end = astro::advance(&p, t, look);
            let off = |p: Splash| miss(want, Spot { lat: p.lat, lon: p.lon }, &end, look);
            let (long, side) = off(got);
            if long.abs() < 3.0 {
                // O lado em que se inclina é trocado no caminho: vale o meio entre os dois.
                return (t > from + 600_000.0).then_some(Return { t, dv, zone, off: ((side + off(fall(-NOMINAL)?).1) / 2.0).abs() });
            }
            t -= long * 0.77 / 7.3 * 1000.0;
        }
        None
    };
    // De dia é mais fácil achar a cápsula no mar: à noite só se o dia não servir.
    let cost = |r: &Return| {
        let site = crate::planner::Site { lat: ZONES[r.zone].1, lon: ZONES[r.zone].2, elev: 0.0 };
        let ms = r.t + wait;
        let up = unit(crate::ascent::site_state(site, ms).r);
        r.off + if dot(up, unit(astro::position(Body::Sun, ms))) > 0.15 { 0.0 } else { 100.0 }
    };
    let mut best: Option<Return> = None;
    for (t, _, zone) in near {
        let Some(r) = refine(t, zone) else { continue };
        if best.is_none_or(|b| cost(&r) < cost(&b)) {
            best = Some(r);
        }
        // A primeira passagem boa serve: ninguém espera um dia por cinco quilômetros.
        if cost(&r) < 60.0 {
            break;
        }
    }
    best
}

/// A cápsula sem o módulo de serviço, da borda da atmosfera até o mar.
#[derive(Clone, Debug)]
pub struct Reentry {
    pub c: Capsule,
    pub mass: f64,
    /// Força sentida, m/s², no referencial inercial.
    pub felt: V3,
    /// kW/m² agora, kJ/m² no total, e °C na face do escudo.
    pub flux: f64,
    pub load: f64,
    pub shield: f64,
    pub max_g: f64,
    pub max_flux: f64,
    /// Quanto cada jogo de paraquedas já abriu, de 0 a 1.
    pub open: [f64; 2],
    /// Comandos do computador de bordo, e o que falha de propósito.
    pub cmd: [bool; 2],
    pub stuck: [bool; 2],
    /// Segundos com o lado errado no calor.
    wrong: f64,
    pub end: Option<End>,
    look: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// Na água: onde, e com que velocidade vertical, m/s.
    Water(Spot, f64),
    Burned,
}

impl Reentry {
    pub fn new(c: Capsule, mass: f64) -> Reentry {
        Reentry { c, mass, felt: [0.0; 3], flux: 0.0, load: 0.0, shield: 20.0, max_g: 0.0, max_flux: 0.0, open: [0.0; 2], cmd: [false; 2], stuck: [false; 2], wrong: 0.0, end: None, look: 0.0 }
    }
    /// Pendurada: o nariz aponta para cima sozinho.
    pub fn hanging(&self) -> bool {
        self.open[0] > 0.0 || self.open[1] > 0.0
    }
    /// Principais abertos; com a falha, um fica enrolado.
    pub fn mains(&self) -> u8 {
        if self.open[1] > 0.5 { self.c.mains - (self.stuck[1] && self.c.mains > 1) as u8 } else { 0 }
    }

    /// Anda `dt` segundos com a atitude `q`.
    pub fn step(&mut self, s: &mut State, ms: &mut f64, q: Quat, wind: &[WindLayer], dt: f64) {
        let n = (dt / 0.05).ceil().max(1.0) as usize;
        let h = dt / n as f64;
        for _ in 0..n {
            if let Some(End::Water(at, _)) = self.end {
                // Boiando: gira com a Terra.
                *ms += h * 1000.0;
                *s = crate::ascent::site_state(crate::planner::Site { lat: at.lat, lon: at.lon, elev: 0.0 }, *ms);
                self.felt = scale(unit(s.r), G0);
                self.flux = 0.0;
                continue;
            }
            let (lat, lon, alt) = place(s.r, *ms);
            if alt <= 0.0 {
                let down = -dot(airspeed(s), unit(s.r)) * 1000.0;
                self.end = Some(End::Water(Spot { lat, lon }, down));
                continue;
            }
            for i in 0..2 {
                if self.cmd[i] && !(i == 0 && self.stuck[0]) {
                    // Abre aos poucos, com a boca amarrada: menos tranco.
                    self.open[i] = (self.open[i] + h / [4.0, 9.0][i]).min(1.0);
                }
            }
            let whole = |x: f64| x * x;
            let some = if self.stuck[1] { 1.0 - 1.0 / self.c.mains.max(2) as f64 } else { 1.0 };
            let main = whole(self.open[1]) * self.c.main.cda() * some;
            // Os de frenagem saem para puxar os principais.
            let cloth = main + if self.open[1] > 0.0 { 0.0 } else { whole(self.open[0]) * self.c.drogue.cda() };
            let w = if alt < 30.0 {
                let (e, n) = wind_at(wind, alt * 1000.0);
                let up = unit(s.r);
                let east = unit(cross([0.0, 0.0, 1.0], up));
                scale(add(scale(east, e), scale(cross(up, east), n)), 1e-3)
            } else {
                [0.0; 3]
            };
            let va = unit(airspeed(s));
            let off = dot(q.out([-1.0, 0.0, 0.0]), va).clamp(-1.0, 1.0).acos();
            let lift = q.out([0.0, 0.0, -1.0]);
            let lift = unit(sub(lift, scale(va, dot(lift, va))));
            let (next, felt) = fall(&self.c, self.mass, s, *ms, lift, if self.hanging() { 0.0 } else { self.c.ld * off.cos().max(0.0) }, cloth, w, h);
            let rho = air(alt * 1000.0).rho;
            self.flux = heating(rho, norm(airspeed(s)) * 1000.0, self.c.diameter_m);
            self.load += self.flux * h;
            // A face irradia o que recebe, com um pouco de atraso.
            let target = (self.flux * 1000.0 / (0.85 * 5.67e-8)).powf(0.25) - 273.15;
            self.shield += (target.max(15.0) - self.shield) * (h / if target > self.shield { 4.0 } else { 60.0 }).min(1.0);
            (*s, self.felt) = (next, felt);
            let g = norm(felt) / G0;
            self.max_g = self.max_g.max(g);
            self.max_flux = self.max_flux.max(self.flux);
            self.wrong = if self.flux > 150.0 && off > 0.9 { self.wrong + h } else { 0.0 };
            if self.wrong > 6.0 {
                self.end = Some(End::Burned);
            }
            *ms += h * 1000.0;
        }
    }

    /// Guiagem do piloto automático: a inclinação que faz cair no alvo.
    pub fn guide(&mut self, rec: &Recovery, s: &State, ms: f64, want: Spot, now: f64, dt: f64) -> f64 {
        self.look -= dt;
        if self.look > 0.0 || norm(airspeed(s)) < 0.7 {
            return now;
        }
        self.look = 2.0;
        let (mut b, side) = (now.abs().clamp(0.1, 2.9), if now < 0.0 { -1.0 } else { 1.0 });
        let f = |b: f64| predict(&self.c, rec, self.mass, s, ms, b).map(|p| miss(want, Spot { lat: p.lat, lon: p.lon }, s, ms));
        let Some((long, _)) = f(b * side) else { return 2.6 * side };
        // Curta: estica com a sustentação para cima. Longa: vira de lado.
        let slope = f((b + 0.08) * side).map_or(-1.0, |x| (x.0 - long) / 0.08).min(-1.0);
        b = (b - (long / slope).clamp(-0.4, 0.4)).clamp(0.05, 2.9);
        let Some((_, off)) = f(b * side) else { return b * side };
        // Troca de lado quando dali o outro já dá um erro bem menor: poucas trocas, cada vez mais justas.
        if off.abs() > 1.5 && f(-b * side).is_some_and(|o| o.1.abs() < off.abs() * 0.5) { -b * side } else { b * side }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::presets;

    const T: f64 = 1_797_422_400_000.0;

    fn setup() -> (Capsule, Recovery, f64, State) {
        let p = presets().into_iter().find(|p| p.0 == "capsula").unwrap().1;
        let r = 6378.137 + 420.0;
        let (i, v) = (51.6_f64.to_radians(), (Body::Earth.mu() / r).sqrt());
        (p.space.capsule.unwrap(), p.recovery, p.space.payload_kg, State { r: [r, 0.0, 0.0], v: [0.0, v * i.cos(), v * i.sin()] })
    }

    #[test]
    fn planeja_freia_e_cai_na_area() {
        let (c, rec, mass, s) = setup();
        let r = plan(&c, &rec, mass, &s, T).unwrap();
        assert!(r.off < 90.0 && (0.08..0.15).contains(&norm(r.dv)), "{r:?}");
        let p = astro::advance(&s, T, r.t);
        let mut s = State { r: p.r, v: add(p.v, r.dv) };
        let mut ms = r.t;
        let edge = propagate(&s, ms, ms + 7_200_000.0, None, |p| place(p.r, p.t).2 < EDGE);
        (s, ms) = (edge.last().unwrap().state(), edge.last().unwrap().t);
        let want = Spot { lat: ZONES[r.zone].1, lon: ZONES[r.zone].2 };
        let mut e = Reentry::new(c, mass);
        let wind = crate::simulator::layers((270.0, 5.0));
        let mut b = NOMINAL;
        while e.end.is_none() {
            b = e.guide(&rec, &s, ms, want, b, 0.5);
            let q = Quat::look(scale(airspeed(&s), -1.0), scale(s.r, -1.0)).then(Quat::turn([-b, 0.0, 0.0]));
            assert!((bank(q, &s) - b).abs() < 1e-6);
            let h = place(s.r, ms).2 * 1000.0;
            e.cmd = [h < rec.drogue_alt, h < rec.main_alt];
            e.step(&mut s, &mut ms, q, &wind, 0.5);
        }
        let Some(End::Water(at, v)) = e.end else { panic!("{:?}", e.end) };
        let d = geo::dist_bearing((want.lat, want.lon), (at.lat, at.lon)).0 / 1000.0;
        println!("{} a {d:.1} km, {v:.1} m/s, {:.1} g, {:.0} kW/m², {:.0} MJ/m²", ZONES[r.zone].0, e.max_g, e.max_flux, e.load / 1000.0);
        assert!(d < 15.0 && (5.0..9.0).contains(&v) && (2.5..6.0).contains(&e.max_g) && (200.0..1500.0).contains(&e.max_flux), "{d} {v} {}", e.max_g);
    }

    #[test]
    fn de_nariz_queima_e_em_orbita_nao_cai() {
        let (c, rec, mass, s) = setup();
        assert_eq!(predict(&c, &rec, mass, &s, T, 0.0), None);
        let gone = State { r: s.r, v: add(s.v, astro::raise(&s, DIP, Body::Earth)) };
        let edge = propagate(&gone, T, T + 7_200_000.0, None, |p| place(p.r, p.t).2 < EDGE);
        let (mut s, mut ms) = (edge.last().unwrap().state(), edge.last().unwrap().t);
        let mut e = Reentry::new(c, mass);
        while e.end.is_none() {
            let q = Quat::look(airspeed(&s), scale(s.r, -1.0));
            e.step(&mut s, &mut ms, q, &[], 0.5);
        }
        assert_eq!(e.end, Some(End::Burned));
    }
}
