//! Pouso na Lua com motor: o chão, o computador de pouso e o contato.
//!
//! O computador inclina a nave e regula o motor para dar a velocidade pedida. Quem pede é o piloto
//! automático, que segue um perfil até o alvo, ou a pessoa, aos poucos, pelos manches: é como o
//! pouso semiautomático da Apollo. A rotação da Lua (uns 4 m/s no equador) fica de fora.

use crate::adcs::Quat;
use crate::astro::{unit, Body, State};
use crate::physics::{add, cross, dot, norm, scale, sub, V3};
use boitata_core::msg::Contact;
use serde::Deserialize;
use std::sync::OnceLock;

/// Aceleração de freio com que se planeja, m/s².
const BRAKE: f64 = 2.3;
/// Perto do alvo a velocidade cai com a distância, 1/s.
const CLOSE: f64 = 0.06;
/// Onde começa a descida com motor, m.
pub const START: f64 = 15_000.0;
/// O que o trem de pouso aguenta: m/s para baixo e de lado, e graus.
pub const SINK: f64 = 3.0;
pub const SLIDE: f64 = 1.5;
pub const SLOPE: f64 = 12.0;

#[derive(Deserialize)]
struct Place {
    /// Centro (m, para a frente e à direita do alvo), raio e fundura.
    craters: Vec<[f64; 4]>,
}

/// Altura do chão, m. A interface desenha este mesmo chão, do mesmo arquivo (`lib/moon-ground.ts`).
pub fn ground(x: f64, y: f64) -> f64 {
    static PLACE: OnceLock<Place> = OnceLock::new();
    let p = PLACE.get_or_init(|| serde_json::from_str(include_str!("../../gcs-web/src/assets/moon-site.json")).expect("crateras"));
    if x.abs() > 6000.0 || y.abs() > 6000.0 {
        return 0.0;
    }
    let fade = (1.0 - x.hypot(y) / 6000.0).max(0.0);
    let mut h = ((x / 97.0).sin() * (y / 121.0).cos() * 1.1 + ((x + 2.0 * y) / 260.0).sin() * 2.2) * fade;
    for [cx, cy, r, d] in &p.craters {
        let k = (x - cx).hypot(y - cy) / r;
        if k < 1.0 {
            h += -d * (1.0 - k * k) + 0.22 * d * k * k;
        } else if k < 3.0 {
            h += 0.22 * d * (-(k - 1.0) * 3.2).exp();
        }
    }
    h
}

/// Graus de inclinação do chão, medidos entre os pés da nave.
pub fn slope(x: f64, y: f64) -> f64 {
    let d = 3.0;
    ((ground(x + d, y) - ground(x - d, y)) / (2.0 * d)).hypot((ground(x, y + d) - ground(x, y - d)) / (2.0 * d)).atan().to_degrees()
}

/// Onde ela está, nos eixos do lugar: frente, direita e cima.
#[derive(Clone, Copy, Debug, Default)]
pub struct Local {
    /// Quanto já passou do alvo: negativo, ainda falta.
    pub x: f64,
    pub y: f64,
    /// Acima do nível do lugar, e acima do chão de verdade.
    pub z: f64,
    pub h: f64,
    pub v: V3,
    axes: [V3; 3],
}

#[derive(Clone, Debug)]
pub struct Lander {
    up: V3,
    fwd: V3,
    right: V3,
    /// Distância a que começou, m.
    from: f64,
    /// Velocidade pedida: frente, direita, cima.
    pub want: V3,
    pub throttle: f64,
    pub contact: Contact,
    /// No toque: descida, deslize, inclinação do chão e distância do alvo.
    pub touch: [f64; 4],
    /// Parada: posição em relação ao centro da Lua, km.
    rest: Option<V3>,
}

impl Lander {
    /// No começo da descida, a `START` de altura. Devolve também a posição em relação à Lua.
    pub fn start(sun: V3, earth: V3) -> (Lander, State) {
        // Um lugar com a Terra no céu e o Sol nem em pé nem rasante: sombras que mostram o relevo.
        let mut best = (f64::MIN, earth);
        for i in 0..40 {
            for j in 0..80 {
                let (a, b) = (((i as f64 + 0.5) / 20.0 - 1.0).asin(), j as f64 * std::f64::consts::TAU / 80.0);
                let d = [a.cos() * b.cos(), a.cos() * b.sin(), a.sin()];
                let (s, e) = (dot(d, sun).asin().to_degrees(), dot(d, earth).asin().to_degrees());
                let cost = -(s - 28.0).abs().min(60.0) - (25.0 - e).max(0.0) * 4.0 - a.to_degrees().abs() * 0.02;
                if cost > best.0 {
                    best = (cost, d);
                }
            }
        }
        let up = best.1;
        // Sol de lado.
        let fwd = unit(cross(up, sub(sun, scale(up, dot(sun, up)))));
        let right = cross(fwd, up);
        let r = Body::Moon.radius();
        let rp = r + START / 1000.0;
        let v = (Body::Moon.mu() * (2.0 / rp - 2.0 / (rp + r + 100.0))).sqrt();
        let from = (v * 1000.0).powi(2) / (2.0 * BRAKE) + BRAKE / (2.0 * CLOSE * CLOSE) + 6000.0;
        let a = from / 1000.0 / r;
        let pos = sub(scale(up, a.cos()), scale(fwd, a.sin()));
        let along = add(scale(fwd, a.cos()), scale(up, a.sin()));
        let l = Lander { up, fwd, right, from, want: [v * 1000.0, 0.0, 0.0], throttle: 0.0, contact: Contact::Flying, touch: [0.0; 4], rest: None };
        (l, State { r: scale(pos, rp), v: scale(along, v) })
    }

    pub fn local(&self, rel: &State) -> Local {
        let r = Body::Moon.radius();
        let d = norm(rel.r);
        let up = scale(rel.r, 1.0 / d);
        let x = r * dot(rel.r, self.fwd).atan2(dot(rel.r, self.up)) * 1000.0;
        let y = r * dot(up, self.right).clamp(-1.0, 1.0).asin() * 1000.0;
        let fwd = unit(cross(up, self.right));
        let right = cross(fwd, up);
        let z = (d - r) * 1000.0;
        let axes = [fwd, right, up];
        Local { x, y, z, h: z - ground(x, y), v: axes.map(|a| dot(rel.v, a) * 1000.0), axes }
    }

    /// Eixos fixos do lugar: frente, direita, baixo.
    pub fn frame(&self) -> Quat {
        Quat::from_axes(self.fwd, self.right, scale(self.up, -1.0))
    }

    /// Perfil do piloto automático: velocidade para cada ponto do caminho, e a aceleração que ela pede.
    pub fn plan(&self, l: &Local) -> (V3, V3) {
        let along = |d: f64| {
            let (s, d) = (d.signum(), d.abs());
            let join = BRAKE / (CLOSE * CLOSE);
            if d > join { (s * (2.0 * BRAKE * (d - join / 2.0)).sqrt(), -s * BRAKE) } else { (s * CLOSE * d, -s * CLOSE * CLOSE * d) }
        };
        let ((vx, ax), (vy, ay)) = (along(-l.x), along(-l.y));
        let left = (-l.x).max(0.0);
        // Altura para cada distância: rasante de longe, uns 15° no fim.
        let high = START - 1620.0;
        let h = 40.0 + 1580.0 * (1.0 - (-left / 6000.0).exp()) + high * left / self.from;
        let dh = 1580.0 / 6000.0 * (-left / 6000.0).exp() + high / self.from;
        let vz = if left.hypot(l.y) < 6.0 && l.v[0].hypot(l.v[1]) < 1.2 {
            -(0.11 * l.h).clamp(0.7, 5.0)
        } else {
            (-dh * l.v[0].max(0.0) + (h - l.z) * 0.08).clamp(-70.0, 30.0)
        };
        ([vx, vy, vz], [ax, ay, 0.0])
    }

    /// Um passo do computador de pouso: a atitude e quanto motor, pela velocidade pedida. `most` é a
    /// aceleração com o motor inteiro, m/s².
    pub fn steer(&mut self, l: &Local, push: V3, nose: V3, most: f64) -> Quat {
        let g = Body::Moon.mu() / (Body::Moon.radius() + l.z / 1000.0).powi(2) * 1000.0;
        let round = l.v[0].hypot(l.v[1]).powi(2) / ((Body::Moon.radius()) * 1000.0);
        let k = if l.h < 3000.0 { 0.35 } else { 0.12 };
        let mut a = [0, 1, 2].map(|i| push[i] + (self.want[i] - l.v[i]) * if i == 2 { k * 1.6 } else { k });
        a[2] += g - round;
        // Devagar e perto do chão não deita mais que 30°; depressa, precisa deitar para frear.
        let fast = (l.v[0].hypot(l.v[1]) - 35.0) / 40.0;
        let lean = if l.h < 2500.0 && fast < 1.0 { (0.58 + 3.0 * fast.max(0.0)) * a[2].max(g * 0.5) } else { most * 0.97 };
        let flat = a[0].hypot(a[1]);
        if flat > lean {
            (a[0], a[1]) = (a[0] * lean / flat, a[1] * lean / flat);
        }
        // Alto e em velocidade de órbita o peso some: dá para empurrar um pouco para baixo.
        a[2] = a[2].max(if l.h > 4000.0 { -0.3 * flat.min(lean) } else { 0.1 });
        let out = add(add(scale(l.axes[0], a[0]), scale(l.axes[1], a[1])), scale(l.axes[2], a[2]));
        // O motor dá o que falta no sentido em que o nariz já está.
        self.throttle = if self.contact == Contact::Flying { (dot(out, nose) / most).clamp(0.1, 1.0) } else { 0.0 };
        // A direita da nave fica na direita do lugar: em pé, a barriga olha para a frente.
        Quat::look(out, cross(out, self.right))
    }

    /// Encostou? Confere o trem de pouso.
    pub fn touch(&mut self, l: &Local, nose: V3, rel: &State) {
        if self.contact != Contact::Flying || l.h > 0.0 {
            return;
        }
        let slide = l.v[0].hypot(l.v[1]);
        let lean = dot(nose, l.axes[2]).clamp(-1.0, 1.0).acos().to_degrees();
        let ground = slope(l.x, l.y);
        self.touch = [-l.v[2], slide, ground, l.x.hypot(l.y)];
        let good = -l.v[2] <= SINK && slide <= SLIDE && ground <= SLOPE && lean <= SLOPE;
        self.contact = if good { Contact::Down } else { Contact::Crashed };
        self.throttle = 0.0;
        self.want = [0.0; 3];
        self.rest = Some(scale(rel.r, 1.0));
    }
    pub fn rest(&self) -> Option<V3> {
        self.rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Os mesmos números estão em `gcs-web/src/lib/chase.test.ts`.
    #[test]
    fn o_chao_e_o_mesmo_que_a_tela_desenha() {
        for (x, y, h) in [(0.0, 0.0, 0.3731), (-420.0, 70.0, -26.3582), (150.0, -100.0, -11.7582), (-900.0, 300.0, -14.1782), (7000.0, 0.0, 0.0)] {
            assert!((ground(x, y) - h).abs() < 1e-3, "{x} {y}: {}", ground(x, y));
        }
        assert!(slope(0.0, 0.0) < SLOPE / 2.0);
    }
}
