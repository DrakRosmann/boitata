//! Voo de um foguete ou balão em três graus de liberdade, com vento por camadas.
//!
//! O mesmo modelo serve ao planejador (voo inteiro de uma vez) e ao veículo simulado (em
//! tempo real, com o computador de voo mandando nos paraquedas).

use crate::motor::Motor;
use serde::{Deserialize, Serialize};

pub const G0: f64 = 9.80665;
const R_EARTH: f64 = crate::geo::R_EARTH;

pub type V3 = [f64; 3]; // leste, norte, para cima

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: V3, k: f64) -> V3 {
    a.map(|v| v * k)
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub struct Air {
    pub rho: f64,
    pub p: f64,
    pub t: f64,
    pub sound: f64,
}

/// Atmosfera padrão de 1976 até 86 km; daí para cima, exponencial.
pub fn air(h_msl: f64) -> Air {
    const R: f64 = 287.052_87;
    // Base (m geopotenciais), gradiente (K/m), temperatura (K) e pressão (Pa).
    const L: [(f64, f64, f64, f64); 7] = [
        (0.0, -0.0065, 288.15, 101_325.0),
        (11_000.0, 0.0, 216.65, 22_632.06),
        (20_000.0, 0.001, 216.65, 5474.889),
        (32_000.0, 0.0028, 228.65, 868.0187),
        (47_000.0, 0.0, 270.65, 110.9063),
        (51_000.0, -0.0028, 270.65, 66.938_87),
        (71_000.0, -0.002, 214.65, 3.956_420),
    ];
    let h = R_EARTH * h_msl / (R_EARTH + h_msl.max(-5000.0));
    if h > 84_852.0 {
        let k = (-(h - 84_852.0) / 6500.0).exp();
        let t = 186.95;
        let p = 0.373_38 * k;
        return Air { rho: p / (R * t), p, t, sound: (1.4 * R * t).sqrt() };
    }
    let &(hb, a, tb, pb) = L.iter().rev().find(|l| h >= l.0).unwrap_or(&L[0]);
    let t = tb + a * (h - hb);
    let p = if a == 0.0 { pb * (-G0 * (h - hb) / (R * tb)).exp() } else { pb * (tb / t).powf(G0 / (R * a)) };
    Air { rho: p / (R * t), p, t, sound: (1.4 * R * t).sqrt() }
}

/// Uma camada do perfil de vento.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindLayer {
    /// Altura sobre a rampa, m.
    pub alt: f64,
    pub speed: f64,
    /// De onde sopra, graus verdadeiros.
    pub from: f64,
}

/// Vento (leste, norte) na altura `h`, interpolado por componentes.
pub fn wind_at(w: &[WindLayer], h: f64) -> (f64, f64) {
    let uv = |l: &WindLayer| (-l.speed * l.from.to_radians().sin(), -l.speed * l.from.to_radians().cos());
    let Some(first) = w.first() else { return (0.0, 0.0) };
    let Some(i) = w.iter().position(|l| l.alt > h) else { return uv(w.last().unwrap()) };
    if i == 0 {
        // Abaixo da primeira camada: lei de potência até o chão (1/7 sobre terreno aberto).
        let k = (h.max(0.5) / first.alt.max(0.5)).powf(1.0 / 7.0);
        let (u, v) = uv(first);
        return (u * k, v * k);
    }
    let (a, b) = (&w[i - 1], &w[i]);
    let k = (h - a.alt) / (b.alt - a.alt);
    let ((ua, va), (ub, vb)) = (uv(a), uv(b));
    (ua + (ub - ua) * k, va + (vb - va) * k)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    /// Estrutura sem o motor.
    pub dry_kg: f64,
    pub motor: Motor,
    pub diameter_m: f64,
    /// Coeficiente de arrasto subsônico.
    pub cd: f64,
    /// Espera entre o fim da queima anterior e a ignição deste, s.
    #[serde(default)]
    pub delay_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chute {
    pub diameter_m: f64,
    pub cd: f64,
}

impl Chute {
    pub fn cda(&self) -> f64 {
        self.cd * std::f64::consts::PI * self.diameter_m.powi(2) / 4.0
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rocket {
    pub stages: Vec<Stage>,
    /// Carga útil e o que desce de paraquedas além do último estágio.
    pub payload_kg: f64,
    pub drogue: Chute,
    pub main: Chute,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Balloon {
    pub payload_kg: f64,
    /// Velocidade de subida perto do chão, m/s.
    pub ascent_rate: f64,
    /// Altura do estouro sobre a rampa, m.
    pub burst_alt: f64,
    pub chute: Chute,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rail {
    pub length_m: f64,
    /// Ângulo com a vertical, graus.
    pub tilt: f64,
    /// Para onde a rampa inclina, graus verdadeiros.
    pub azimuth: f64,
}

/// Aumento do arrasto perto e acima de Mach 1.
pub fn mach_factor(m: f64) -> f64 {
    const T: [(f64, f64); 8] = [(0.0, 1.0), (0.8, 1.0), (0.95, 1.35), (1.05, 1.75), (1.3, 1.65), (2.0, 1.25), (3.0, 1.0), (5.0, 0.8)];
    let i = T.iter().position(|p| p.0 > m).unwrap_or(T.len());
    if i == T.len() {
        return T[i - 1].1;
    }
    let (a, b) = (T[i - 1], T[i]);
    a.1 + (b.1 - a.1) * (m - a.0) / (b.0 - a.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Canopy {
    None,
    Drogue,
    Main,
}

/// Estado do voo de um foguete.
#[derive(Clone)]
pub struct Flight {
    pub r: Rocket,
    pub rail: Rail,
    pub wind: Vec<WindLayer>,
    pub elev: f64,
    pub t: f64,
    pub pos: V3,
    pub vel: V3,
    /// Nariz (unitário).
    pub nose: V3,
    /// Força específica (o que o acelerômetro mede), no referencial local.
    pub felt: V3,
    /// Estágio de baixo ainda preso.
    pub stage: usize,
    /// Quando acendeu o motor do estágio atual.
    pub ignition: Option<f64>,
    burnout: Option<f64>,
    pub canopy: Canopy,
    pub landed: bool,
    pub off_rail: bool,
    /// Desvios para o Monte Carlo (1 = nominal).
    pub k_thrust: f64,
    pub k_cd: f64,
    /// Não acende o primeiro motor sozinho (o simulador espera a caixa de ignição).
    pub hold: bool,
}

impl Flight {
    pub fn new(r: Rocket, rail: Rail, wind: Vec<WindLayer>, elev: f64) -> Self {
        let (z, a) = (rail.tilt.to_radians(), rail.azimuth.to_radians());
        let nose = [z.sin() * a.sin(), z.sin() * a.cos(), z.cos()];
        Flight {
            r, rail, wind, elev, t: 0.0, pos: [0.0; 3], vel: [0.0; 3], nose, felt: [0.0, 0.0, G0], stage: 0, ignition: Some(0.0), burnout: None,
            canopy: Canopy::None, landed: false, off_rail: false, k_thrust: 1.0, k_cd: 1.0, hold: false,
        }
    }

    /// Acende o primeiro motor agora (com `hold`).
    pub fn ignite(&mut self) {
        if self.hold {
            self.hold = false;
            self.ignition = Some(self.t);
        }
    }

    pub fn mass(&self) -> f64 {
        self.r.payload_kg
            + self.r.stages[self.stage.min(self.r.stages.len() - 1)..]
                .iter()
                .enumerate()
                .map(|(i, s)| s.dry_kg + if i == 0 { self.ignition.filter(|_| !self.hold).map_or(s.motor.total_kg, |t0| s.motor.mass(self.t - t0)) } else { s.motor.total_kg })
                .sum::<f64>()
    }

    pub fn thrust(&self) -> f64 {
        match self.ignition {
            Some(t0) if !self.hold => self.r.stages[self.stage].motor.thrust(self.t - t0) * self.k_thrust,
            _ => 0.0,
        }
    }

    /// Velocidade em relação ao ar.
    pub fn airspeed(&self) -> V3 {
        let (u, v) = wind_at(&self.wind, self.pos[2]);
        sub(self.vel, [u, v, 0.0])
    }

    pub fn mach(&self) -> f64 {
        norm(self.airspeed()) / air(self.elev + self.pos[2]).sound
    }

    pub fn q(&self) -> f64 {
        0.5 * air(self.elev + self.pos[2]).rho * norm(self.airspeed()).powi(2)
    }

    pub fn step(&mut self, dt: f64) {
        if self.landed {
            self.t += dt;
            return;
        }
        self.sequence();
        let m = self.mass();
        let a = air(self.elev + self.pos[2]);
        let va = self.airspeed();
        let s = norm(va);
        let st = &self.r.stages[self.stage];
        let body = st.cd * self.k_cd * mach_factor(s / a.sound) * std::f64::consts::PI * st.diameter_m.powi(2) / 4.0;
        let cda = match self.canopy {
            Canopy::None => body,
            Canopy::Drogue => body + self.r.drogue.cda() * self.k_cd,
            Canopy::Main => body + self.r.main.cda() * self.k_cd,
        };
        let g = G0 * (R_EARTH / (R_EARTH + self.elev + self.pos[2])).powi(2);
        let thrust = scale(self.nose, self.thrust() / m);

        // Com paraquedas a desaceleração cresce muito rápido com a velocidade: passo implícito
        // no arrasto, que não explode com dt grande.
        let drag = 0.5 * a.rho * cda * s / m;
        let grav = [0.0, 0.0, -g];
        let free = add(self.vel, scale(add(thrust, grav), dt));
        let wind = sub(self.vel, va);
        let new = add(wind, scale(sub(free, wind), 1.0 / (1.0 + drag * dt)));

        let mut acc = scale(sub(new, self.vel), 1.0 / dt);
        if !self.off_rail {
            // Na rampa só anda ao longo dela, e não afunda.
            let along = dot(acc, self.nose).max(if norm(self.vel) > 0.0 { f64::NEG_INFINITY } else { 0.0 });
            acc = scale(self.nose, along);
            let v = dot(self.vel, self.nose) + along * dt;
            self.vel = scale(self.nose, v.max(0.0));
            if norm(self.pos) >= self.rail.length_m {
                self.off_rail = true;
            }
        } else {
            self.vel = new;
        }
        self.felt = sub(acc, grav);
        self.pos = add(self.pos, scale(self.vel, dt));
        self.t += dt;

        // As aletas alinham o nariz com o vento relativo, com um pequeno atraso.
        if self.off_rail && self.canopy == Canopy::None {
            let va = self.airspeed();
            let sp = norm(va);
            let rate = (0.5 * a.rho * sp * sp / 400.0).min(8.0);
            if sp > 1.0 {
                let d = add(self.nose, scale(scale(va, 1.0 / sp), rate * dt));
                let n = norm(d);
                if n > 1e-6 {
                    self.nose = scale(d, 1.0 / n);
                }
            }
        }
        if self.off_rail && self.pos[2] <= 0.0 {
            self.pos[2] = 0.0;
            self.vel = [0.0; 3];
            self.felt = [0.0, 0.0, G0];
            self.landed = true;
        }
    }

    fn sequence(&mut self) {
        if self.hold {
            return;
        }
        if let Some(t0) = self.ignition
            && self.burnout.is_none()
            && self.t - t0 >= self.r.stages[self.stage].motor.burn_s()
        {
            self.burnout = Some(self.t);
        }
        // Larga o estágio vazio e, depois da espera, acende o próximo.
        if let Some(tb) = self.burnout
            && self.stage + 1 < self.r.stages.len()
            && self.canopy == Canopy::None
        {
            self.stage += 1;
            self.ignition = Some(tb + self.r.stages[self.stage].delay_s);
            self.burnout = None;
        }
    }
}

/// Velocidade terminal de uma massa pendurada num paraquedas, m/s.
pub fn terminal(mass: f64, cda: f64, h_msl: f64) -> f64 {
    (2.0 * mass * G0 / (air(h_msl).rho * cda.max(1e-6))).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motor::generic_motors;

    fn rocket() -> Rocket {
        let motor = generic_motors().into_iter().find(|m| m.name == "Genérico K").unwrap();
        Rocket {
            stages: vec![Stage { dry_kg: 4.0, motor, diameter_m: 0.1, cd: 0.5, delay_s: 0.0 }],
            payload_kg: 1.0,
            drogue: Chute { diameter_m: 0.6, cd: 1.5 },
            main: Chute { diameter_m: 2.1, cd: 2.0 },
        }
    }
    const UP: Rail = Rail { length_m: 5.0, tilt: 0.0, azimuth: 0.0 };

    #[test]
    fn atmosfera_padrao() {
        for (h, p, rho) in [(0.0, 101_325.0, 1.225), (5000.0, 54_048.0, 0.736_43), (20_000.0, 5529.3, 0.088_91), (50_000.0, 79.779, 0.001_026_9), (80_000.0, 1.0524, 1.8458e-5)] {
            let a = air(h);
            assert!((a.p / p - 1.0).abs() < 0.01 && (a.rho / rho - 1.0).abs() < 0.01, "{h}: {} {}", a.p, a.rho);
        }
    }

    #[test]
    fn sem_ar_vale_a_balistica() {
        let mut r = rocket();
        r.stages[0].cd = 0.0;
        let mut f = Flight::new(r, UP, vec![], 0.0);
        let (mut vmax, mut hb) = (0.0f64, 0.0);
        while f.vel[2] >= 0.0 {
            f.step(0.001);
            if f.vel[2] > vmax {
                (vmax, hb) = (f.vel[2], f.pos[2]);
            }
        }
        // Tsiolkovsky menos a gravidade durante a queima de 3,2 s.
        let ve = 1900.0 / 0.95;
        let dv = ve * (6.85f64 / 5.9).ln() - G0 * 3.2;
        assert!((vmax - dv).abs() < 2.0, "{vmax} {dv}");
        let apogee = hb + vmax * vmax / (2.0 * G0);
        assert!((f.pos[2] - apogee).abs() < apogee * 0.003, "{} {apogee}", f.pos[2]);
    }

    #[test]
    fn desce_na_velocidade_terminal() {
        let mut f = Flight::new(rocket(), UP, vec![WindLayer { alt: 10.0, speed: 5.0, from: 270.0 }], 0.0);
        while f.vel[2] >= 0.0 || f.t < 1.0 {
            f.step(0.005);
        }
        f.canopy = Canopy::Main;
        let (h0, t0, e0) = (f.pos[2], f.t, f.pos[0]);
        while f.pos[2] > h0 - 300.0 {
            f.step(0.01);
        }
        let vt = terminal(f.mass(), f.r.main.cda(), f.pos[2]);
        assert!((-f.vel[2] - vt).abs() < 0.3, "{} {vt}", f.vel[2]);
        // Deriva com o vento, para leste.
        let drift = (f.pos[0] - e0) / (f.t - t0);
        assert!((drift - 5.0).abs() < 0.5, "{drift}");
    }

    #[test]
    fn inclina_contra_o_vento() {
        let mut f = Flight::new(rocket(), UP, vec![WindLayer { alt: 10.0, speed: 8.0, from: 270.0 }], 0.0);
        while f.vel[2] >= 0.0 || f.t < 1.0 {
            f.step(0.005);
        }
        assert!(f.pos[0] < -20.0, "devia subir contra o vento (oeste): {}", f.pos[0]);
    }

    #[test]
    fn perfil_de_vento() {
        let w = [WindLayer { alt: 10.0, speed: 7.0, from: 0.0 }, WindLayer { alt: 1010.0, speed: 10.0, from: 90.0 }];
        let (u, v) = wind_at(&w, 10.0);
        assert!(u.abs() < 1e-9 && (v + 7.0).abs() < 1e-9);
        let (u, v) = wind_at(&w, 510.0);
        assert!((u + 5.0).abs() < 1e-9 && (v + 3.5).abs() < 1e-9);
        assert!(wind_at(&w, 1.0).1.abs() < 7.0);
        assert!((wind_at(&w, 9e9).0 + 10.0).abs() < 1e-9);
        assert_eq!(wind_at(&[], 5.0), (0.0, 0.0));
    }
}
