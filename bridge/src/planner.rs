//! Planejador: voo previsto, dispersão do pouso (Monte Carlo) e alertas.

use crate::geo::{dist_bearing, offset, R_EARTH};
use crate::physics::{add, air, mach_factor, norm, scale, sub, terminal, wind_at, Canopy, Flight, Rail, WindLayer, G0, V3};
use crate::profile::{Kind, Profile};
use crate::Rng;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Site {
    pub lat: f64,
    pub lon: f64,
    /// Acima do nível do mar, m.
    pub elev: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlanEvent {
    pub t: f64,
    /// Nome do evento, igual ao do computador de bordo.
    pub code: &'static str,
    pub alt: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Warning {
    pub id: &'static str,
    /// "warn" ou "crit"
    pub level: &'static str,
    pub value: f64,
    pub limit: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Point {
    pub t: f64,
    pub lat: f64,
    pub lon: f64,
    pub alt: f64,
    pub v: f64,
    pub g: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    pub apogee: f64,
    pub t_apogee: f64,
    pub max_v: f64,
    pub max_mach: f64,
    /// Na subida.
    pub max_q: f64,
    pub max_g: f64,
    /// Velocidade ao sair da rampa, m/s.
    pub rail_speed: f64,
    /// Empuxo/peso médio enquanto está na rampa.
    pub twr: f64,
    pub flight_s: f64,
    pub touchdown_v: f64,
    pub mass: f64,
    pub impulse: f64,
    pub motor_class: String,
    pub landing: (f64, f64),
    pub landing_dist: f64,
    pub landing_bearing: f64,
    pub events: Vec<PlanEvent>,
    pub track: Vec<Point>,
    /// Pousos sorteados.
    pub points: Vec<(f64, f64)>,
    /// Centro da dispersão e raios que contêm 50% e 95% dos pousos, m.
    pub center: (f64, f64),
    pub r50: f64,
    pub r95: f64,
    /// Maior distância da rampa a que um pouso chegou.
    pub max_range: f64,
    /// Só foguete: o mesmo voo se nenhum paraquedas abrir.
    pub ballistic: Option<Ballistic>,
    pub warnings: Vec<Warning>,
}

/// Queda sem paraquedas: até onde o foguete chega de ponta, e com que força.
#[derive(Clone, Debug, Serialize)]
pub struct Ballistic {
    pub impact: (f64, f64),
    pub dist: f64,
    pub bearing: f64,
    pub flight_s: f64,
    /// Velocidade, m/s, massa, kg, e energia no chão, kJ.
    pub v: f64,
    pub mass: f64,
    pub energy_kj: f64,
    pub points: Vec<(f64, f64)>,
    pub center: (f64, f64),
    pub r95: f64,
    pub max_range: f64,
}

struct Run {
    plan: Plan,
    end: (f64, f64), // leste, norte
}

/// Desvios de um voo sorteado.
struct Spread {
    thrust: f64,
    cd: f64,
    tilt: (f64, f64),
    wind_k: f64,
    wind_rot: f64,
}

const NOMINAL: Spread = Spread { thrust: 1.0, cd: 1.0, tilt: (0.0, 0.0), wind_k: 1.0, wind_rot: 0.0 };

fn empty(site: Site) -> Plan {
    let here = (site.lat, site.lon);
    Plan {
        apogee: 0.0, t_apogee: 0.0, max_v: 0.0, max_mach: 0.0, max_q: 0.0, max_g: 0.0, rail_speed: 0.0, twr: 0.0, flight_s: 0.0, touchdown_v: 0.0,
        mass: 0.0, impulse: 0.0, motor_class: String::new(), landing: here, landing_dist: 0.0, landing_bearing: 0.0, events: vec![], track: vec![],
        points: vec![], center: here, r50: 0.0, r95: 0.0, max_range: 0.0, ballistic: None, warnings: vec![],
    }
}

fn spread_wind(wind: &[WindLayer], s: &Spread) -> Vec<WindLayer> {
    wind.iter().map(|l| WindLayer { speed: l.speed * s.wind_k, from: l.from + s.wind_rot, ..*l }).collect()
}

fn fly_rocket(p: &Profile, site: Site, rail: Rail, wind: &[WindLayer], s: &Spread, detail: bool, chutes: bool) -> Run {
    let mut plan = empty(site);
    let w = spread_wind(wind, s);
    // Erro de apontamento em duas direções, somado à inclinação da rampa.
    let (z, a) = (rail.tilt.to_radians(), rail.azimuth.to_radians());
    let (tx, ty) = (z * a.sin() + s.tilt.0.to_radians(), z * a.cos() + s.tilt.1.to_radians());
    let rail = Rail { tilt: tx.hypot(ty).to_degrees(), azimuth: tx.atan2(ty).to_degrees(), ..rail };
    let mut f = Flight::new(p.rocket.clone(), rail, w, site.elev);
    (f.k_thrust, f.k_cd) = (s.thrust, s.cd);
    plan.mass = f.mass();
    let event = |plan: &mut Plan, f: &Flight, code| plan.events.push(PlanEvent { t: f.t, code, alt: f.pos[2] });
    event(&mut plan, &f, "Liftoff");

    let mut twr_sum = (0.0, 0.0);
    let mut apogee: Option<f64> = None;
    let (mut stage, mut lit) = (0, true);
    let mut next = 0.0;
    while !f.landed && f.t < 7200.0 {
        let burning = f.thrust() > 0.0;
        let fast = burning || !f.off_rail || (f.canopy == Canopy::None && f.q() > 500.0);
        let dt = match (detail, fast) {
            (true, true) => 0.005,
            (false, true) => 0.02,
            (_, false) if f.pos[2] > 30_000.0 => 0.2,
            _ => 0.05,
        };
        let on_rail = !f.off_rail;
        f.step(dt);
        if on_rail {
            twr_sum = (twr_sum.0 + f.thrust() / (f.mass() * G0), twr_sum.1 + 1.0);
            if f.off_rail {
                plan.rail_speed = norm(f.vel);
            }
        }
        if lit && !burning && f.ignition.is_some_and(|t0| f.t - t0 > 0.1) {
            lit = false;
            event(&mut plan, &f, "Burnout");
        }
        if f.stage != stage {
            stage = f.stage;
            // O estágio vazio se solta no mesmo passo em que acaba a queima.
            if lit {
                lit = false;
                event(&mut plan, &f, "Burnout");
            }
            event(&mut plan, &f, "Staging");
        }
        if !lit && f.thrust() > 0.0 {
            lit = true;
            event(&mut plan, &f, "StageIgnition");
        }
        let v = norm(f.vel);
        plan.max_v = plan.max_v.max(v);
        plan.max_mach = plan.max_mach.max(f.mach());
        if apogee.is_none() {
            plan.max_q = plan.max_q.max(f.q());
        }
        if f.canopy == Canopy::None && !f.landed {
            plan.max_g = plan.max_g.max(norm(f.felt) / G0);
        }
        if apogee.is_none() && f.off_rail && f.vel[2] <= 0.0 {
            apogee = Some(f.t);
            (plan.apogee, plan.t_apogee) = (f.pos[2], f.t);
            event(&mut plan, &f, "Apogee");
        }
        if let Some(ta) = apogee
            && !f.landed
        {
            let r = &p.recovery;
            if chutes && f.canopy == Canopy::None && f.t - ta >= r.drogue_delay && (r.drogue_alt <= 0.0 || f.pos[2] < r.drogue_alt) {
                f.canopy = Canopy::Drogue;
                event(&mut plan, &f, "DrogueCmd");
            } else if f.canopy == Canopy::Drogue && f.pos[2] < r.main_alt {
                f.canopy = Canopy::Main;
                event(&mut plan, &f, "MainCmd");
            }
            plan.touchdown_v = norm(f.vel);
        }
        if detail && f.t >= next {
            next = f.t + if f.t < 60.0 { 0.1 } else { 1.0 };
            let (lat, lon) = offset(site.lat, site.lon, f.pos[0], f.pos[1]);
            plan.track.push(Point { t: f.t, lat, lon, alt: f.pos[2], v, g: norm(f.felt) / G0 });
        }
    }
    event(&mut plan, &f, "Landed");
    plan.twr = twr_sum.0 / f64::max(twr_sum.1, 1.0);
    plan.flight_s = f.t;
    if !chutes {
        // Aqui interessa a massa que bate no chão.
        plan.mass = f.mass();
    }
    Run { plan, end: (f.pos[0], f.pos[1]) }
}

fn fly_balloon(p: &Profile, site: Site, wind: &[WindLayer], s: &Spread, detail: bool) -> Run {
    let mut plan = empty(site);
    let w = spread_wind(wind, s);
    let b = &p.balloon;
    plan.mass = b.payload_kg;
    plan.events.push(PlanEvent { t: 0.0, code: "Liftoff", alt: 0.0 });
    let (mut t, mut e, mut n, mut h, mut up) = (0.0, 0.0, 0.0, 0.0, true);
    let (dt, rate) = (2.0, b.ascent_rate * s.thrust);
    let burst = b.burst_alt * (2.0 - s.cd);
    let mut next = 0.0;
    let mut v;
    while t < 12.0 * 3600.0 {
        v = if up { rate } else { -terminal(b.payload_kg, b.chute.cda() * s.cd, site.elev + h) };
        let (wu, wv) = wind_at(&w, h);
        e += wu * dt;
        n += wv * dt;
        h += v * dt;
        t += dt;
        plan.max_v = plan.max_v.max(v.abs());
        if up && h >= burst {
            up = false;
            (plan.apogee, plan.t_apogee) = (h, t);
            plan.events.push(PlanEvent { t, code: "Burst", alt: h });
        }
        if detail && t >= next {
            next = t + 20.0;
            let (lat, lon) = offset(site.lat, site.lon, e, n);
            plan.track.push(Point { t, lat, lon, alt: h.max(0.0), v: wu.hypot(wv).hypot(v), g: 1.0 });
        }
        if !up && h <= 0.0 {
            plan.touchdown_v = v.abs();
            break;
        }
    }
    plan.events.push(PlanEvent { t, code: "Landed", alt: 0.0 });
    plan.flight_s = t;
    Run { plan, end: (e, n) }
}

struct Cloud {
    center: (f64, f64),
    r50: f64,
    r95: f64,
    max_range: f64,
    points: Vec<(f64, f64)>,
}

/// Centro e raios de uma nuvem de pousos (leste, norte).
fn cloud(site: Site, ends: Vec<(f64, f64)>) -> Option<Cloud> {
    if ends.is_empty() {
        return None;
    }
    let k = ends.len() as f64;
    let c = ends.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 / k, a.1 + p.1 / k));
    let mut d: Vec<f64> = ends.iter().map(|p| (p.0 - c.0).hypot(p.1 - c.1)).collect();
    d.sort_by(f64::total_cmp);
    Some(Cloud {
        center: offset(site.lat, site.lon, c.0, c.1),
        r50: d[(d.len() - 1) / 2],
        r95: d[(d.len() - 1) * 95 / 100],
        max_range: ends.iter().map(|p| p.0.hypot(p.1)).fold(0.0, f64::max),
        points: ends.iter().map(|p| offset(site.lat, site.lon, p.0, p.1)).collect(),
    })
}

/// Voo nominal e, com `runs > 0`, a dispersão do pouso.
pub fn plan(p: &Profile, site: Site, rail: Rail, wind: &[WindLayer], runs: usize) -> Result<Plan, String> {
    p.check()?;
    let fly = |s: &Spread, detail| match p.kind {
        Kind::Probe => fly_balloon(p, site, wind, s, detail),
        _ => fly_rocket(p, site, rail, wind, s, detail, true),
    };
    if p.kind == Kind::Spacecraft {
        return Err("nave em órbita: use a aba Órbita".into());
    }
    if p.kind == Kind::Rocket {
        // Sem empuxo para sair da rampa não há voo a integrar.
        let f = Flight::new(p.rocket.clone(), rail, vec![], site.elev);
        let peak = p.rocket.stages[0].motor.curve.iter().map(|c| c.1).fold(0.0, f64::max);
        if peak < f.mass() * G0 * 1.05 {
            return Err(format!("o motor não levanta o foguete: empuxo máximo de {peak:.0} N para {:.1} kg", f.mass()));
        }
    }
    let Run { mut plan, end } = fly(&NOMINAL, true);
    plan.landing = offset(site.lat, site.lon, end.0, end.1);
    (plan.landing_dist, plan.landing_bearing) = dist_bearing((site.lat, site.lon), plan.landing);
    if p.kind == Kind::Rocket {
        plan.impulse = p.rocket.stages.iter().map(|s| s.motor.impulse()).sum();
        plan.motor_class = p.rocket.stages.iter().map(|s| s.motor.letter()).collect::<Vec<_>>().join(" + ");
    }

    let mut rng = Rng::new(7);
    let spreads: Vec<Spread> = (0..runs)
        .map(|_| Spread {
            thrust: (1.0 + 0.03 * rng.gauss()).clamp(0.85, 1.15),
            cd: (1.0 + 0.08 * rng.gauss()).clamp(0.7, 1.3),
            tilt: (0.8 * rng.gauss(), 0.8 * rng.gauss()),
            wind_k: (1.0 + 0.2 * rng.gauss()).max(0.0),
            wind_rot: 12.0 * rng.gauss(),
        })
        .collect();
    if let Some(c) = cloud(site, spreads.iter().map(|s| fly(s, false).end).collect()) {
        (plan.center, plan.r50, plan.r95, plan.max_range, plan.points) = (c.center, c.r50, c.r95, c.max_range, c.points);
    }
    if p.kind == Kind::Rocket {
        // O mesmo sorteio, de ponta até o chão.
        let drop = |s: &Spread| fly_rocket(p, site, rail, wind, s, false, false);
        let Run { plan: b, end } = drop(&NOMINAL);
        let impact = offset(site.lat, site.lon, end.0, end.1);
        let (dist, bearing) = dist_bearing((site.lat, site.lon), impact);
        let c = cloud(site, spreads.iter().map(|s| drop(s).end).collect()).unwrap_or(Cloud { center: impact, r50: 0.0, r95: 0.0, max_range: dist, points: vec![] });
        plan.ballistic = Some(Ballistic {
            impact, dist, bearing, flight_s: b.flight_s, v: b.touchdown_v, mass: b.mass, energy_kj: 0.5 * b.mass * b.touchdown_v.powi(2) / 1000.0,
            points: c.points, center: c.center, r95: c.r95, max_range: c.max_range,
        });
    }
    plan.warnings = warnings(p, &plan, rail, wind);
    Ok(plan)
}

fn warnings(p: &Profile, r: &Plan, rail: Rail, wind: &[WindLayer]) -> Vec<Warning> {
    let mut w = vec![];
    let mut add = |on: bool, id, level, value, limit| {
        if on {
            w.push(Warning { id, level, value, limit });
        }
    };
    if p.kind == Kind::Rocket {
        // Regras práticas do foguetemodelismo (NAR/Tripoli): 5:1 de empuxo/peso, uns 15 m/s na
        // saída da rampa e rampa a até 20° da vertical.
        add(r.twr < 5.0, "twr", if r.twr < 3.0 { "crit" } else { "warn" }, r.twr, 5.0);
        add(r.rail_speed < 15.0, "rail_speed", if r.rail_speed < 12.0 { "crit" } else { "warn" }, r.rail_speed, 15.0);
        add(rail.tilt > 20.0, "rail_tilt", "crit", rail.tilt, 20.0);
        // Vento de lado na saída da rampa: ângulo de ataque grande.
        let (u, v) = wind_at(wind, rail.length_m);
        let wind_v = u.hypot(v);
        add(wind_v > 9.0, "surface_wind", "warn", wind_v, 9.0);
        add(r.rail_speed > 0.0 && wind_v / r.rail_speed > 0.3, "crosswind", "warn", (wind_v / r.rail_speed).atan().to_degrees(), 17.0);
        // Abrir o piloto rápido demais rasga o paraquedas.
        if p.recovery.drogue_alt > 0.0 && r.apogee > p.recovery.drogue_alt * 1.2 {
            let a = air(p.recovery.drogue_alt);
            let v = r.track.iter().filter(|q| q.t > r.t_apogee && q.alt > p.recovery.drogue_alt).next_back().map_or(0.0, |q| q.v);
            add(v > a.sound * 1.5, "drogue_speed", "warn", v, a.sound * 1.5);
        }
        add(r.apogee <= p.recovery.main_alt, "main_above_apogee", "crit", p.recovery.main_alt, r.apogee);
    }
    add(r.touchdown_v > 8.0, "touchdown", if r.touchdown_v > 12.0 { "crit" } else { "warn" }, r.touchdown_v, 8.0);
    add(wind.is_empty(), "no_wind", "warn", 0.0, 0.0);
    w
}

/// Pouso previsto a partir de onde o veículo está caindo agora.
///
/// `vz` é a velocidade vertical medida (negativa): dela sai a resistência do paraquedas, e a
/// densidade do ar diz como ela diminui até o chão. Com o principal ainda por abrir, o trecho
/// final usa a velocidade terminal dele.
pub fn predict_landing(pos: (f64, f64), alt: f64, vz: f64, elev: f64, wind: &[WindLayer], main: Option<(f64, f64)>) -> ((f64, f64), f64) {
    let rho0 = air(elev + alt).rho;
    let (mut h, mut e, mut n, mut t) = (alt, 0.0, 0.0, 0.0);
    let dt = (alt / 2000.0).clamp(0.25, 5.0);
    while h > 0.0 && t < 24.0 * 3600.0 {
        let mut v = vz.abs().max(1.0) * (rho0 / air(elev + h).rho).sqrt();
        if let Some((main_alt, main_v)) = main
            && h < main_alt
        {
            v = main_v;
        }
        let (wu, wv) = wind_at(wind, h);
        e += wu * dt;
        n += wv * dt;
        h -= v * dt;
        t += dt;
    }
    (offset(pos.0, pos.1, e, n), t)
}

/// Até onde sobe, em metros sobre a rampa, e em quantos segundos, se o motor não empurrar mais.
pub fn predict_apogee(alt: f64, vel: V3, mass: f64, cda: f64, elev: f64) -> (f64, f64) {
    let (mut h, mut v, mut t) = (alt, vel, 0.0);
    while v[2] > 0.0 && t < 3600.0 {
        let dt = if h > 30_000.0 { 0.2 } else { 0.05 };
        let a = air(elev + h);
        let s = norm(v);
        let k = 0.5 * a.rho * cda * mach_factor(s / a.sound) * s / mass;
        let g = G0 * (R_EARTH / (R_EARTH + elev + h)).powi(2);
        v = scale(add(v, [0.0, 0.0, -g * dt]), 1.0 / (1.0 + k * dt));
        h += v[2] * dt;
        t += dt;
    }
    (h, t)
}

/// Onde e quando bate no chão, e a que velocidade, se nada mais abrir nem acender: posição, altura
/// sobre a rampa, velocidade (leste, norte, cima), massa e Cd·área do corpo.
pub fn predict_impact(pos: (f64, f64), alt: f64, vel: V3, mass: f64, cda: f64, elev: f64, wind: &[WindLayer]) -> ((f64, f64), f64, f64) {
    let (mut p, mut v, mut t) = ([0.0, 0.0, alt], vel, 0.0);
    while p[2] > 0.0 && t < 7200.0 {
        let dt = if p[2] > 30_000.0 { 0.2 } else { 0.05 };
        let a = air(elev + p[2]);
        let (wu, wv) = wind_at(wind, p[2]);
        let rel = sub(v, [wu, wv, 0.0]);
        let s = norm(rel);
        let k = 0.5 * a.rho * cda * mach_factor(s / a.sound) * s / mass;
        let g = G0 * (R_EARTH / (R_EARTH + elev + p[2])).powi(2);
        let free = add(rel, [0.0, 0.0, -g * dt]);
        v = add([wu, wv, 0.0], scale(free, 1.0 / (1.0 + k * dt)));
        p = add(p, scale(v, dt));
        t += dt;
    }
    (offset(pos.0, pos.1, p[0], p[1]), t, norm(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::presets;

    const SITE: Site = Site { lat: -2.3733, lon: -44.3964, elev: 40.0 };
    const RAIL: Rail = Rail { length_m: 5.0, tilt: 3.0, azimuth: 90.0 };

    fn preset(id: &str) -> Profile {
        presets().into_iter().find(|p| p.0 == id).unwrap().1
    }
    fn wind(v: f64) -> Vec<WindLayer> {
        vec![WindLayer { alt: 10.0, speed: v, from: 90.0 }, WindLayer { alt: 12_000.0, speed: v * 3.0, from: 90.0 }]
    }

    #[test]
    fn apogeus_dos_perfis() {
        for (id, lo, hi) in [("modelo", 250.0, 900.0), ("alta_potencia", 1200.0, 2600.0), ("universitario", 2300.0, 4200.0), ("sondagem", 180_000.0, 320_000.0), ("iniciante", 80.0, 500.0), ("dois_estagios", 2500.0, 9000.0), ("sondagem_leve", 30_000.0, 120_000.0)] {
            let r = plan(&preset(id), SITE, Rail { length_m: if id.starts_with("sondagem") { 12.0 } else { 5.0 }, ..RAIL }, &wind(3.0), 0).unwrap();
            println!("{id}: {:.0} m, Mach {:.2}, {:.1} g, rampa {:.1} m/s, T/W {:.1}, pouso a {:.1} m/s, {:.0} s, {:.0} m", r.apogee, r.max_mach, r.max_g, r.rail_speed, r.twr, r.touchdown_v, r.flight_s, r.landing_dist);
            assert!(r.apogee > lo && r.apogee < hi, "{id}: {}", r.apogee);
            assert!(r.touchdown_v < 9.0, "{id}: pouso a {}", r.touchdown_v);
            let codes: Vec<_> = r.events.iter().map(|e| e.code).collect();
            assert!(codes.ends_with(&["Apogee", "DrogueCmd", "MainCmd", "Landed"]), "{id}: {codes:?}");
            assert!(!r.warnings.iter().any(|w| w.level == "crit"), "{id}: {:?}", r.warnings);
            if ["sondagem", "dois_estagios"].contains(&id) {
                assert!(codes.starts_with(&["Liftoff", "Burnout", "Staging", "StageIgnition", "Burnout", "Apogee"]), "{id}: {codes:?}");
            }
        }
    }

    #[test]
    fn dispersao_cresce_com_o_vento() {
        let p = preset("alta_potencia");
        let a = plan(&p, SITE, RAIL, &wind(2.0), 60).unwrap();
        let b = plan(&p, SITE, RAIL, &wind(8.0), 60).unwrap();
        assert!(b.r95 > a.r95 && a.r95 > a.r50 && a.r50 > 0.0);
        assert!(b.max_range > a.max_range);
        // Mesmo sorteio, mesmo resultado.
        assert_eq!(plan(&p, SITE, RAIL, &wind(8.0), 60).unwrap().r95, b.r95);
    }

    #[test]
    fn apogeu_previsto_em_voo() {
        // Do fim da queima em diante, chega ao mesmo apogeu do planejador.
        let p = preset("alta_potencia");
        let r = plan(&p, SITE, Rail { tilt: 0.0, ..RAIL }, &[], 0).unwrap();
        let st = &p.rocket.stages[0];
        let at = r.track.iter().find(|x| x.t > st.motor.burn_s() + 0.2).unwrap();
        let mass = p.rocket.payload_kg + st.dry_kg + st.motor.total_kg - st.motor.propellant_kg;
        let (h, t) = predict_apogee(at.alt, [0.0, 0.0, at.v], mass, st.cd * std::f64::consts::PI * st.diameter_m.powi(2) / 4.0, SITE.elev);
        assert!((h - r.apogee).abs() < r.apogee * 0.03, "{h} {}", r.apogee);
        assert!((at.t + t - r.t_apogee).abs() < 0.6, "{} {}", at.t + t, r.t_apogee);
    }

    #[test]
    fn balao() {
        let r = plan(&preset("balao"), SITE, RAIL, &wind(5.0), 20).unwrap();
        assert!((r.apogee - 30_000.0).abs() < 20.0);
        assert!((90.0..160.0).contains(&(r.flight_s / 60.0)), "{} min", r.flight_s / 60.0);
        // Vento de leste leva para oeste.
        assert!((r.landing_bearing - 270.0).abs() < 2.0 && r.landing_dist > 30_000.0);
        assert!(r.touchdown_v < 8.0, "{}", r.touchdown_v);
    }

    #[test]
    fn recusa_o_que_nao_voa() {
        let mut p = preset("modelo");
        p.rocket.payload_kg = 50.0;
        assert!(plan(&p, SITE, RAIL, &[], 0).unwrap_err().contains("não levanta"));
        p.rocket.payload_kg = 2.0;
        let r = plan(&p, SITE, RAIL, &[], 0).unwrap();
        assert!(r.warnings.iter().any(|w| w.id == "twr"));
        assert!(r.warnings.iter().any(|w| w.id == "no_wind"));
    }

    #[test]
    fn pouso_previsto_em_voo() {
        // Igual ao planejador: a previsão a partir do apogeu cai perto do pouso simulado.
        let p = preset("alta_potencia");
        let w = wind(5.0);
        let r = plan(&p, SITE, RAIL, &w, 0).unwrap();
        let at = r.track.iter().find(|q| q.t > r.t_apogee + 15.0).unwrap();
        let next = r.track.iter().find(|q| q.t > r.t_apogee + 16.0).unwrap();
        let vz = (next.alt - at.alt) / (next.t - at.t);
        let main_v = terminal(p.rocket.payload_kg + 5.9, p.rocket.main.cda(), 100.0);
        let (land, _) = predict_landing((at.lat, at.lon), at.alt, vz, SITE.elev, &w, Some((p.recovery.main_alt, main_v)));
        let (d, _) = dist_bearing(land, r.landing);
        assert!(d < 60.0, "{d} m do pouso simulado");
    }

    #[test]
    fn queda_sem_paraquedas() {
        let p = preset("alta_potencia");
        let calm = plan(&p, SITE, RAIL, &wind(2.0), 60).unwrap();
        let b = calm.ballistic.as_ref().unwrap();
        println!("{:.0} m a {:.0} m/s, {:.0} kJ; com paraquedas {:.0} m", b.dist, b.v, b.energy_kj, calm.landing_dist);
        // De ponta, cai a uns Mach 0,5, muito antes do voo normal.
        assert!((100.0..300.0).contains(&b.v) && b.flight_s < calm.flight_s / 2.0);
        assert!((b.mass - 6.9).abs() < 0.3, "{} kg", b.mass);
        assert!(b.r95 > 0.0 && b.points.len() == 60);
        // O vento de leste quase não leva o dardo, mas leva o paraquedas para oeste.
        let windy = plan(&p, SITE, RAIL, &wind(8.0), 0).unwrap();
        let w = windy.ballistic.unwrap();
        assert!(dist_bearing(w.impact, b.impact).0 < dist_bearing(windy.landing, calm.landing).0);
        // Rampa mais inclinada, mais longe.
        let t = plan(&p, SITE, Rail { tilt: 10.0, ..RAIL }, &wind(2.0), 0).unwrap();
        assert!(t.ballistic.unwrap().dist > b.dist + 200.0);
        assert!(plan(&preset("balao"), SITE, RAIL, &wind(5.0), 0).unwrap().ballistic.is_none());
    }

    #[test]
    fn impacto_previsto_em_voo() {
        // No apogeu, a previsão cai perto de onde o planejador diz que o dardo cai.
        let p = preset("alta_potencia");
        let w = wind(5.0);
        let r = plan(&p, SITE, RAIL, &w, 0).unwrap();
        let i = r.track.iter().position(|q| q.t > r.t_apogee).unwrap();
        let (a, b) = (r.track[i - 2], r.track[i - 1]);
        let (d, az) = dist_bearing((a.lat, a.lon), (b.lat, b.lon));
        let k = d / (b.t - a.t);
        let vel = [k * az.to_radians().sin(), k * az.to_radians().cos(), (b.alt - a.alt) / (b.t - a.t)];
        let st = &p.rocket.stages[0];
        let cda = st.cd * std::f64::consts::PI * st.diameter_m.powi(2) / 4.0;
        let x = r.ballistic.unwrap();
        let (hit, t, v) = predict_impact((b.lat, b.lon), b.alt, vel, x.mass, cda, SITE.elev, &w);
        let (d, _) = dist_bearing(hit, x.impact);
        assert!(d < 80.0 && (t + b.t - x.flight_s).abs() < 1.0 && (v - x.v).abs() < 5.0, "{d:.0} m, {t:.1} s, {v:.0} m/s");
    }
}
