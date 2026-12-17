//! Mecânica orbital do simulador de missões: onde estão a Lua e os planetas, para onde a gravidade
//! leva a nave e que queima acerta o destino. É a mesma conta de `gcs-web/src/lib/astro.ts`, que
//! desenha e planeja na interface; um teste de cada lado confere os mesmos números.
//!
//! Unidades: km, km/s e ms Unix. Referencial equatorial da data, centrado na Terra (TEME).

use crate::physics::{add, cross, scale, V3};
pub use crate::physics::{dot, norm, sub};
use std::f64::consts::{PI, TAU};

pub const DAY: f64 = 86_400_000.0;
const RAD: f64 = PI / 180.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Earth,
    Moon,
    Sun,
    Mars,
    Venus,
}

impl Body {
    pub fn mu(self) -> f64 {
        match self {
            Body::Earth => 398_600.4418,
            Body::Moon => 4902.8001,
            Body::Sun => 132_712_440_018.0,
            Body::Mars => 42_828.375,
            Body::Venus => 324_858.592,
        }
    }
    pub fn radius(self) -> f64 {
        match self {
            Body::Earth => 6378.137,
            Body::Moon => 1737.4,
            Body::Sun => 695_700.0,
            Body::Mars => 3396.2,
            Body::Venus => 6051.8,
        }
    }
    /// Esfera de influência.
    pub fn soi(self) -> f64 {
        match self {
            Body::Earth => 924_600.0,
            Body::Moon => 66_200.0,
            Body::Sun => f64::INFINITY,
            Body::Mars => 577_300.0,
            Body::Venus => 616_300.0,
        }
    }
    /// Altura abaixo da qual a atmosfera derruba a nave.
    pub fn air(self) -> f64 {
        match self {
            Body::Earth => 120.0,
            Body::Mars => 110.0,
            Body::Venus => 140.0,
            _ => 0.0,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Body::Earth => "earth",
            Body::Moon => "moon",
            Body::Sun => "sun",
            Body::Mars => "mars",
            Body::Venus => "venus",
        }
    }
}

pub fn unit(a: V3) -> V3 {
    let n = norm(a);
    if n > 0.0 { scale(a, 1.0 / n) } else { a }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub r: V3,
    pub v: V3,
}

/// Estado num instante.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub t: f64,
    pub r: V3,
    pub v: V3,
}

impl Point {
    pub fn state(&self) -> State {
        State { r: self.r, v: self.v }
    }
}

// ---------- efemérides ----------

fn centuries(ms: f64) -> f64 {
    (ms / DAY + 2_440_587.5 - 2_451_545.0) / 36_525.0
}

const OBLIQUITY: f64 = 23.4362 * RAD;
const PRECESSION: f64 = 1.3972 * 0.27 * RAD;

fn from_ecliptic(lon: f64, lat: f64, r: f64) -> V3 {
    let (x, y, z) = (r * lat.cos() * lon.cos(), r * lat.cos() * lon.sin(), r * lat.sin());
    [x, y * OBLIQUITY.cos() - z * OBLIQUITY.sin(), y * OBLIQUITY.sin() + z * OBLIQUITY.cos()]
}

/// Lua, pela série curta de Montenbruck e Gill.
pub fn moon(ms: f64) -> V3 {
    let c = centuries(ms);
    let sin = |x: f64| x.sin();
    let cos = |x: f64| x.cos();
    let l0 = 218.316_17 + 481_267.880_88 * c - 1.3972 * c;
    let l = (134.962_92 + 477_198.867_53 * c) * RAD;
    let lp = (357.525_43 + 35_999.049_44 * c) * RAD;
    let f = (93.272_83 + 483_202.018_73 * c) * RAD;
    let d = (297.850_27 + 445_267.111_35 * c) * RAD;
    let dl = 22_640.0 * sin(l) + 769.0 * sin(2.0 * l) - 4586.0 * sin(l - 2.0 * d) + 2370.0 * sin(2.0 * d) - 668.0 * sin(lp) - 412.0 * sin(2.0 * f) - 212.0 * sin(2.0 * l - 2.0 * d)
        - 206.0 * sin(l + lp - 2.0 * d) + 192.0 * sin(l + 2.0 * d) - 165.0 * sin(lp - 2.0 * d) - 125.0 * sin(d) - 110.0 * sin(l + lp) + 148.0 * sin(l - lp) - 55.0 * sin(2.0 * f - 2.0 * d);
    let s = f + ((dl + 412.0 * sin(2.0 * f) + 541.0 * sin(lp)) / 3600.0) * RAD;
    let h = f - 2.0 * d;
    let n = -526.0 * sin(h) + 44.0 * sin(l + h) - 31.0 * sin(-l + h) - 23.0 * sin(lp + h) + 11.0 * sin(-lp + h) - 25.0 * sin(-2.0 * l + f) + 21.0 * sin(-l + f);
    let r = 385_000.0 - 20_905.0 * cos(l) - 3699.0 * cos(2.0 * d - l) - 2956.0 * cos(2.0 * d) - 570.0 * cos(2.0 * l) + 246.0 * cos(2.0 * l - 2.0 * d) - 205.0 * cos(lp - 2.0 * d)
        - 171.0 * cos(l + 2.0 * d) - 152.0 * cos(l + lp - 2.0 * d);
    from_ecliptic((l0 + dl / 3600.0) * RAD + PRECESSION, ((18_520.0 * sin(s) + n) / 3600.0) * RAD, r)
}

const AU: f64 = 149_597_870.7;

/// Planeta visto do Sol, pelos elementos médios do JPL (Standish): a, e, i, L, ϖ, Ω e as taxas por século.
fn helio(b: Body, ms: f64) -> V3 {
    let (k, d): ([f64; 6], [f64; 6]) = match b {
        Body::Venus => ([0.723_335_66, 0.006_776_72, 3.394_676_05, 181.979_099_5, 131.602_467_18, 76.679_842_55], [0.000_003_9, -0.000_041_07, -0.000_788_9, 58_517.815_387_29, 0.002_683_29, -0.277_694_18]),
        Body::Mars => ([1.523_710_34, 0.093_394_1, 1.849_691_42, -4.553_432_05, -23.943_629_59, 49.559_538_91], [0.000_018_47, 0.000_078_82, -0.008_131_31, 19_140.302_684_99, 0.444_410_88, -0.292_573_43]),
        _ => ([1.000_002_61, 0.016_711_23, -0.000_015_31, 100.464_571_66, 102.937_681_93, 0.0], [0.000_005_62, -0.000_043_92, -0.012_946_68, 35_999.372_449_81, 0.323_273_64, 0.0]),
    };
    let c = centuries(ms);
    let [a, e, i, l, w, o] = std::array::from_fn(|n| k[n] + d[n] * c);
    let m = ((l - w) % 360.0) * RAD;
    let e_anom = eccentric(m, e);
    let (x, y) = (a * AU * (e_anom.cos() - e), a * AU * (1.0 - e * e).sqrt() * e_anom.sin());
    let (so, co) = ((w - o) * RAD).sin_cos();
    let (s_o, c_o) = (o * RAD + PRECESSION).sin_cos();
    let (si, ci) = (i * RAD).sin_cos();
    let px = (co * c_o - so * s_o * ci) * x + (-so * c_o - co * s_o * ci) * y;
    let py = (co * s_o + so * c_o * ci) * x + (-so * s_o + co * c_o * ci) * y;
    let pz = so * si * x + co * si * y;
    [px, py * OBLIQUITY.cos() - pz * OBLIQUITY.sin(), py * OBLIQUITY.sin() + pz * OBLIQUITY.cos()]
}

/// Posição de um corpo em relação à Terra.
pub fn position(b: Body, ms: f64) -> V3 {
    match b {
        Body::Earth => [0.0; 3],
        Body::Moon => moon(ms),
        Body::Sun => scale(helio(Body::Earth, ms), -1.0),
        _ => sub(helio(b, ms), helio(Body::Earth, ms)),
    }
}

pub fn velocity(b: Body, ms: f64) -> V3 {
    if b == Body::Earth { [0.0; 3] } else { scale(sub(position(b, ms + 60_000.0), position(b, ms - 60_000.0)), 1.0 / 120.0) }
}

fn eccentric(m: f64, e: f64) -> f64 {
    let m = (m + PI).rem_euclid(TAU) - PI;
    let mut x = if e < 0.8 { m } else { PI * m.signum() };
    for _ in 0..30 {
        let d = (x - e * x.sin() - m) / (1.0 - e * x.cos());
        x -= d;
        if d.abs() < 1e-13 {
            break;
        }
    }
    x
}

// ---------- duas massas ----------

#[derive(Clone, Copy, Debug)]
pub struct Elements {
    pub a: f64,
    pub e: f64,
    /// Graus.
    pub inc: f64,
    pub raan: f64,
    pub argp: f64,
    /// Anomalia verdadeira, graus.
    pub nu: f64,
    /// Alturas, km; `ap` infinito na fuga.
    pub pe: f64,
    pub ap: f64,
    /// Segundos.
    pub period: f64,
}

pub fn elements(s: &State, body: Body) -> Elements {
    let (mu, radius) = (body.mu(), body.radius());
    let r = norm(s.r);
    let h = cross(s.r, s.v);
    let hh = norm(h);
    let ev = sub(scale(cross(s.v, h), 1.0 / mu), scale(s.r, 1.0 / r));
    let e = norm(ev);
    let energy = dot(s.v, s.v) / 2.0 - mu / r;
    let a = -mu / (2.0 * energy);
    let n = [-h[1], h[0], 0.0];
    let node = if norm(n) > 1e-8 * hh { n } else { [1.0, 0.0, 0.0] };
    let peri = if e > 1e-6 { ev } else { node };
    let m = unit(h);
    let ahead = |from: V3, to: V3| {
        let w = (dot(from, to) / (norm(from) * norm(to))).clamp(-1.0, 1.0).acos();
        (if dot(cross(from, to), m) < 0.0 { TAU - w } else { w }) / RAD
    };
    let p = hh * hh / mu;
    Elements {
        a,
        e,
        inc: (h[2] / hh).clamp(-1.0, 1.0).acos() / RAD,
        raan: (node[1].atan2(node[0]) / RAD).rem_euclid(360.0),
        argp: ahead(node, peri),
        nu: ahead(peri, s.r),
        pe: p / (1.0 + e) - radius,
        ap: if e < 1.0 { p / (1.0 - e) - radius } else { f64::INFINITY },
        period: if e < 1.0 { TAU * (a.powi(3) / mu).sqrt() } else { f64::INFINITY },
    }
}

/// Segundos até a anomalia verdadeira `nu` (graus), numa órbita fechada.
pub fn wait_for(e: &Elements, nu: f64) -> f64 {
    let mean = |f: f64| {
        let x = 2.0 * ((1.0 - e.e).sqrt() * (f * RAD / 2.0).sin()).atan2((1.0 + e.e).sqrt() * (f * RAD / 2.0).cos());
        x - e.e * x.sin()
    };
    (mean(nu) - mean(e.nu)).rem_euclid(TAU) / TAU * e.period
}

pub fn relative(s: &State, b: Body, ms: f64) -> State {
    if b == Body::Earth { *s } else { State { r: sub(s.r, position(b, ms)), v: sub(s.v, velocity(b, ms)) } }
}

/// Corpo que manda na trajetória.
pub fn dominant(r: V3, ms: f64) -> Body {
    for b in [Body::Moon, Body::Mars, Body::Venus] {
        if norm(sub(r, position(b, ms))) < b.soi() {
            return b;
        }
    }
    if norm(r) < Body::Earth.soi() { Body::Earth } else { Body::Sun }
}

fn stumpff(z: f64) -> (f64, f64) {
    if z > 1e-6 {
        let q = z.sqrt();
        ((1.0 - q.cos()) / z, (q - q.sin()) / q.powi(3))
    } else if z < -1e-6 {
        let q = (-z).sqrt();
        ((q.cosh() - 1.0) / -z, (q.sinh() - q) / q.powi(3))
    } else {
        (0.5 - z / 24.0, 1.0 / 6.0 - z / 120.0)
    }
}

/// Velocidades de saída e chegada para ir de `r1` a `r2` em `dt` segundos, menos de uma volta.
pub fn lambert(r1: V3, r2: V3, dt: f64, mu: f64, normal: V3) -> Option<(V3, V3)> {
    let (a, b) = (norm(r1), norm(r2));
    let cosd = (dot(r1, r2) / (a * b)).clamp(-1.0, 1.0);
    let k = if dot(cross(r1, r2), normal) < 0.0 { -1.0 } else { 1.0 } * (a * b * (1.0 + cosd)).sqrt();
    if k.abs() < 1e-6 {
        return None;
    }
    let y = |z: f64| {
        let (c, s) = stumpff(z);
        a + b - k * (1.0 - z * s) / c.sqrt()
    };
    let time = |z: f64| {
        let (c, s) = stumpff(z);
        let y = y(z);
        if y < 0.0 { f64::NEG_INFINITY } else { ((y / c).powf(1.5) * s + k * y.sqrt()) / mu.sqrt() }
    };
    let (mut lo, mut hi) = (-16.0 * PI * PI, 4.0 * PI * PI - 1e-6);
    for _ in 0..70 {
        let m = (lo + hi) / 2.0;
        if time(m) < dt { lo = m } else { hi = m }
    }
    let z = (lo + hi) / 2.0;
    let yy = y(z);
    if !(yy > 0.0 && (time(z) - dt).abs() < 1.0) {
        return None;
    }
    let (f, g, gd) = (1.0 - yy / a, k * (yy / mu).sqrt(), 1.0 - yy / b);
    Some((scale(sub(r2, scale(r1, f)), 1.0 / g), scale(sub(scale(r2, gd), r1), 1.0 / g)))
}

// ---------- integração ----------

const J2: f64 = 1.082_626_68e-3;

/// Aceleração no referencial da Terra: ela, o achatamento dela e os outros corpos, que também a puxam.
pub fn accel(r: V3, ms: f64, skip: Option<Body>) -> V3 {
    let d = norm(r);
    let re = Body::Earth.radius();
    let k = -Body::Earth.mu() / d.powi(3);
    let j = if d < 100_000.0 { 1.5 * J2 * (re / d).powi(2) } else { 0.0 };
    let q = 5.0 * (r[2] / d).powi(2);
    let mut a = [k * r[0] * (1.0 + j * (1.0 - q)), k * r[1] * (1.0 + j * (1.0 - q)), k * r[2] * (1.0 + j * (3.0 - q))];
    let pull: &[Body] = if d > 2_000_000.0 { &[Body::Sun, Body::Moon, Body::Mars, Body::Venus] } else if d > 20_000.0 { &[Body::Sun, Body::Moon] } else { &[] };
    for b in pull.iter().filter(|b| Some(**b) != skip) {
        let p = position(*b, ms);
        let x = sub(p, r);
        a = add(a, scale(sub(scale(x, 1.0 / norm(x).powi(3)), scale(p, 1.0 / norm(p).powi(3))), b.mu()));
    }
    a
}

const C: [f64; 7] = [0.0, 0.2, 0.3, 0.8, 8.0 / 9.0, 1.0, 1.0];
const A: [[f64; 6]; 7] = [
    [0.0; 6],
    [0.2, 0.0, 0.0, 0.0, 0.0, 0.0],
    [3.0 / 40.0, 9.0 / 40.0, 0.0, 0.0, 0.0, 0.0],
    [44.0 / 45.0, -56.0 / 15.0, 32.0 / 9.0, 0.0, 0.0, 0.0],
    [19_372.0 / 6561.0, -25_360.0 / 2187.0, 64_448.0 / 6561.0, -212.0 / 729.0, 0.0, 0.0],
    [9017.0 / 3168.0, -355.0 / 33.0, 46_732.0 / 5247.0, 49.0 / 176.0, -5103.0 / 18_656.0, 0.0],
    [35.0 / 384.0, 0.0, 500.0 / 1113.0, 125.0 / 192.0, -2187.0 / 6784.0, 11.0 / 84.0],
];
const E: [f64; 7] = [71.0 / 57_600.0, 0.0, -71.0 / 16_695.0, 71.0 / 1920.0, -17_253.0 / 339_200.0, 22.0 / 525.0, -1.0 / 40.0];

/// Integra de `t0` a `t1` (ms), passo a passo (Dormand-Prince 5(4)). Para quando `stop` diz que sim.
pub fn propagate(s: &State, t0: f64, t1: f64, skip: Option<Body>, mut stop: impl FnMut(&Point) -> bool) -> Vec<Point> {
    let mut out = vec![Point { t: t0, r: s.r, v: s.v }];
    let total = (t1 - t0) / 1000.0;
    let dir = total.signum();
    let (mut t, mut r, mut v) = (0.0, s.r, s.v);
    // Um passo de partida à altura da órbita poupa tentativas quando se avança aos pedaços.
    let mut h = (0.02 * norm(r) / norm(v).max(0.1)).clamp(1.0, 3600.0);
    let mut k0 = (v, accel(r, t0, skip));
    for _ in 0..200_000 {
        let left = dir * (total - t);
        if left <= 1e-6 {
            break;
        }
        h = h.min(left);
        let mut k = [k0; 7];
        let (mut rr, mut vv) = (r, v);
        for i in 1..7 {
            let (mut dr, mut dv) = ([0.0; 3], [0.0; 3]);
            for j in 0..i {
                if A[i][j] != 0.0 {
                    dr = add(dr, scale(k[j].0, A[i][j]));
                    dv = add(dv, scale(k[j].1, A[i][j]));
                }
            }
            rr = add(r, scale(dr, dir * h));
            vv = add(v, scale(dv, dir * h));
            k[i] = (vv, accel(rr, t0 + (t + C[i] * dir * h) * 1000.0, skip));
        }
        let (mut er, mut ev) = ([0.0; 3], [0.0; 3]);
        for j in 0..7 {
            er = add(er, scale(k[j].0, E[j]));
            ev = add(ev, scale(k[j].1, E[j]));
        }
        let err = (norm(er) * h / (1e-4 + 1e-10 * norm(r))).max(norm(ev) * h / (1e-7 + 1e-10 * norm(v)));
        if err <= 1.0 {
            t += dir * h;
            (r, v, k0) = (rr, vv, k[6]);
            let p = Point { t: if (total - t).abs() < 1e-6 { t1 } else { t0 + t * 1000.0 }, r, v };
            out.push(p);
            if stop(&p) {
                break;
            }
        }
        h *= (0.9 * err.max(1e-10).powf(-0.2)).clamp(0.2, 5.0);
    }
    out
}

pub fn advance(s: &State, t0: f64, t1: f64) -> State {
    propagate(s, t0, t1, None, |_| false).last().unwrap().state()
}

/// Estado no instante `t` de uma lista de passos, por Hermite; fora dela, a ponta.
pub fn at(path: &[Point], t: f64) -> Point {
    let hi = path.partition_point(|p| p.t <= t);
    if hi == 0 {
        return path[0];
    }
    if hi == path.len() {
        return path[hi - 1];
    }
    let (a, b) = (&path[hi - 1], &path[hi]);
    let h = (b.t - a.t) / 1000.0;
    let x = (t - a.t) / (b.t - a.t);
    let (x2, x3) = (x * x, x * x * x);
    let r = add(add(scale(a.r, 2.0 * x3 - 3.0 * x2 + 1.0), scale(a.v, h * (x3 - 2.0 * x2 + x))), add(scale(b.r, 3.0 * x2 - 2.0 * x3), scale(b.v, h * (x3 - x2))));
    let v = add(scale(sub(b.r, a.r), (6.0 * x - 6.0 * x2) / h), add(scale(a.v, 3.0 * x2 - 4.0 * x + 1.0), scale(b.v, 3.0 * x2 - 2.0 * x)));
    Point { t, r, v }
}

/// Quando passa mais perto de `b`, e a que distância do centro, km.
pub fn closest(path: &[Point], b: Body) -> (f64, f64) {
    let d = |p: &Point| norm(sub(p.r, position(b, p.t)));
    let i = (0..path.len()).min_by(|x, y| d(&path[*x]).total_cmp(&d(&path[*y]))).unwrap_or(0);
    let (mut lo, mut hi) = (path[i.saturating_sub(1)].t, path[(i + 1).min(path.len() - 1)].t);
    let f = |t: f64| d(&at(path, t));
    while hi - lo > 1.0 {
        let (x, y) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if f(x) < f(y) { hi = y } else { lo = x }
    }
    let t = (lo + hi) / 2.0;
    (t, f(t))
}

// ---------- queimas ----------

/// Direções progrado, normal e radial (para fora).
pub fn frame(s: &State) -> [V3; 3] {
    let (p, n) = (unit(s.v), unit(cross(s.r, s.v)));
    [p, n, cross(p, n)]
}
/// Δv inercial (km/s) nos eixos da queima, em m/s.
pub fn to_node(dv: V3, rel: &State) -> V3 {
    frame(rel).map(|a| dot(dv, a) * 1000.0)
}
/// O contrário: m/s nos eixos da queima para km/s inerciais.
pub fn from_node(dv: V3, rel: &State) -> V3 {
    let f = frame(rel);
    scale(add(add(scale(f[0], dv[0]), scale(f[1], dv[1])), scale(f[2], dv[2])), 1e-3)
}

fn speed_at(r: f64, a: f64, mu: f64) -> f64 {
    (mu * (2.0 / r - 1.0 / a)).sqrt()
}

/// Velocidade só horizontal, do tamanho que leva o outro lado da órbita à altura `alt`: Δv inercial.
pub fn raise(rel: &State, alt: f64, body: Body) -> V3 {
    let r = norm(rel.r);
    let h = unit(sub(rel.v, scale(rel.r, dot(rel.v, rel.r) / (r * r))));
    sub(scale(h, speed_at(r, (r + body.radius() + alt) / 2.0, body.mu())), rel.v)
}

/// Gira o plano para `inc` graus num cruzamento do equador e leva o outro lado a `alt`.
pub fn plane(rel: &State, inc: f64, alt: f64) -> V3 {
    let up = if rel.v[2] >= 0.0 { 1.0 } else { -1.0 };
    let out = unit(rel.r);
    let east = unit(cross([0.0, 0.0, 1.0], out));
    let north = cross(out, east);
    let r = norm(rel.r);
    let vh = speed_at(r, (r + Body::Earth.radius() + alt) / 2.0, Body::Earth.mu());
    sub(add(scale(east, vh * (inc * RAD).cos()), scale(north, up * vh * (inc * RAD).sin())), rel.v)
}

/// Velocidade em `r` que escapa na direção `out` com `vinf` (Battin).
pub fn escape_velocity(r: V3, out: V3, vinf: f64, mu: f64) -> V3 {
    let (i, d) = (unit(r), norm(r));
    let k = (mu / (d * (1.0 + dot(i, out))) + vinf * vinf / 4.0).sqrt();
    add(scale(out, k + vinf / 2.0), scale(i, k - vinf / 2.0))
}

/// Resolve J·x = b, com J dado pelas colunas.
fn solve(j: [V3; 3], b: V3) -> Option<V3> {
    let det = dot(j[0], cross(j[1], j[2]));
    (det != 0.0 && det.is_finite()).then(|| [dot(b, cross(j[1], j[2])) / det, dot(j[0], cross(b, j[2])) / det, dot(j[0], cross(j[1], b)) / det])
}

/// Acerta a queima para passar por `body` à altura `pe`.
///
/// `after` dá o estado e a hora do fim da queima para um Δv (km/s, inercial): instantânea ou com
/// a duração de verdade, a conta é a mesma. Mira sem a gravidade do destino num ponto ao lado
/// dele, onde tudo é quase linear, e corrige a mira pelo que a trajetória completa faz. Com `free`
/// a hora de chegada fica solta e o Δv muda o mínimo possível.
pub fn aim(after: &dyn Fn(V3) -> (State, f64), mut dv: V3, body: Body, mut arrive: f64, pe: f64, free: bool) -> Option<V3> {
    let (mu, radius) = (body.mu(), body.radius());
    let rp = radius + pe;
    let moon = body == Body::Moon;
    let close = if moon { 0.5 } else { 5.0 };
    let t = after(dv).1;
    let impact = |x: f64, vi: f64| (x * x + 2.0 * mu * x / (vi * vi)).sqrt();
    let arrival = |dv: V3, arrive: f64| {
        let (s, t) = after(dv);
        relative(&propagate(&s, t, arrive, Some(body), |_| false).last().unwrap().state(), body, arrive)
    };
    let side = |v: V3, arrive: f64| unit(cross(v, cross(position(body, arrive), velocity(body, arrive))));
    let bump = |dv: V3, i: usize| {
        let mut w = dv;
        w[i] += 1e-6;
        w
    };
    // Passo longe demais sai da região em que a conta vale.
    let cap = |d: V3, lim: f64| if norm(d) > lim { scale(d, lim / norm(d)) } else { d };
    let mut k = 1.0;
    let mut prev: Option<(f64, f64)> = None;
    for _ in 0..12 {
        if free {
            let mut done = false;
            for n in 0..40 {
                let a = arrival(dv, arrive);
                let late = -dot(a.r, a.v) / dot(a.v, a.v);
                if late.abs() > 120.0 {
                    arrive = (arrive + (late * 1000.0).clamp(-0.5 * DAY, 0.5 * DAY)).max(t + 3_600_000.0);
                    if n % 3 != 0 {
                        continue;
                    }
                }
                let x = side(a.v, arrive);
                let y = cross(unit(a.v), x);
                let (ex, ey) = (dot(a.r, x) - impact(rp, norm(a.v)) * k, dot(a.r, y));
                if ex.hypot(ey) < close && late.abs() < 120.0 {
                    done = true;
                    break;
                }
                let j: [V3; 3] = std::array::from_fn(|i| scale(sub(arrival(bump(dv, i), arrive).r, a.r), 1e6));
                let (jx, jy) = (j.map(|d| dot(d, x)), j.map(|d| dot(d, y)));
                let (aa, bb, cc) = (dot(jx, jx), dot(jx, jy), dot(jy, jy));
                let det = aa * cc - bb * bb;
                if det.is_nan() || det <= 0.0 {
                    return None;
                }
                dv = add(dv, cap(add(scale(jx, (-ex * cc + ey * bb) / det), scale(jy, (-ey * aa + ex * bb) / det)), 0.04));
            }
            if !done {
                return None;
            }
        } else {
            let a = arrival(dv, arrive);
            let goal = scale(side(a.v, arrive), impact(rp, norm(a.v)) * k);
            for _ in 0..14 {
                let r = arrival(dv, arrive).r;
                let miss = sub(r, goal);
                if norm(miss) < close {
                    break;
                }
                let j = std::array::from_fn(|i| scale(sub(arrival(bump(dv, i), arrive).r, r), 1e6));
                dv = add(dv, cap(solve(j, scale(miss, -1.0))?, 0.15));
            }
        }
        if !dv.iter().all(|x| x.is_finite()) {
            return None;
        }
        let (s, t) = after(dv);
        let got = periapsis(&s, t, body, arrive + if moon { 3.0 } else { 10.0 } * DAY)?.1;
        if (got - pe).abs() < (pe * 0.005).max(1.0) {
            return Some(dv);
        }
        // A distância de impacto, √(rp² + 2μrp/v²), é quase linear na mira: acerta pela secante.
        let vi = norm(arrival(dv, arrive).v);
        let (y, want) = (impact((got + radius).max(radius * 0.02), vi), impact(rp, vi));
        let next = match prev {
            Some((k0, y0)) if (y - y0).abs() > 1e-6 => k + (want - y) * (k - k0) / (y - y0),
            _ => k * want / y,
        };
        prev = Some((k, y));
        k = next.clamp(-5.0, 5.0);
    }
    Some(dv)
}

/// Passagem por `body` até `until`: hora e altura do ponto mais baixo (negativa quando bate).
pub fn periapsis(s: &State, t: f64, body: Body, until: f64) -> Option<(f64, f64)> {
    let far = |p: &Point| norm(sub(p.r, position(body, p.t)));
    let path = propagate(s, t, until, None, |p| far(p) < body.soi() / 6.0);
    let e = *path.last()?;
    if far(&e) >= body.soi() / 6.0 {
        let (t, d) = closest(&path, body);
        return Some((t, d - body.radius()));
    }
    // Perto dele a hipérbole já diz o periapse, mesmo quando ele cai abaixo do chão.
    let on = propagate(&e.state(), e.t, e.t + if body == Body::Moon { 2.0 } else { 8.0 } * DAY, None, |p| far(p) < body.radius() || dot(relative(&p.state(), body, p.t).r, relative(&p.state(), body, p.t).v) > 0.0);
    let last = on.last()?;
    if far(last) < body.radius() * 1.001 {
        return Some((last.t, elements(&relative(&e.state(), body, e.t), body).pe));
    }
    let (t, d) = closest(&on, body);
    Some((t, d - body.radius()))
}

// ---------- viagens ----------

/// Δv para entrar na órbita de captura, km/s; `None`: só passa.
fn capture_dv(vinf: f64, pe: f64, ap: Option<f64>, b: Body) -> f64 {
    let rp = b.radius() + pe;
    ap.map_or(0.0, |ap| (vinf * vinf + 2.0 * b.mu() / rp).sqrt() - speed_at(rp, (rp + b.radius() + ap.max(pe)) / 2.0, b.mu()))
}

/// Uma ida: hora da queima, Δv (km/s, inercial) e chegada.
#[derive(Clone, Copy, Debug)]
pub struct Trip {
    pub depart: f64,
    pub dv: V3,
    pub arrive: f64,
}

/// Melhor saída para a Lua a partir da órbita atual, nas próximas `days` dias. Palpite de duas
/// massas: quem chama acerta com `aim`.
pub fn to_moon(s: &State, t: f64, days: f64, pe: f64, ap: Option<f64>) -> Option<Trip> {
    let period = elements(s, Body::Earth).period * 1000.0;
    if !period.is_finite() {
        return None;
    }
    let path = propagate(s, t, t + days * DAY + period, None, |_| false);
    let best = std::cell::Cell::new(None::<(f64, Trip, f64)>);
    let consider = |at_ms: f64, tof: f64| {
        let p = at(&path, at_ms);
        let arrive = at_ms + tof * DAY;
        let Some((v1, v2)) = lambert(p.r, moon(arrive), tof * DAY / 1000.0, Body::Earth.mu(), cross(p.r, p.v)) else { return };
        let dv = sub(v1, p.v);
        // Esperar também custa: entre duas parecidas, a primeira.
        let cost = norm(dv) + capture_dv(norm(sub(v2, velocity(Body::Moon, arrive))), pe, ap, Body::Moon) + 0.02 * (at_ms - t) / DAY;
        if best.get().is_none_or(|b| cost < b.0) {
            best.set(Some((cost, Trip { depart: at_ms, dv, arrive }, tof)));
        }
    };
    let mut a = t;
    while a < t + days * DAY {
        for k in 0..36 {
            for tof in [3.0, 3.5, 4.0, 4.5, 5.0] {
                consider(a + period * k as f64 / 36.0, tof);
            }
        }
        a += period.max(DAY / 4.0).min(days * DAY);
    }
    let (_, b, tof) = best.get()?;
    for k in -20..=20 {
        for d in [-0.25, 0.0, 0.25] {
            let x = b.depart + period * k as f64 / 360.0;
            if x > t {
                consider(x, tof + d);
            }
        }
    }
    best.get().map(|b| b.1)
}

/// Janela para um planeta: saída, chegada, direção e velocidade da fuga, custo em km/s.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub depart: f64,
    pub arrive: f64,
    pub out: V3,
    pub dv: f64,
}

fn window(body: Body, depart: f64, arrive: f64, alt: f64, pe: f64, ap: Option<f64>) -> Option<Window> {
    let (v1, v2) = lambert(scale(position(Body::Sun, depart), -1.0), sub(position(body, arrive), position(Body::Sun, arrive)), (arrive - depart) / 1000.0, Body::Sun.mu(), from_ecliptic(0.0, PI / 2.0, 1.0))?;
    let out = add(v1, velocity(Body::Sun, depart));
    let inn = sub(v2, sub(velocity(body, arrive), velocity(Body::Sun, arrive)));
    let (vo, r) = (norm(out), Body::Earth.radius() + alt);
    let mu = Body::Earth.mu();
    Some(Window { depart, arrive, out, dv: (vo * vo + 2.0 * mu / r).sqrt() - (mu / r).sqrt() + capture_dv(norm(inn), pe, ap, body) })
}

/// A saída mais barata de um ciclo de janelas a partir de `from`.
pub fn best_window(body: Body, from: f64, alt: f64, pe: f64, ap: Option<f64>) -> Option<Window> {
    let (lo, hi, span) = if body == Body::Mars { (120, 420, 800) } else { (80, 260, 600) };
    let mut best: Option<Window> = None;
    let mut keep = |w: Option<Window>| {
        if let Some(w) = w
            && best.is_none_or(|b| w.dv < b.dv)
        {
            best = Some(w);
        }
        best
    };
    for d in (0..=span).step_by(10) {
        for f in (lo..=hi).step_by(10) {
            keep(window(body, from + d as f64 * DAY, from + (d + f) as f64 * DAY, alt, pe, ap));
        }
    }
    for s in [5.0, 2.5, 1.0] {
        let Some(b) = keep(None) else { break };
        for x in [-s, 0.0, s] {
            for y in [-s, 0.0, s] {
                if b.depart + x * DAY >= from {
                    keep(window(body, b.depart + x * DAY, b.arrive + y * DAY, alt, pe, ap));
                }
            }
        }
    }
    best
}

/// Saída para um planeta a partir da órbita atual, na próxima volta em que ela aponta para lá.
pub fn to_planet(body: Body, s: &State, t: f64, w: &Window) -> Option<Trip> {
    // A fuga muda devagar com a data: refaz para a hora de agora.
    let w = window(body, t, w.arrive, 300.0, 400.0, None).unwrap_or(*w);
    let (out, vinf) = (unit(w.out), norm(w.out));
    let period = elements(s, Body::Earth).period * 1000.0;
    if !period.is_finite() {
        return None;
    }
    let path = propagate(s, t, t + 1.02 * period, None, |_| false);
    (0..=720)
        .map(|k| at(&path, t + period * k as f64 / 720.0))
        .map(|p| (p.t, sub(escape_velocity(p.r, out, vinf, Body::Earth.mu()), p.v)))
        .filter(|x| norm(x.1).is_finite())
        .min_by(|a, b| norm(a.1).total_cmp(&norm(b.1)))
        .map(|(depart, dv)| Trip { depart, dv, arrive: w.arrive })
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: f64 = 1_797_422_400_000.0; // 2026-12-16 12:00 UTC

    /// Os mesmos números de `astro.test.ts`: as duas contas têm de andar juntas.
    #[test]
    fn efemerides_iguais_as_da_interface() {
        for (b, p) in [
            (Body::Moon, MOON),
            (Body::Mars, MARS),
            (Body::Venus, VENUS),
            (Body::Sun, SUN),
        ] {
            let x = position(b, T);
            assert!(norm(sub(x, p)) < norm(p) * 1e-9, "{b:?}: {x:?}");
        }
    }
    const MOON: V3 = [382_012.655_772, -93_204.548_271, -24_930.610_129];
    const MARS: V3 = [-143_283_999.601_27, 53_114_338.878_276, 31_216_077.314_719];
    const VENUS: V3 = [-62_251_220.339_415, -48_024_121.849_543, -16_372_217.470_36];
    const SUN: V3 = [-14_015_302.694_006, -134_474_330.423_63, -58_283_372.691_049];

    #[test]
    fn ida_a_lua_acerta_a_altura() {
        let r = Body::Earth.radius() + 200.0;
        let (si, ci) = (28.5 * RAD).sin_cos();
        let v = (Body::Earth.mu() / r).sqrt();
        let s = State { r: [r, 0.0, 0.0], v: [0.0, v * ci, v * si] };
        let trip = to_moon(&s, T, 28.0, 100.0, Some(100.0)).unwrap();
        assert!((3.0..3.3).contains(&norm(trip.dv)), "{}", norm(trip.dv));
        let k = advance(&s, T, trip.depart);
        let after = |dv: V3| (State { r: k.r, v: add(k.v, dv) }, trip.depart);
        let dv = aim(&after, trip.dv, Body::Moon, trip.arrive, 100.0, false).unwrap();
        let (s, t) = after(dv);
        let (_, pe) = periapsis(&s, t, Body::Moon, trip.arrive + 3.0 * DAY).unwrap();
        assert!((pe - 100.0).abs() < 2.0, "{pe}");
        // Um erro de 10 m/s logo depois da queima se corrige com uns 10 m/s.
        let off = State { r: s.r, v: add(s.v, [0.01, 0.0, 0.0]) };
        let fix = aim(&|d| (State { r: off.r, v: add(off.v, d) }, t), [0.0; 3], Body::Moon, trip.arrive, 100.0, true).unwrap();
        assert!(norm(fix) < 0.011, "{}", norm(fix));
    }

    #[test]
    fn janela_de_marte() {
        let w = best_window(Body::Mars, T, 300.0, 400.0, Some(40_000.0)).unwrap();
        assert!((4.4..4.9).contains(&w.dv), "{} {}", w.dv, (w.depart - T) / DAY);
        assert!((600.0..800.0).contains(&((w.depart - T) / DAY)));
    }

    #[test]
    fn elementos_e_espera() {
        let s = State { r: [7000.0, 0.0, 0.0], v: [0.0, 8.0, 0.5] };
        let e = elements(&s, Body::Earth);
        let p = advance(&s, T, T + wait_for(&e, 180.0) * 1000.0);
        // O achatamento da Terra muda o apogeu em algumas dezenas de km.
        assert!((norm(p.r) - Body::Earth.radius() - e.ap).abs() < 60.0, "{} {}", norm(p.r) - Body::Earth.radius(), e.ap);
    }
}
