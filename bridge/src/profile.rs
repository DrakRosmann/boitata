//! Perfil do veículo: o que a estação precisa saber para planejar o voo e simular.

use crate::ascent::{launchers, Launcher};
use crate::motor::{generic_motors, space_engines, Engine, Motor};
use crate::physics::{Balloon, Chute, Rocket, Stage};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Rocket,
    Probe,
    Spacecraft,
}

/// Quando os paraquedas abrem: os mesmos parâmetros que vão no computador de bordo.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recovery {
    pub main_alt: f64,
    /// 0 = no apogeu.
    pub drogue_alt: f64,
    pub drogue_delay: f64,
}

/// Para onde a nave vai.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mission {
    #[default]
    Earth,
    Geo,
    Moon,
    Mars,
    Venus,
    /// Encontrar a estação em órbita da Terra, acoplar e voltar.
    Station,
}

/// Órbita em que a nave começa, enquanto não há TLE nem os elementos que ela manda.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Parking {
    /// 0 = sem órbita planejada.
    pub perigee_km: f64,
    pub apogee_km: f64,
    pub inc: f64,
    pub raan: f64,
    pub argp: f64,
    /// Quando ela passa pelo perigeu; preenchida quando o perfil é escolhido.
    pub epoch_ms: u64,
}

/// Altura do ponto mais baixo e do mais alto no destino, km. Sem o mais alto, só passa.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Capture {
    pub pe: f64,
    pub ap: Option<f64>,
}

/// Estágio da nave, na ordem em que queimam.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpaceStage {
    pub dry_kg: f64,
    pub prop_kg: f64,
    pub engine: Engine,
}

/// Cápsula que volta: escudo, sustentação e paraquedas.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Capsule {
    pub diameter_m: f64,
    pub cd: f64,
    /// Sustentação sobre arrasto, voando um pouco torta.
    pub ld: f64,
    /// Os de frenagem, juntos, e os principais, juntos.
    pub drogue: Chute,
    pub main: Chute,
    pub mains: u8,
}

/// Queima planejada: instante (ms Unix) e m/s nos eixos progrado, normal e radial.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Burn {
    pub t: f64,
    pub dv: [f64; 3],
}

/// Plano de manobras a partir de um estado conhecido (TEME, km e km/s).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlightPlan {
    pub t0: f64,
    pub r: [f64; 3],
    pub v: [f64; 3],
    pub nodes: Vec<Burn>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Space {
    pub name: String,
    pub tle1: String,
    pub tle2: String,
    pub mission: Mission,
    pub parking: Parking,
    pub capture: Capture,
    /// Carga útil, o que sobra depois de todos os estágios, kg.
    pub payload_kg: f64,
    pub stages: Vec<SpaceStage>,
    /// Foguete que leva a nave; sem ele, ela já está em órbita.
    pub launcher: Option<Launcher>,
    pub capsule: Option<Capsule>,
    pub plan: Option<FlightPlan>,
}

impl Space {
    fn check(&self) -> Result<(), String> {
        let p = &self.parking;
        let ok = |v: f64, a: f64, b: f64| v.is_finite() && v >= a && v <= b;
        if p.perigee_km != 0.0 && !(ok(p.perigee_km, 120.0, 1e6) && ok(p.apogee_km, p.perigee_km, 1e6) && ok(p.inc, 0.0, 180.0) && ok(p.raan, -360.0, 360.0) && ok(p.argp, -360.0, 360.0)) {
            return Err("órbita inicial: perigeu a partir de 120 km, apogeu acima dele e inclinação de 0 a 180°".into());
        }
        if !ok(self.capture.pe, 0.0, 1e6) || self.capture.ap.is_some_and(|a| !ok(a, 0.0, 1e6)) {
            return Err("órbita no destino: altura inválida".into());
        }
        if self.stages.len() > 6 || !ok(self.payload_kg, 0.0, 1e6) || self.stages.iter().any(|s| !ok(s.dry_kg, 0.0, 1e6) || !ok(s.prop_kg, 0.0, 1e7) || !ok(s.engine.thrust_n, 0.0, 1e8) || !ok(s.engine.isp_s, 1.0, 20_000.0)) {
            return Err("estágios da nave: massa, empuxo ou impulso específico inválido".into());
        }
        if let Some(c) = &self.capsule
            && !(ok(c.diameter_m, 0.2, 12.0) && ok(c.cd, 0.3, 3.0) && ok(c.ld, 0.0, 1.0) && ok(c.drogue.cda(), 0.01, 1e5) && ok(c.main.cda(), 0.01, 1e6))
        {
            return Err("cápsula: diâmetro, arrasto ou paraquedas inválido".into());
        }
        if let Some(l) = &self.launcher {
            l.check()?;
            if p.perigee_km == 0.0 {
                return Err("órbita de partida: com lançador, diga a altura dela".into());
            }
        }
        if let Some(p) = &self.plan {
            let r = p.r.iter().map(|x| x * x).sum::<f64>().sqrt();
            let fine = p.nodes.len() <= 40 && p.t0.is_finite() && ok(r, 6000.0, 1e9) && p.v.iter().all(|v| ok(v.abs(), 0.0, 100.0)) && p.nodes.iter().all(|n| n.t.is_finite() && n.dv.iter().all(|d| ok(d.abs(), 0.0, 50_000.0)));
            if !fine {
                return Err("plano de manobras inválido".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub kind: Kind,
    /// Frequência da descida, MHz (para o Doppler).
    #[serde(default)]
    pub freq_mhz: f64,
    pub rocket: Rocket,
    pub recovery: Recovery,
    pub balloon: Balloon,
    #[serde(default)]
    pub space: Space,
}

impl Default for Profile {
    fn default() -> Self {
        presets().swap_remove(1).1
    }
}

fn motor(name: &str) -> Motor {
    generic_motors().into_iter().find(|m| m.name == name).expect("motor genérico")
}

/// Perfis prontos: (id, perfil).
pub fn presets() -> Vec<(&'static str, Profile)> {
    let balloon = Balloon { payload_kg: 1.2, ascent_rate: 5.0, burst_alt: 30_000.0, chute: Chute { diameter_m: 1.1, cd: 1.2 } };
    let rocket = |name: &str, stages: Vec<Stage>, payload_kg, drogue: f64, main: f64, recovery| Profile {
        name: name.into(),
        kind: Kind::Rocket,
        freq_mhz: 433.0,
        rocket: Rocket { stages, payload_kg, drogue: Chute { diameter_m: drogue, cd: 1.5 }, main: Chute { diameter_m: main, cd: 2.0 } },
        recovery,
        balloon: balloon.clone(),
        space: Space::default(),
    };
    let one = |m: &str, dry_kg, diameter_m, cd| vec![Stage { dry_kg, motor: motor(m), diameter_m, cd, delay_s: 0.0 }];
    let at = |main_alt, drogue_alt| Recovery { main_alt, drogue_alt, drogue_delay: 0.0 };
    let hpr = rocket("Alta potência (K)", one("Genérico K", 5.0, 0.102, 0.5), 1.0, 0.6, 2.1, at(250.0, 0.0));
    let stage = |dry_kg, prop_kg, engine: &str| SpaceStage { dry_kg, prop_kg, engine: space_engines().into_iter().find(|e| e.name == engine).expect("motor de nave") };
    let on = |i: usize, mut p: Profile| {
        p.space.launcher = Some(launchers().swap_remove(i));
        p
    };
    let craft = |name: &str, freq_mhz, mission, (perigee_km, apogee_km, inc), (pe, ap), payload_kg, stages| Profile {
        name: name.into(),
        kind: Kind::Spacecraft,
        freq_mhz,
        space: Space { mission, parking: Parking { perigee_km, apogee_km, inc, raan: 0.0, argp: if apogee_km > perigee_km { 178.0 } else { 0.0 }, epoch_ms: 0 }, capture: Capture { pe, ap }, payload_kg, stages, ..Space::default() },
        ..hpr.clone()
    };
    vec![
        ("modelo", rocket("Foguete-modelo (F)", one("Genérico F", 0.55, 0.054, 0.6), 0.15, 0.2, 0.75, at(100.0, 0.0))),
        ("alta_potencia", hpr.clone()),
        ("universitario", rocket("Universitário 3 km (M)", one("Genérico M", 14.0, 0.152, 0.5), 4.0, 0.9, 3.6, at(450.0, 0.0))),
        (
            "sondagem",
            rocket(
                "Sondagem, dois estágios",
                vec![
                    Stage { dry_kg: 320.0, motor: motor("Sondagem 1º estágio"), diameter_m: 0.57, cd: 0.5, delay_s: 0.0 },
                    Stage { dry_kg: 90.0, motor: motor("Sondagem 2º estágio"), diameter_m: 0.56, cd: 0.5, delay_s: 2.0 },
                ],
                390.0,
                2.2,
                12.0,
                at(3000.0, 6000.0),
            ),
        ),
        ("iniciante", rocket("Primeiro foguete (C)", one("Genérico C", 0.075, 0.025, 0.65), 0.0, 0.1, 0.35, at(60.0, 0.0))),
        (
            "dois_estagios",
            rocket(
                "Alta potência, dois estágios",
                vec![
                    Stage { dry_kg: 4.0, motor: motor("Genérico L"), diameter_m: 0.102, cd: 0.5, delay_s: 0.0 },
                    Stage { dry_kg: 3.2, motor: motor("Genérico K"), diameter_m: 0.076, cd: 0.5, delay_s: 1.0 },
                ],
                0.8,
                0.5,
                1.9,
                at(300.0, 0.0),
            ),
        ),
        ("sondagem_leve", rocket("Sondagem leve, um estágio", one("Sondagem leve, um estágio", 110.0, 0.3, 0.45), 60.0, 1.2, 8.0, at(2000.0, 5000.0))),
        ("balao", Profile { name: "Sonda em balão (30 km)".into(), kind: Kind::Probe, ..hpr.clone() }),
        ("nave", on(0, craft("CubeSat em órbita baixa", 437.5, Mission::Earth, (500.0, 500.0, 97.4), (0.0, None), 4.0, vec![stage(0.8, 0.4, "Gás frio 50 mN")]))),
        ("observacao", on(0, craft("Observação da Terra", 2250.0, Mission::Earth, (520.0, 520.0, 97.5), (0.0, None), 130.0, vec![stage(20.0, 25.0, "Hidrazina 22 N")]))),
        ("capsula", {
            // Sobe a uma órbita baixa e de lá alcança a estação, que fica à altura do destino.
            let mut p = on(2, craft("Cápsula tripulada", 2216.0, Mission::Station, (210.0, 210.0, 51.6), (420.0, None), 9600.0, vec![stage(800.0, 1800.0, "Bipropelente 4 kN")]));
            p.space.capsule = Some(Capsule { diameter_m: 3.9, cd: 1.3, ld: 0.25, drogue: Chute { diameter_m: 10.5, cd: 0.8 }, main: Chute { diameter_m: 70.0, cd: 0.8 }, mains: 4 });
            p.recovery = Recovery { main_alt: 1800.0, drogue_alt: 5500.0, drogue_delay: 0.0 };
            p
        }),
        ("modulo_lunar", craft("Módulo de pouso lunar", 2250.0, Mission::Moon, (0.0, 0.0, 0.0), (15.0, Some(100.0)), 4500.0, vec![stage(2000.0, 8200.0, "Bipropelente regulável 45 kN")])),
        ("geo", on(1, craft("Satélite geoestacionário", 4200.0, Mission::Geo, (250.0, 35_786.0, 6.0), (0.0, None), 1800.0, vec![stage(200.0, 1600.0, "Bipropelente 450 N")]))),
        (
            "lua",
            on(1, craft("Sonda em órbita da Lua", 2250.0, Mission::Moon, (200.0, 200.0, 28.5), (100.0, Some(100.0)), 420.0, vec![stage(350.0, 2300.0, "Estágio a querosene 25 kN"), stage(90.0, 380.0, "Bipropelente 4 kN")])),
        ),
        ("lua_passagem", on(0, craft("Passagem pela Lua", 2250.0, Mission::Moon, (200.0, 200.0, 28.5), (250.0, None), 110.0, vec![stage(60.0, 420.0, "Estágio sólido 65 kN"), stage(4.0, 6.0, "Monopropelente verde 1 N")]))),
        (
            "marte",
            on(1, craft("Sonda em órbita de Marte", 8420.0, Mission::Mars, (300.0, 300.0, 28.5), (400.0, Some(40_000.0)), 700.0, vec![stage(800.0, 4000.0, "Estágio a hidrogênio 100 kN"), stage(200.0, 750.0, "Bipropelente 4 kN")])),
        ),
        (
            "venus",
            on(1, craft("Sonda em órbita de Vênus", 8420.0, Mission::Venus, (300.0, 300.0, 28.5), (500.0, Some(60_000.0)), 500.0, vec![stage(800.0, 4000.0, "Estágio a hidrogênio 100 kN"), stage(180.0, 620.0, "Bipropelente 4 kN")])),
        ),
    ]
}

impl Profile {
    pub fn check(&self) -> Result<(), String> {
        let pos = |v: f64, what: &str| if v.is_finite() && v > 0.0 { Ok(()) } else { Err(format!("{what}: valor inválido ({v})")) };
        let range = |v: f64, a: f64, b: f64, what: &str| if v >= a && v <= b { Ok(()) } else { Err(format!("{what}: use de {a} a {b}")) };
        if self.name.trim().is_empty() || self.name.len() > 80 {
            return Err("dê um nome ao veículo (até 80 letras)".into());
        }
        range(self.freq_mhz, 0.0, 50_000.0, "frequência")?;
        match self.kind {
            Kind::Rocket => {
                let r = &self.rocket;
                if r.stages.is_empty() || r.stages.len() > 4 {
                    return Err("use de 1 a 4 estágios".into());
                }
                for s in &r.stages {
                    pos(s.dry_kg, "massa da estrutura")?;
                    pos(s.diameter_m, "diâmetro")?;
                    range(s.cd, 0.05, 3.0, "coeficiente de arrasto")?;
                    range(s.delay_s, 0.0, 120.0, "espera da ignição")?;
                    s.motor.check()?;
                }
                range(r.payload_kg, 0.0, 1e6, "carga útil")?;
                for c in [&r.drogue, &r.main] {
                    pos(c.diameter_m, "diâmetro do paraquedas")?;
                    pos(c.cd, "Cd do paraquedas")?;
                }
                range(self.recovery.main_alt, 0.0, 5000.0, "altitude do principal")?;
                range(self.recovery.drogue_alt, 0.0, 30_000.0, "altitude do piloto")?;
                range(self.recovery.drogue_delay, 0.0, 30.0, "espera do piloto")
            }
            Kind::Probe => {
                let b = &self.balloon;
                pos(b.payload_kg, "carga")?;
                range(b.ascent_rate, 0.5, 15.0, "velocidade de subida")?;
                range(b.burst_alt, 100.0, 45_000.0, "altitude do estouro")?;
                pos(b.chute.diameter_m, "diâmetro do paraquedas")?;
                pos(b.chute.cd, "Cd do paraquedas")
            }
            Kind::Spacecraft => self.space.check(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prontos_validos() {
        for (id, p) in presets() {
            p.check().unwrap_or_else(|e| panic!("{id}: {e}"));
            let j = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<Profile>(&j).unwrap(), p);
        }
        assert_eq!(Profile::default().name, "Alta potência (K)");
        // Um arquivo da versão anterior, só com o TLE, ainda abre.
        let old: Space = serde_json::from_str(r#"{"name":"ISS","tle1":"1","tle2":"2"}"#).unwrap();
        assert!(old.mission == Mission::Earth && old.plan.is_none());
        let mut p = presets().into_iter().find(|p| p.0 == "lua").unwrap().1;
        p.space.plan = Some(FlightPlan { t0: 0.0, r: [7000.0, 0.0, 0.0], v: [0.0, 7.5, 0.0], nodes: vec![Burn { t: 1.0, dv: [f64::INFINITY, 0.0, 0.0] }] });
        assert!(p.check().is_err());
        let mut p = Profile::default();
        p.rocket.stages[0].cd = f64::NAN;
        assert!(p.check().is_err());
    }
}
