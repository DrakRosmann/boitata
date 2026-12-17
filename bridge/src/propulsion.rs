//! Motores e propelente, estágio por estágio, para a tela de lançamento.
//!
//! O lançador manda quanto propelente tem e quanto empurra. Um foguete de motor sólido não tem como
//! medir nada disso: aí vale a curva do motor do perfil, contada a partir da ignição, e a tela diz
//! que é estimativa.

use crate::ascent::{launchers, Launcher};
use crate::physics::{air, Rocket, G0};
use boitata_core::msg::{Trajectory, ENGINES_UNKNOWN};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    /// Cheio, esperando a vez.
    Ready,
    Lit,
    /// Acabou o propelente, ainda preso.
    Empty,
    /// Desligado com propelente de sobra.
    Off,
    /// Já se soltou.
    Gone,
}

#[derive(Clone, Debug, Serialize)]
pub struct StageNow {
    pub state: Engine,
    pub prop: f64,
    pub full: f64,
    /// N, agora e o máximo que ele dá.
    pub thrust: f64,
    pub max: f64,
    /// Motores acesos e quantos são, se se sabe.
    pub lit: Option<u8>,
    pub engines: Option<u8>,
    /// Segundos de queima que ainda cabem no propelente, neste empuxo.
    pub left_s: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Propulsion {
    /// Veio na telemetria; senão, é da curva do motor.
    pub measured: bool,
    /// Estágio de agora, a partir de 1.
    pub stage: usize,
    pub thrust: f64,
    pub mass: f64,
    pub twr: f64,
    /// Parte do empuxo que os motores dariam nesta altitude.
    pub power: Option<f64>,
    /// m/s que ainda dá, no vácuo.
    pub dv: Option<f64>,
    pub stages: Vec<StageNow>,
}

/// O que se sabe do motor sólido: estágio (a partir de 0), segundos desde a ignição e se a
/// telemetria já viu o fim da queima.
#[derive(Clone, Copy, Debug, Default)]
pub struct Burn {
    pub stage: usize,
    pub since: Option<f64>,
    pub out: bool,
}

pub fn rocket(r: &Rocket, b: Burn) -> Propulsion {
    let at = b.stage.min(r.stages.len() - 1);
    let mut mass = r.payload_kg;
    let stages: Vec<StageNow> = r
        .stages
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let m = &s.motor;
            let t = b.since.filter(|_| i == at);
            let (mut state, mut left, mut thrust) = (Engine::Ready, m.propellant_kg, 0.0);
            if i < at {
                (state, left) = (Engine::Gone, 0.0);
            } else if let Some(t) = t {
                (thrust, left) = (m.thrust(t), m.propellant_kg * (1.0 - m.impulse_to(t) / m.impulse().max(1e-9)).clamp(0.0, 1.0));
                state = Engine::Lit;
                if b.out || t >= m.burn_s() {
                    (state, left, thrust) = (Engine::Empty, 0.0, 0.0);
                }
            }
            if i >= at {
                mass += s.dry_kg + m.total_kg - m.propellant_kg + left;
            }
            StageNow {
                state, prop: left, full: m.propellant_kg, thrust, max: m.curve.iter().fold(0.0, |a, p| a.max(p.1)), engines: Some(1), lit: Some((state == Engine::Lit) as u8),
                left_s: t.filter(|_| state == Engine::Lit).map(|t| m.burn_s() - t),
            }
        })
        .collect();
    let thrust = stages[at].thrust;
    Propulsion { measured: false, stage: at + 1, thrust, mass, twr: thrust / (mass * G0), power: None, dv: None, stages }
}

/// `j` é o que o lançador mandou (nada ainda = tanques cheios, na rampa); `h`, a altitude em metros.
pub fn launcher(l: &Launcher, payload: f64, j: Option<&Trajectory>, h: f64) -> Propulsion {
    // Estações gravadas antes de o lançador dizer quantos motores tem.
    let known = launchers().into_iter().find(|x| x.name == l.name);
    let count = |i: usize| Some(l.stages[i].engines).filter(|n| *n > 0).or_else(|| known.as_ref().and_then(|k| k.stages.get(i)).map(|s| s.engines));
    let at = j.map_or(0, |j| (j.stage.max(1) as usize - 1).min(l.stages.len() - 1));
    let p = air(h.clamp(0.0, 85_000.0)).p * if h > 85_000.0 { 0.0 } else { 1.0 };
    let thrust = j.map_or(0.0, |j| j.thrust_n as f64);
    let mass = j.map_or_else(|| payload + l.fairing_kg + l.stages.iter().map(|s| s.dry_kg + s.prop_kg).sum::<f64>(), |j| j.mass_kg as f64);
    let stages: Vec<StageNow> = l
        .stages
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let now = i == at;
            let prop = if i < at { 0.0 } else if now { j.map_or(s.prop_kg, |j| j.prop_kg as f64) } else { s.prop_kg };
            let state = match () {
                _ if i < at => Engine::Gone,
                _ if now && thrust > 0.0 => Engine::Lit,
                _ if prop <= 0.0 => Engine::Empty,
                // Um estágio de cima já solto do de baixo e apagado: desligou ou não acendeu.
                _ if now && (i > 0 || prop < s.prop_kg * 0.999) => Engine::Off,
                _ => Engine::Ready,
            };
            let t = if state == Engine::Lit { thrust } else { 0.0 };
            let (max, isp) = s.at(if now { p } else { 0.0 });
            let lit = match (state, j) {
                (Engine::Lit, Some(j)) => Some(j.engines).filter(|n| *n != ENGINES_UNKNOWN),
                _ => Some(0),
            };
            StageNow { state, prop, full: s.prop_kg, thrust: t, max, engines: count(i), lit, left_s: (t > 0.0).then(|| prop * isp * G0 / t) }
        })
        .collect();
    // Cada estágio empurra tudo o que está em cima dele.
    let mut m = mass;
    let mut dv = 0.0;
    for (i, s) in l.stages.iter().enumerate().skip(at) {
        dv += s.isp_s * G0 * (m / (m - stages[i].prop).max(1.0)).ln();
        m -= stages[i].prop + s.dry_kg;
    }
    let power = (thrust > 0.0).then(|| thrust / stages[at].max);
    Propulsion { measured: j.is_some(), stage: at + 1, thrust, mass, twr: thrust / (mass * G0), power, dv: Some(dv), stages }
}

/// A nave já solta: nada do lançador sobra nela.
pub fn released(l: &Launcher, j: &Trajectory) -> Propulsion {
    let stages = l.stages.iter().map(|s| StageNow { state: Engine::Gone, prop: 0.0, full: s.prop_kg, thrust: 0.0, max: s.thrust_n, lit: Some(0), engines: Some(s.engines).filter(|n| *n > 0), left_s: None }).collect();
    let (thrust, mass) = (j.thrust_n as f64, j.mass_kg as f64);
    Propulsion { measured: true, stage: l.stages.len(), thrust, mass, twr: thrust / (mass * G0).max(1e-9), power: None, dv: None, stages }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::presets;

    fn preset(id: &str) -> crate::profile::Profile {
        presets().into_iter().find(|p| p.0 == id).unwrap().1
    }

    #[test]
    fn solido_gasta_pela_curva() {
        let r = preset("sondagem").rocket;
        let full = rocket(&r, Burn::default());
        assert!(full.thrust == 0.0 && full.stages.iter().all(|s| s.state == Engine::Ready && s.prop == s.full));
        let b = r.stages[0].motor.burn_s();
        let mid = rocket(&r, Burn { stage: 0, since: Some(b / 2.0), out: false });
        assert_eq!((mid.stages[0].state, mid.stages[1].state), (Engine::Lit, Engine::Ready));
        assert!(mid.stages[0].prop > 0.0 && mid.stages[0].prop < mid.stages[0].full * 0.6 && mid.twr > 1.0);
        assert!((full.mass - mid.mass - (mid.stages[0].full - mid.stages[0].prop)).abs() < 1e-6);
        // A telemetria viu o fim da queima antes da curva: vale a telemetria.
        assert_eq!(rocket(&r, Burn { stage: 0, since: Some(b / 2.0), out: true }).stages[0].state, Engine::Empty);
        let two = rocket(&r, Burn { stage: 1, since: Some(1.0), out: false });
        assert_eq!((two.stages[0].state, two.stages[1].state), (Engine::Gone, Engine::Lit));
        assert!(two.mass < mid.mass - r.stages[0].dry_kg);
    }

    #[test]
    fn lancador_pela_telemetria() {
        let p = preset("nave");
        let l = p.space.launcher.clone().unwrap();
        let pad = launcher(&l, 100.0, None, 0.0);
        assert!(!pad.measured && pad.stages[0].engines == Some(9) && pad.dv.unwrap() > 8000.0, "{:?}", pad.dv);
        let full = l.stages[0].at(101_325.0).0;
        let j = Trajectory { thrust_n: (full * 8.0 / 9.0) as f32, prop_kg: l.stages[0].prop_kg as f32 / 2.0, mass_kg: 20_000.0, stage: 1, engines: 8, ..Default::default() };
        let now = launcher(&l, 100.0, Some(&j), 0.0);
        assert!((now.power.unwrap() - 8.0 / 9.0).abs() < 1e-3 && now.stages[0].lit == Some(8) && now.stages[0].left_s.unwrap() > 40.0);
        // Sem dizer quantos motores acesos.
        assert_eq!(launcher(&l, 100.0, Some(&Trajectory { engines: ENGINES_UNKNOWN, ..j }), 0.0).stages[0].lit, None);
        let up = launcher(&l, 100.0, Some(&Trajectory { stage: 2, thrust_n: 0.0, prop_kg: 100.0, mass_kg: 700.0, ..j }), 200_000.0);
        assert_eq!((up.stages[0].state, up.stages[1].state), (Engine::Gone, Engine::Off));
    }
}
