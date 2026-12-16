//! Perfil do veículo: o que a estação precisa saber para planejar o voo e simular.

use crate::motor::{generic_motors, Motor};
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

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Space {
    pub name: String,
    pub tle1: String,
    pub tle2: String,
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
        ("balao", Profile { name: "Sonda em balão (30 km)".into(), kind: Kind::Probe, ..hpr.clone() }),
        ("nave", Profile { name: "CubeSat em órbita baixa".into(), kind: Kind::Spacecraft, freq_mhz: 437.5, ..hpr }),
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
            Kind::Spacecraft => Ok(()),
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
        let mut p = Profile::default();
        p.rocket.stages[0].cd = f64::NAN;
        assert!(p.check().is_err());
    }
}
