//! Estação espacial simulada, com um porto onde a nave acopla.
//!
//! A estação voa com o porto para trás: quem chega vem por trás dela, com o nariz para onde as duas
//! vão. Os eixos do porto são os do horizonte local: x para dentro dele, y à direita, z para baixo.

use crate::adcs::{Adcs, Around, Quat};
use crate::astro::State;
use crate::physics::{add, cross, norm, scale, sub, V3};
use boitata_core::msg::Docking;

/// Do centro da estação ao porto, e do centro da nave ao anel dela, m no próprio corpo.
pub const PORT: V3 = [-22.0, 0.0, 0.0];
const RING: V3 = [2.3, 0.0, 0.0];
/// Raio em que encostar conta como encostar, m.
const HULL: f64 = 2.2;

/// O que o mecanismo aceita: perto do padrão internacional de acoplagem.
pub const LATERAL: f64 = 0.10;
pub const CLOSING: f64 = 0.15;
pub const SIDE_SPEED: f64 = 0.04;
pub const ANGLE: f64 = 4.0;
/// Acima desta velocidade, m/s, encostar vira batida.
const CRASH: f64 = 1.0;

#[derive(Clone, Debug)]
pub struct Station {
    pub s: State,
    pub state: Docking,
    /// Segundos em que o aviso de toque fora dos limites ainda aparece.
    told: f64,
    /// Distância no passo anterior, para saber de que lado veio.
    last: f64,
}

/// Onde o porto está, visto do anel da nave, nos eixos do porto: m e m/s.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub pos: V3,
    /// Velocidade da nave: x positivo, chegando.
    pub vel: V3,
}

fn around(s: &State) -> Around {
    Around { rel: *s, sun: [1.0, 0.0, 0.0], earth: [1.0, 0.0, 0.0], burn: None, port: None }
}

impl Station {
    /// A `gap` (m, nos eixos do porto: quanto falta em x, para a direita e para baixo) do anel de uma
    /// nave alinhada. Devolve também a nave, parada em relação ao porto.
    pub fn near(craft: State, gap: V3) -> (Station, State) {
        let s = Station { s: craft, state: Docking::Free, told: 0.0, last: gap[0] };
        let (q, w, p) = s.port();
        let ring = sub(p.r, scale(q.out(gap), 1e-3));
        let r = sub(ring, scale(q.out(RING), 1e-3));
        let v = add(p.v, cross(w, sub(r, p.r)));
        (s, State { r, v })
    }

    /// Atitude do porto, giro dele (rad/s, inercial) e estado do centro do anel.
    pub fn port(&self) -> (Quat, V3, State) {
        let a = around(&self.s);
        let (q, w) = (a.lvlh(), a.orbital());
        let arm = scale(q.out(PORT), 1e-3);
        (q, w, State { r: add(self.s.r, arm), v: add(self.s.v, cross(w, arm)) })
    }

    pub fn view(&self, s: &State, c: &Adcs) -> View {
        let (q, w, p) = self.port();
        let arm = scale(c.q.out(RING), 1e-3);
        let ring = State { r: add(s.r, arm), v: add(s.v, cross(c.q.out(c.w), arm)) };
        let gap = sub(p.r, ring.r);
        let vel = add(sub(ring.v, p.v), cross(w, gap));
        View { pos: scale(q.inv().out(gap), 1e3), vel: scale(q.inv().out(vel), 1e3) }
    }

    /// Graus entre a nave e o alinhamento com o porto, sem contar o rolamento, e o rolamento.
    pub fn angles(&self, c: &Adcs) -> (f64, f64) {
        let e = self.port().0.inv().then(c.q).angles();
        (e[1].hypot(e[2]).to_degrees(), e[0].to_degrees())
    }

    /// Nave presa no porto.
    fn hold(&self, s: &mut State, c: &mut Adcs) {
        let (q, w, p) = self.port();
        c.q = q;
        c.goal = q;
        c.w = q.inv().out(w);
        c.rate = [0.0; 3];
        (c.push, c.jets) = ([0.0; 3], 0);
        s.r = sub(p.r, scale(q.out(RING), 1e-3));
        s.v = add(p.v, cross(w, sub(s.r, p.r)));
    }

    /// Depois que as duas andaram: encostou?
    pub fn touch(&mut self, s: &mut State, c: &mut Adcs, dt: f64) {
        if self.state == Docking::Bounced {
            self.told -= dt;
            if self.told <= 0.0 {
                self.state = Docking::Free;
            }
        }
        if self.state == Docking::Docked {
            return self.hold(s, c);
        }
        let v = self.view(s, c);
        let side = v.pos[1].hypot(v.pos[2]);
        let was = std::mem::replace(&mut self.last, v.pos[0]);
        if v.pos[0] > 0.0 || side > HULL || v.pos[0] < PORT[0] * 2.0 {
            return;
        }
        let front = was > 0.0;
        let drift = v.vel[1].hypot(v.vel[2]);
        let (tilt, roll) = self.angles(c);
        if front && side <= LATERAL && v.vel[0] <= CLOSING && drift <= SIDE_SPEED && tilt <= ANGLE && roll.abs() <= ANGLE {
            self.state = Docking::Docked;
            return self.hold(s, c);
        }
        let hit = if front { v.vel[0] } else { drift.max(v.vel[0].abs()) };
        self.state = if hit > CRASH { Docking::Crashed } else { Docking::Bounced };
        self.told = 4.0;
        // Volta por onde veio, mais devagar, e ganha um giro.
        let q = self.port().0;
        let back = if front { [-1.3 * v.vel[0].max(0.02), -0.5 * v.vel[1], -0.5 * v.vel[2]] } else { [0.0, -1.3 * v.vel[1], -1.3 * v.vel[2]] };
        s.v = add(s.v, scale(q.out(back), 1e-3));
        if front {
            s.r = sub(s.r, scale(q.out([0.02 - v.pos[0], 0.0, 0.0]), 1e-3));
            self.last = 0.02;
        }
        let kick = hit.min(1.0) * 0.05;
        c.w = add(c.w, [0.0, kick * v.pos[2].clamp(-1.0, 1.0), -kick * v.pos[1].clamp(-1.0, 1.0)]);
        c.push = [0.0; 3];
    }

    /// Solta as travas; as molas afastam a nave.
    pub fn undock(&mut self, s: &mut State) -> bool {
        if self.state != Docking::Docked {
            return false;
        }
        self.state = Docking::Free;
        let q = self.port().0;
        s.r = sub(s.r, scale(q.out([0.02, 0.0, 0.0]), 1e-3));
        s.v = sub(s.v, scale(q.out([0.06, 0.0, 0.0]), 1e-3));
        self.last = 0.02;
        true
    }

    /// Piloto de aproximação: o empurrão (m/s, no corpo) que falta para a velocidade certa daqui.
    pub fn guide(&self, s: &State, c: &Adcs) -> V3 {
        let v = self.view(s, c);
        let (x, side) = (v.pos[0], v.pos[1].hypot(v.pos[2]));
        let (tilt, roll) = self.angles(c);
        // Só avança com a mira boa e dentro de um cone; perto demais e torto, recua.
        let good = side < 0.06 + 0.04 * x && tilt < 2.0 && roll.abs() < 2.0;
        let ahead = if good { (x * 0.02).clamp(0.08, 1.2) } else if x < 5.0 { -0.1 } else { 0.0 };
        let aim = |d: f64| (d * 0.06).clamp(-0.6, 0.6);
        let want = [ahead, aim(v.pos[1]), aim(v.pos[2])];
        let need = sub(want, v.vel);
        // Não fica corrigindo milímetros por segundo.
        let dead = if x < 10.0 { 0.005 } else { 0.02 };
        if norm(need) < dead { [0.0; 3] } else { c.q.inv().out(self.port().0.out(need)) }
    }

    /// O empurrão (m/s, no corpo) que para o centro da nave em relação ao porto. O anel fica longe do centro e
    /// balança enquanto ela gira; o centro, não.
    pub fn halt(&self, s: &State, c: &Adcs) -> V3 {
        let (_, w, p) = self.port();
        let vel = add(sub(s.v, p.v), cross(w, sub(p.r, s.r)));
        c.q.inv().out(scale(vel, -1e3))
    }
}
