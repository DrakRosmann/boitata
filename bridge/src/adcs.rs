//! Controle de atitude da nave simulada: para onde ela aponta, o giro e os propulsores pequenos.
//!
//! Corpo da nave: x para o nariz, y à direita, z para baixo. Um quaternion leva do corpo ao
//! referencial inercial (TEME). Só o simulador usa isto: numa nave de verdade, quem cumpre os
//! pedidos (`fc::Guide`) é o controle de atitude dela.

use crate::astro::{unit, State};
use crate::physics::{add, cross, dot, norm, scale, sub, V3};
use boitata_core::msg::{self, Pointing};

/// Rotação (w, x, y, z).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat(pub [f64; 4]);

impl Quat {
    pub const ONE: Quat = Quat([1.0, 0.0, 0.0, 0.0]);

    /// Dos eixos do corpo vistos de fora.
    pub fn from_axes(x: V3, y: V3, z: V3) -> Quat {
        let t = x[0] + y[1] + z[2];
        let q = if t > 0.0 {
            let s = (t + 1.0).sqrt() * 2.0;
            [s / 4.0, (y[2] - z[1]) / s, (z[0] - x[2]) / s, (x[1] - y[0]) / s]
        } else if x[0] > y[1] && x[0] > z[2] {
            let s = (1.0 + x[0] - y[1] - z[2]).sqrt() * 2.0;
            [(y[2] - z[1]) / s, s / 4.0, (y[0] + x[1]) / s, (z[0] + x[2]) / s]
        } else if y[1] > z[2] {
            let s = (1.0 + y[1] - x[0] - z[2]).sqrt() * 2.0;
            [(z[0] - x[2]) / s, (y[0] + x[1]) / s, s / 4.0, (z[1] + y[2]) / s]
        } else {
            let s = (1.0 + z[2] - x[0] - y[1]).sqrt() * 2.0;
            [(x[1] - y[0]) / s, (z[0] + x[2]) / s, (z[1] + y[2]) / s, s / 4.0]
        };
        Quat(q).unit()
    }
    /// Nariz em `x` e o lado de baixo o mais perto possível de `down`.
    pub fn look(x: V3, down: V3) -> Quat {
        let x = unit(x);
        let mut z = sub(down, scale(x, dot(x, down)));
        if norm(z) < 1e-6 * norm(down).max(1e-300) {
            let other = if x[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
            z = sub(other, scale(x, dot(x, other)));
        }
        let z = unit(z);
        Quat::from_axes(x, cross(z, x), z)
    }
    /// De um giro: eixo vezes ângulo, em radianos.
    pub fn turn(v: V3) -> Quat {
        let a = norm(v);
        if a < 1e-12 {
            return Quat::ONE;
        }
        let k = (a / 2.0).sin() / a;
        Quat([(a / 2.0).cos(), v[0] * k, v[1] * k, v[2] * k])
    }
    /// O giro mais curto equivalente, eixo vezes ângulo.
    pub fn angles(self) -> V3 {
        let [w, v @ ..] = if self.0[0] < 0.0 { self.0.map(|c| -c) } else { self.0 };
        let s = norm(v);
        if s < 1e-12 { [0.0; 3] } else { scale(v, 2.0 * s.atan2(w) / s) }
    }
    pub fn unit(self) -> Quat {
        let n = self.0.iter().map(|c| c * c).sum::<f64>().sqrt();
        Quat(self.0.map(|c| c / n))
    }
    pub fn inv(self) -> Quat {
        let [w, x, y, z] = self.0;
        Quat([w, -x, -y, -z])
    }
    pub fn then(self, b: Quat) -> Quat {
        let ([aw, ax, ay, az], [bw, bx, by, bz]) = (self.0, b.0);
        Quat([aw * bw - ax * bx - ay * by - az * bz, aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx, aw * bz + ax * by - ay * bx + az * bw])
    }
    /// Do corpo para fora.
    pub fn out(self, v: V3) -> V3 {
        let [w, u @ ..] = self.0;
        let t = scale(cross(u, v), 2.0);
        add(add(v, scale(t, w)), cross(u, t))
    }
    pub fn pack(self) -> [i16; 4] {
        self.0.map(|c| (c * msg::Q as f64).round() as i16)
    }
}

/// O que há em volta: de onde saem as direções dos modos.
#[derive(Clone, Copy, Debug)]
pub struct Around {
    /// Em relação ao astro que manda ali, km e km/s.
    pub rel: State,
    /// Direções, no referencial inercial.
    pub sun: V3,
    pub earth: V3,
    pub burn: Option<V3>,
    pub port: Option<Quat>,
    /// Velocidade em relação ao ar, que gira com o astro.
    pub air: V3,
    /// Atitude que o pouso com motor pede.
    pub land: Option<Quat>,
}

impl Around {
    /// Horizonte local: x para a frente, y à direita, z para o centro do astro.
    pub fn lvlh(&self) -> Quat {
        let down = scale(self.rel.r, -1.0);
        let (x, z) = (sub(self.rel.v, scale(down, dot(self.rel.v, down) / dot(down, down))), down);
        Quat::look(x, z)
    }
    /// Giro do horizonte local, rad/s, no referencial inercial.
    pub fn orbital(&self) -> V3 {
        scale(cross(self.rel.r, self.rel.v), 1.0 / dot(self.rel.r, self.rel.r))
    }
}

/// Passo do controle, s.
const H: f64 = 0.05;
/// Giro mais rápido ao mudar de alvo, e o mais rápido que se pode pedir à mão, rad/s.
const SLEW: f64 = 0.052;
const SPIN: f64 = 0.087;
/// Aceleração do giro, rad/s², e a de empurrar, m/s².
const TORQUE: f64 = 0.0105;
pub const PUSH: f64 = 0.08;

#[derive(Clone, Debug)]
pub struct Adcs {
    pub q: Quat,
    /// Giro no corpo, rad/s.
    pub w: V3,
    /// Giro em relação ao referencial do modo.
    pub rate: V3,
    pub mode: Pointing,
    /// Atitude pedida agora.
    pub goal: Quat,
    /// Atitude segurada: inercial em `Hold`, em relação ao horizonte em `Manual`.
    base: Quat,
    /// Giro que falta somar ao que o modo pede.
    offset: Quat,
    /// Giro pedido à mão, e até onde o alvo já chegou dele: acelera no que a nave consegue seguir.
    spin: V3,
    ramp: V3,
    /// Referência do passo anterior, para saber quanto ela gira.
    seen: Option<(Pointing, Quat)>,
    /// Empurrão que falta, m/s no corpo.
    pub push: V3,
    pub jets: u16,
    /// Nave pequena gira com rodas de reação e não gasta propelente nisso.
    pub wheels: bool,
    /// Inclinação da sustentação na reentrada, rad: positiva puxa para a direita do caminho.
    pub bank: f64,
    /// Parte dos propulsores de empurrar que está disponível.
    pub power: f64,
}

/// O que um passo fez: velocidade ganha (m/s, inercial) e quanto girou a mão dos propulsores (rad/s).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moved {
    pub dv: V3,
    pub spent: f64,
}

impl Adcs {
    pub fn new(q: Quat, w: V3, wheels: bool) -> Adcs {
        Adcs { q, w, rate: w, mode: Pointing::Free, goal: q, base: q, offset: Quat::ONE, spin: [0.0; 3], ramp: [0.0; 3], seen: None, push: [0.0; 3], jets: 0, wheels, bank: 0.0, power: 1.0 }
    }
    pub fn nose(&self) -> V3 {
        self.q.out([1.0, 0.0, 0.0])
    }
    /// Graus entre onde está e onde deveria.
    pub fn error(&self) -> f64 {
        if self.mode == Pointing::Free { 0.0 } else { norm(self.q.inv().then(self.goal).angles()).to_degrees() }
    }

    pub fn point(&mut self, m: Pointing, a: &Around) {
        (self.mode, self.offset, self.spin, self.ramp, self.seen) = (m, Quat::ONE, [0.0; 3], [0.0; 3], None);
        self.base = if m == Pointing::Manual { a.lvlh().inv().then(self.q) } else { self.q };
    }
    /// Gira o alvo `deg` graus num eixo do corpo.
    pub fn turn(&mut self, axis: usize, deg: f64, a: &Around) {
        if self.mode == Pointing::Free {
            self.point(Pointing::Manual, a);
        }
        let mut v = [0.0; 3];
        v[axis] = deg.to_radians();
        self.offset = self.offset.then(Quat::turn(v)).unit();
    }
    /// Muda a velocidade de giro num eixo do corpo.
    pub fn spin(&mut self, axis: usize, deg_s: f64, a: &Around) {
        if self.mode != Pointing::Manual {
            self.point(Pointing::Manual, a);
        }
        self.spin[axis] = (self.spin[axis] + deg_s.to_radians()).clamp(-SPIN, SPIN);
        if norm(self.spin) < 1e-7 {
            self.spin = [0.0; 3];
        }
    }

    /// Atitude que o modo pede.
    fn reference(&self, a: &Around) -> Quat {
        let (r, v) = (a.rel.r, a.rel.v);
        let (down, n) = (scale(r, -1.0), cross(r, v));
        let q = match self.mode {
            Pointing::Free => return self.q,
            Pointing::Hold => self.base,
            Pointing::Manual => a.lvlh().then(self.base),
            Pointing::Prograde => Quat::look(v, down),
            Pointing::Retrograde => Quat::look(scale(v, -1.0), down),
            Pointing::Normal => Quat::look(n, down),
            Pointing::Antinormal => Quat::look(scale(n, -1.0), down),
            // De cabeça para a frente: em cima da tela fica para onde ela vai.
            Pointing::RadialOut => Quat::look(r, v),
            Pointing::Nadir => Quat::look(down, scale(v, -1.0)),
            Pointing::Sun => Quat::look(a.sun, down),
            Pointing::Earth => Quat::look(a.earth, scale(v, -1.0)),
            Pointing::Burn => Quat::look(a.burn.unwrap_or(v), down),
            // Nariz para trás e escudo na frente. Sem inclinar, a sustentação aponta para cima.
            Pointing::Entry => Quat::look(scale(a.air, -1.0), down).then(Quat::turn([-self.bank, 0.0, 0.0])),
            Pointing::Land => a.land.unwrap_or(self.q),
            Pointing::Dock => a.port.unwrap_or_else(|| Quat::look(v, down)),
        };
        q.then(self.offset).unit()
    }

    /// Anda `dt` segundos. `fuel`: há propelente para os propulsores pequenos.
    pub fn step(&mut self, dt: f64, a: &Around, fuel: bool) -> Moved {
        let mut out = Moved::default();
        self.jets = 0;
        if dt <= 0.0 {
            return out;
        }
        if self.spin != [0.0; 3] || self.ramp != [0.0; 3] {
            let most = TORQUE * 0.8 * dt;
            for i in 0..3 {
                self.ramp[i] += (self.spin[i] - self.ramp[i]).clamp(-most, most);
            }
            self.base = self.base.then(Quat::turn(scale(self.ramp, dt))).unit();
        }
        self.goal = self.reference(a);
        // O alvo também gira: com a órbita, ou porque mandaram.
        let turning = self.seen.filter(|s| s.0 == self.mode).map_or([0.0; 3], |(_, q)| scale(q.inv().then(self.goal).angles(), 1.0 / dt));
        let frame = match self.mode {
            Pointing::Free | Pointing::Hold | Pointing::Land => [0.0; 3],
            _ => a.orbital(),
        };
        self.seen = Some((self.mode, self.goal));
        if self.mode == Pointing::Free {
            self.q = self.q.then(Quat::turn(scale(self.w, dt))).unit();
            self.goal = self.q;
        } else if dt > 5.0 {
            // Tempo acelerado demais para ver a manobra: ela já acabou.
            self.q = self.goal;
            self.w = if norm(turning) < SPIN { turning } else { [0.0; 3] };
        }
        let quick = dt <= 5.0;
        // Na reentrada e no pouso ela precisa ser ligeira.
        let (slew, torque) = match self.mode {
            Pointing::Entry => (0.26, 0.06),
            Pointing::Land => (0.17, 0.08),
            _ => (SLEW, TORQUE),
        };
        let n = if quick { (dt / H).ceil() as usize } else { 1 };
        let h = dt / n as f64;
        let follow = if norm(turning) < SPIN * 1.1 { turning } else { [0.0; 3] };
        for i in 0..n {
            if quick && self.mode != Pointing::Free {
                // O alvo também anda dentro do passo; persegui-lo onde só vai chegar depois acende jato à toa.
                let ahead = dt - h * (i + 1) as f64;
                let e = self.q.inv().then(self.goal.then(Quat::turn(scale(follow, -ahead)))).angles();
                let angle = norm(e);
                // Freia a tempo de parar no alvo.
                let speed = (angle * 0.8).min((2.0 * torque * angle).sqrt() * 0.7).min(slew);
                let want = add(if angle > 1e-9 { scale(e, speed / angle) } else { [0.0; 3] }, follow);
                for (i, w) in want.into_iter().enumerate() {
                    let d = (w - self.w[i]).clamp(-torque * h, torque * h);
                    self.w[i] += d;
                    if d.abs() > torque * h * 0.4 {
                        self.jets |= 1 << (2 * i + (d < 0.0) as usize);
                        out.spent += d.abs();
                    }
                }
                self.q = self.q.then(Quat::turn(scale(self.w, h))).unit();
            }
            if fuel {
                for i in 0..3 {
                    let left = self.push[i];
                    if left != 0.0 {
                        let d = left.clamp(-PUSH * self.power * h, PUSH * self.power * h);
                        self.push[i] = if (left - d).abs() < 1e-9 { 0.0 } else { left - d };
                        let mut v = [0.0; 3];
                        v[i] = d;
                        out.dv = add(out.dv, self.q.out(v));
                        self.jets |= 1 << (6 + 2 * i + (d < 0.0) as usize);
                    }
                }
            } else {
                self.push = [0.0; 3];
            }
        }
        let f = self.q.inv().out(frame);
        self.rate = sub(self.w, f);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn around() -> Around {
        let s = State { r: [6800.0, 0.0, 0.0], v: [0.0, 5.0, 5.8] };
        Around { rel: s, sun: [0.0, 0.0, 1.0], earth: [-1.0, 0.0, 0.0], burn: None, port: None, air: s.v, land: None }
    }
    fn close(a: V3, b: V3) -> bool {
        norm(sub(a, b)) < 1e-6
    }

    #[test]
    fn quaternions() {
        let a = around();
        for m in Pointing::ALL {
            let mut c = Adcs::new(Quat::turn([0.3, -2.0, 1.0]), [0.0; 3], true);
            c.point(*m, &a);
            let q = c.reference(&a);
            let (x, y, z) = (q.out([1.0, 0.0, 0.0]), q.out([0.0, 1.0, 0.0]), q.out([0.0, 0.0, 1.0]));
            assert!(close(cross(x, y), z) && (norm(x) - 1.0).abs() < 1e-9, "{m:?}");
            assert!(norm(q.inv().then(Quat::from_axes(x, y, z)).angles()) < 1e-6, "{m:?}");
        }
        let v = [0.4, -0.2, 0.9];
        assert!(close(Quat::turn(v).angles(), v));
        // Meia-volta em y leva x para −x.
        assert!(close(Quat::turn([0.0, std::f64::consts::PI, 0.0]).out([1.0, 0.0, 0.0]), [-1.0, 0.0, 0.0]));
        // Progrado: nariz na velocidade, baixo para a Terra, direita para o antinormal.
        let mut c = Adcs::new(Quat::ONE, [0.0; 3], true);
        c.point(Pointing::Prograde, &a);
        let q = c.reference(&a);
        assert!(close(q.out([1.0, 0.0, 0.0]), unit(a.rel.v)) && close(q.out([0.0, 0.0, 1.0]), [-1.0, 0.0, 0.0]));
        assert!(close(q.out([0.0, 1.0, 0.0]), unit(scale(cross(a.rel.r, a.rel.v), -1.0))));
    }

    #[test]
    fn vira_para_e_fica() {
        let a = around();
        let mut c = Adcs::new(Quat::turn([2.0, 1.0, -0.5]), [0.05, -0.03, 0.07], false);
        c.point(Pointing::Retrograde, &a);
        let mut worst: f64 = 0.0;
        let mut spent = 0.0;
        for i in 0..2400 {
            spent += c.step(0.05, &a, true).spent;
            worst = worst.max(norm(c.w));
            assert!(i < 1800 || c.error() < 0.02, "{i}: {}", c.error());
        }
        assert!(worst < 0.12 && spent > 0.1, "{worst} {spent}");
        // Um passo de 1° e outro de 0,1° chegam sem passar do ponto.
        for deg in [1.0, 0.1] {
            c.turn(1, deg, &a);
            let goal = c.reference(&a);
            let mut far = 0.0_f64;
            for _ in 0..300 {
                c.step(0.05, &a, true);
                far = far.max(-(c.q.inv().then(goal).angles())[1].to_degrees());
            }
            assert!(far < deg * 0.1 && norm(c.q.inv().then(goal).angles()).to_degrees() < 0.01, "{deg}: {far}");
        }
    }

    #[test]
    fn giro_e_empurrao_a_mao() {
        let a = around();
        let mut c = Adcs::new(Quat::look(a.rel.v, scale(a.rel.r, -1.0)), [0.0; 3], false);
        c.spin(0, 1.0, &a);
        c.spin(0, 0.5, &a);
        for _ in 0..200 {
            c.step(0.05, &a, true);
        }
        assert!(c.mode == Pointing::Manual && (c.w[0].to_degrees() - 1.5).abs() < 0.02, "{:?}", c.rate.map(f64::to_degrees));
        c.spin(0, -1.5, &a);
        for _ in 0..300 {
            c.step(0.05, &a, true);
        }
        // Aqui o horizonte está parado: o giro que sobra é o do corpo.
        assert!(norm(c.w).to_degrees() < 0.01, "{:?}", c.w);
        // Empurra no corpo, e o ganho sai no referencial de fora.
        c.point(Pointing::Retrograde, &a);
        for _ in 0..3000 {
            c.step(0.05, &a, true);
        }
        c.push = [0.2, 0.0, -0.05];
        let mut dv = [0.0; 3];
        for _ in 0..100 {
            dv = add(dv, c.step(0.05, &a, true).dv);
        }
        assert!((norm(dv) - 0.2_f64.hypot(0.05)).abs() < 1e-6 && dot(dv, unit(a.rel.v)) < -0.199 && dv[0] > 0.049 && c.push == [0.0; 3], "{dv:?}");
        // Sem propelente, nada.
        c.push = [0.2, 0.0, 0.0];
        assert!(c.step(0.05, &a, false).dv == [0.0; 3] && c.push == [0.0; 3]);
    }
}
