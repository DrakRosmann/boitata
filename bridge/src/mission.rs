//! Missão espacial simulada: da rampa ao destino, com queimas que levam tempo e um piloto automático.
//!
//! O piloto só existe no simulador. Depois de cada queima ele olha a órbita em que está e a missão
//! do perfil e decide a próxima (`decide`); não guarda roteiro. Com o piloto desligado, a nave
//! cumpre as queimas que vierem da estação, boas ou ruins.

use crate::adcs::{Adcs, Around, Quat};
use crate::ascent::{self, Ascent, Launcher, Target};
use crate::astro::{self, aim, dominant, elements, from_node, frame, periapsis, position, propagate, relative, to_node, unit, Body, State, DAY};
use crate::dock::Station;
use crate::physics::{add, dot, norm, scale, sub, G0, V3};
use crate::planner::Site;
use crate::profile::{self, Mission as Goal, Space, SpaceStage};
use boitata_core::fc::Guide;
use boitata_core::msg::{Docking, Pointing, State as Mode};
use std::sync::mpsc::{channel, Receiver};

const GEO: f64 = 35_786.0;
const HOUR: f64 = 3_600_000.0;

impl Goal {
    pub fn body(self) -> Option<Body> {
        match self {
            Goal::Moon => Some(Body::Moon),
            Goal::Mars => Some(Body::Mars),
            Goal::Venus => Some(Body::Venus),
            _ => None,
        }
    }
}

// ---------- a nave ----------

#[derive(Clone, Debug)]
pub struct Craft {
    pub payload: f64,
    pub stages: Vec<SpaceStage>,
    pub stage: usize,
}

impl Craft {
    pub fn new(s: &Space) -> Craft {
        Craft { payload: s.payload_kg, stages: s.stages.clone(), stage: 0 }
    }
    pub fn mass(&self) -> f64 {
        self.payload + self.stages.iter().skip(self.stage).map(|s| s.dry_kg + s.prop_kg).sum::<f64>()
    }
    pub fn prop(&self) -> f64 {
        self.stages.iter().skip(self.stage).map(|s| s.prop_kg).sum()
    }
    /// m/s que ainda dá.
    pub fn dv(&self) -> f64 {
        let mut c = self.clone();
        let mut dv = 0.0;
        while let Some(s) = c.stages.get(c.stage).cloned() {
            let m = c.mass();
            dv += s.engine.isp_s * G0 * (m / (m - s.prop_kg)).ln();
            c.stages[c.stage].prop_kg = 0.0;
            if !c.drop_stage() {
                break;
            }
        }
        dv
    }
    /// Solta o estágio atual, se houver outro.
    fn drop_stage(&mut self) -> bool {
        let more = self.stage + 1 < self.stages.len();
        if more {
            self.stage += 1;
        }
        more
    }
    /// Tira dos tanques o que os propulsores pequenos gastam para dar `dv` m/s.
    fn sip(&mut self, dv: f64) {
        let m = self.mass();
        // Motor sólido não divide o propelente: vale o do estágio seguinte.
        if let Some(s) = self.stages.iter_mut().skip(self.stage).find(|s| !s.engine.solid && s.prop_kg > 0.0) {
            s.prop_kg = (s.prop_kg - m * dv / (s.engine.isp_s.min(230.0) * G0)).max(0.0);
        }
    }
    fn has_rcs(&self) -> bool {
        self.stages.iter().skip(self.stage).any(|s| !s.engine.solid && s.prop_kg > 0.0)
    }
    /// Segundos para dar `dv` m/s; infinito se não der.
    pub fn seconds(&self, mut dv: f64) -> f64 {
        let mut c = self.clone();
        let mut t = 0.0;
        while dv > 1e-9 {
            let Some(s) = c.stages.get(c.stage).cloned().filter(|s| s.engine.thrust_n > 0.0) else { return f64::INFINITY };
            let (m, ve) = (c.mass(), s.engine.isp_s * G0);
            let can = ve * (m / (m - s.prop_kg)).ln();
            let used = if can >= dv { m * (1.0 - (-dv / ve).exp()) } else { s.prop_kg };
            t += used * ve / s.engine.thrust_n;
            dv -= can;
            c.stages[c.stage].prop_kg -= used;
            if dv > 1e-9 && !c.drop_stage() {
                return f64::INFINITY;
            }
        }
        t
    }
    /// Queima por até `dt` s ou `left` m/s. Devolve (tempo, aceleração média em m/s²).
    fn fire(&mut self, dt: f64, left: f64) -> (f64, f64) {
        let Some(s) = self.stages.get(self.stage).cloned().filter(|s| s.prop_kg > 0.0 && s.engine.thrust_n > 0.0) else {
            return if self.stages.get(self.stage).is_some() && self.drop_stage() { self.fire(dt, left) } else { (0.0, 0.0) };
        };
        let (m, ve) = (self.mass(), s.engine.isp_s * G0);
        let flow = s.engine.thrust_n / ve;
        let need = m * (1.0 - (-left / ve).exp()) / flow;
        let dt = dt.min(s.prop_kg / flow).min(need);
        let used = flow * dt;
        let rest = s.prop_kg - used;
        self.stages[self.stage].prop_kg = if rest < 1e-6 { 0.0 } else { rest };
        (dt, if dt > 0.0 { ve * (m / (m - used)).ln() / dt } else { 0.0 })
    }
    pub fn thrust(&self) -> f64 {
        self.stages.get(self.stage).map_or(0.0, |s| s.engine.thrust_n)
    }
}

/// Para onde aponta o motor numa captura. Só frear deixa a nave cair durante a queima: perto de uma
/// órbita redonda, parte do empuxo segura a altura.
fn brake(s: &State, b: Body, ap: f64, pe: f64, acc: f64) -> V3 {
    let back = scale(unit(s.v), -1.0);
    if ap > pe + 1000.0 {
        return back;
    }
    let (r, out) = (norm(s.r), unit(s.r));
    let vr = dot(s.v, out);
    let side = sub(s.v, scale(out, vr));
    let w = 1.0 / 60.0;
    let up = (b.mu() / (r * r) - dot(side, side) / r - 2.0 * w * vr - w * w * (r - b.radius() - pe)) * 1000.0 / acc;
    let up = up.clamp(-0.5, 0.5);
    sub(scale(out, up), scale(unit(side), (1.0 - up * up).sqrt()))
}

/// Um passo com aceleração constante do motor, `a` em m/s² (Runge-Kutta de 4ª ordem).
fn push(s: &State, ms: f64, dt: f64, a: V3) -> State {
    let a = scale(a, 1e-3);
    let f = |r: V3, t: f64| add(astro::accel(r, ms + t * 1000.0, None), a);
    let k1 = (s.v, f(s.r, 0.0));
    let k2 = (add(s.v, scale(k1.1, dt / 2.0)), f(add(s.r, scale(k1.0, dt / 2.0)), dt / 2.0));
    let k3 = (add(s.v, scale(k2.1, dt / 2.0)), f(add(s.r, scale(k2.0, dt / 2.0)), dt / 2.0));
    let k4 = (add(s.v, scale(k3.1, dt)), f(add(s.r, scale(k3.0, dt)), dt));
    let sum = |a: V3, b: V3, c: V3, d: V3| scale(add(add(a, scale(add(b, c), 2.0)), d), dt / 6.0);
    State { r: add(s.r, sum(k1.0, k2.0, k3.0, k4.0)), v: add(s.v, sum(k1.1, k2.1, k3.1, k4.1)) }
}

/// Estado no fim de uma queima de direção fixa, centrada em `t`. `path` é a trajetória sem ela.
fn after_burn(path: &[astro::Point], t: f64, dv: V3, craft: &Craft) -> (State, f64) {
    let total = norm(dv) * 1000.0;
    let secs = craft.seconds(total);
    if !secs.is_finite() || secs < 0.5 {
        let p = astro::at(path, t);
        return (State { r: p.r, v: add(p.v, dv) }, t);
    }
    let mut ms = t - secs * 500.0;
    let mut s = astro::at(path, ms).state();
    let mut c = craft.clone();
    let dir = unit(dv);
    let mut left = total;
    // Passos de tamanho fixo em fração da queima: o resultado muda suavemente com o Δv.
    while left > 1e-9 {
        let (dt, a) = c.fire(secs / 80.0, left);
        if dt <= 0.0 {
            break;
        }
        s = push(&s, ms, dt, scale(dir, a));
        ms += dt * 1000.0;
        left -= a * dt;
    }
    (s, ms)
}

// ---------- o piloto ----------

/// Queima planejada, como a interface a mostra: hora do meio e m/s em progrado, normal e radial.
pub type Node = profile::Burn;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Steer {
    /// Direção fixa no espaço, Δv em km/s.
    Fixed(V3),
    /// Contra o movimento em volta do corpo, até o ponto mais alto da órbita cair a esta altura.
    /// O segundo número é a altura do ponto mais baixo, a manter quando a órbita é quase redonda.
    Brake(Body, f64, f64),
    /// Para onde o nariz estiver: queima à mão.
    Nose,
}

#[derive(Clone, Copy, Debug)]
struct Order {
    start: f64,
    steer: Steer,
    /// m/s que se espera gastar.
    dv: f64,
}

/// Como a missão está, para a tela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pad,
    Climb,
    /// Em voo, com algo ainda por fazer.
    Cruise,
    /// Chegou aonde queria.
    Done,
    /// Caiu, ou ficou sem propelente para terminar.
    Failed,
}

#[derive(Clone, Debug, Default)]
struct Decision {
    nodes: Vec<Node>,
    order: Option<Order>,
    /// Sem queima agora: olha de novo nesta hora.
    check: Option<f64>,
    end: Option<bool>,
}

impl Decision {
    fn done(ok: bool) -> Decision {
        Decision { end: Some(ok), ..Default::default() }
    }
    fn wait(t: f64) -> Decision {
        Decision { check: Some(t), ..Default::default() }
    }
}

#[derive(Clone)]
struct Brain {
    goal: Goal,
    parking: profile::Parking,
    capture: profile::Capture,
    /// Janela escolhida para o lançamento (planetas).
    window: Option<astro::Window>,
    /// Chegada prevista, depois da queima de saída.
    arrive: Option<f64>,
    /// Correções de rota já feitas, e até quando deixar a rota quieta.
    fixes: u32,
    quiet: f64,
    trims: u32,
    /// Já passou pelo destino.
    passed: bool,
}

impl Brain {
    fn new(s: &Space) -> Brain {
        Brain { goal: s.mission, parking: s.parking, capture: s.capture, window: None, arrive: None, fixes: 0, quiet: 0.0, trims: 0, passed: false }
    }

    fn burn(&self, s: &State, now: f64, t: f64, dv: V3, craft: &Craft) -> Decision {
        let total = norm(dv) * 1000.0;
        let secs = craft.seconds(total);
        if !secs.is_finite() {
            return Decision::done(false);
        }
        let start = (t - secs * 500.0).max(now + 5000.0);
        let p = astro::advance(s, now, t.max(start));
        let rel = relative(&p, dominant(p.r, t), t);
        Decision { nodes: vec![Node { t, dv: to_node(dv, &rel) }], order: Some(Order { start, steer: Steer::Fixed(dv), dv: total }), ..Default::default() }
    }

    fn decide(&mut self, s: &State, now: f64, craft: &Craft) -> Decision {
        let Some(body) = self.goal.body() else {
            return if self.goal == Goal::Geo { self.geo(s, now, craft) } else { Decision::done(elements(s, Body::Earth).pe > 120.0) };
        };
        let here = dominant(s.r, now);
        if here == body {
            return self.arrival(s, now, craft, body);
        }
        let e = elements(s, Body::Earth);
        match self.arrive {
            Some(arrive) if here != Body::Earth || e.e >= 1.0 || e.ap > 150_000.0 => self.cruise(s, now, craft, body, arrive),
            _ => self.depart(s, now, craft, body),
        }
    }

    /// Da órbita de estacionamento para fora.
    fn depart(&mut self, s: &State, now: f64, craft: &Craft, body: Body) -> Decision {
        let (pe, ap) = (self.capture.pe, self.capture.ap);
        let from = now + 12.0 * 60_000.0;
        let s0 = astro::advance(s, now, from);
        let budget = craft.dv() / 1000.0;
        let options: &[f64] = if body == Body::Moon { &[1.2, 28.0] } else { &[0.0] };
        for days in options {
            let trip = if body == Body::Moon {
                astro::to_moon(&s0, from, *days, pe, ap)
            } else {
                // O plano da órbita já foi escolhido para a janela: falta a volta certa.
                if self.window.is_none_or(|w| w.depart < now - 10.0 * DAY) {
                    self.window = astro::best_window(body, now, self.parking.perigee_km, pe, ap);
                }
                self.window.filter(|w| w.depart < now + 2.0 * DAY).and_then(|w| astro::to_planet(body, &s0, from, &w))
            };
            let Some(trip) = trip.filter(|t| norm(t.dv) < budget) else { continue };
            let path = propagate(&s0, from, trip.depart + 2.0 * HOUR, None, |_| false);
            let k = astro::at(&path, trip.depart);
            // Primeiro a conta instantânea, que é a que a interface mostra; depois a de verdade.
            let Some(quick) = aim(&|dv| (State { r: k.r, v: add(k.v, dv) }, trip.depart), trip.dv, body, trip.arrive, pe, false) else { continue };
            let real = aim(&|dv| after_burn(&path, trip.depart, dv, craft), quick, body, trip.arrive, pe, false).unwrap_or(quick);
            let secs = craft.seconds(norm(real) * 1000.0);
            if !secs.is_finite() {
                continue;
            }
            self.arrive = Some(trip.arrive);
            self.quiet = trip.depart + if body == Body::Moon { 6.0 * HOUR } else { 4.0 * DAY };
            let mut nodes = vec![Node { t: trip.depart, dv: to_node(quick, &k.state()) }];
            let gone = State { r: k.r, v: add(k.v, quick) };
            if let (Some(ap), Some((t, _))) = (ap, periapsis(&gone, trip.depart, body, trip.arrive + 5.0 * DAY)) {
                let p = relative(&astro::advance(&gone, trip.depart, t), body, t);
                nodes.push(Node { t, dv: to_node(astro::raise(&p, ap.max(pe), body), &p) });
            }
            return Decision { nodes, order: Some(Order { start: trip.depart - secs * 500.0, steer: Steer::Fixed(real), dv: norm(real) * 1000.0 }), ..Default::default() };
        }
        // Planeta fora da janela: espera. Lua sem propelente: não vai.
        match self.window {
            Some(w) if body != Body::Moon && w.depart > now + DAY => Decision::wait((w.depart - 0.5 * DAY).max(now + HOUR)),
            _ => Decision::done(false),
        }
    }

    /// Horas em que se confere a rota, entre a partida e a chegada.
    fn next_check(&self, now: f64, body: Body, arrive: f64) -> Option<f64> {
        let left = arrive - now;
        let steps: &[f64] = if body == Body::Moon { &[2.5, 1.0] } else { &[200.0, 100.0, 40.0, 12.0, 3.0] };
        steps.iter().map(|d| arrive - d * DAY).find(|t| *t > now + HOUR).filter(|_| left > 0.0)
    }

    fn cruise(&mut self, s: &State, now: f64, craft: &Craft, body: Body, arrive: f64) -> Decision {
        let pe = self.capture.pe;
        let moon = body == Body::Moon;
        let Some((t, got)) = periapsis(s, now, body, arrive + if moon { 4.0 } else { 20.0 } * DAY) else { return Decision::wait(now + HOUR) };
        self.arrive = Some(t);
        let lead = if moon { 20.0 } else { 120.0 } * 60_000.0;
        // Aperta a mira conforme chega perto; corrigir cedo demais gasta para apagar erro que some.
        let near = (t - now) / DAY;
        let tol = if moon { 4.0 } else { 15.0 + near * 2.0 };
        if now < self.quiet {
            return Decision::wait(self.quiet);
        }
        if (got - pe).abs() > tol && self.fixes < 8 {
            let from = now + lead;
            let path = propagate(s, now, from + HOUR, None, |_| false);
            let k = astro::at(&path, from);
            let fix = aim(&|dv| (State { r: k.r, v: add(k.v, dv) }, from), [0.0; 3], body, t, pe, true);
            if let Some(dv) = fix.filter(|d| norm(*d) < 0.5) {
                let total = norm(dv) * 1000.0;
                if total > 0.05 || near < 1.5 {
                    self.fixes += 1;
                    self.quiet = self.next_check(from, body, t).unwrap_or(0.0).min(now + 60.0 * DAY);
                    let mut d = self.burn(s, now, from, dv, craft);
                    if let Some(ap) = self.capture.ap {
                        let gone = State { r: k.r, v: add(k.v, dv) };
                        let p = relative(&astro::advance(&gone, from, t), body, t);
                        d.nodes.push(Node { t, dv: to_node(astro::raise(&p, ap.max(pe), body), &p) });
                    }
                    return d;
                }
            }
        }
        // Logo depois da esfera de influência `arrival` assume.
        Decision::wait(self.next_check(now, body, t).unwrap_or(t - if moon { 14.0 * HOUR } else { 1.5 * DAY }).max(now + HOUR))
    }

    fn arrival(&mut self, s: &State, now: f64, craft: &Craft, body: Body) -> Decision {
        let rel = relative(s, body, now);
        let e = elements(&rel, body);
        let (pe, ap) = (self.capture.pe, self.capture.ap);
        let inbound = dot(rel.r, rel.v) < 0.0;
        if e.e >= 1.0 || e.ap > body.soi() {
            let Some(ap) = ap else {
                if !inbound {
                    self.passed = true;
                    return Decision::done((10.0..pe * 3.0 + 500.0).contains(&e.pe));
                }
                let (t, _) = periapsis(s, now, body, now + 20.0 * DAY).unwrap_or((now + HOUR, 0.0));
                return Decision::wait(t + 10.0 * 60_000.0);
            };
            if !inbound {
                return Decision::done(false);
            }
            let Some((t, got)) = periapsis(s, now, body, now + 20.0 * DAY) else { return Decision::wait(now + HOUR) };
            if (got - pe).abs() > (pe * 0.08).max(8.0) && t - now > 4.0 * HOUR && self.fixes < 8 {
                return self.cruise(s, now, craft, body, t);
            }
            let p = relative(&astro::advance(s, now, t), body, t);
            let dv = astro::raise(&p, ap.max(got), body);
            let total = norm(dv) * 1000.0;
            let secs = craft.seconds(total);
            if !secs.is_finite() || got < 5.0 {
                return Decision::done(false);
            }
            return Decision { nodes: vec![Node { t, dv: to_node(dv, &p) }], order: Some(Order { start: (t - secs * 500.0).max(now + 5000.0), steer: Steer::Brake(body, ap.max(pe), pe), dv: total }), ..Default::default() };
        }
        // Em órbita dele: acerta os dois lados, primeiro o de baixo.
        let want_ap = ap.unwrap_or(pe).max(pe);
        let off = |got: f64, want: f64| (got - want).abs() > (want * 0.05).max(12.0);
        let side = if off(e.pe, pe) { Some((180.0, pe)) } else if off(e.ap, want_ap) { Some((0.0, want_ap)) } else { None };
        match side {
            Some((nu, alt)) if self.trims < 8 => {
                self.trims += 1;
                let mut wait = astro::wait_for(&e, nu);
                if wait < 600.0 {
                    wait += e.period;
                }
                let t = now + wait * 1000.0;
                let p = relative(&astro::advance(s, now, t), body, t);
                let dv = astro::raise(&p, alt, body);
                if craft.dv() < norm(dv) * 1000.0 { Decision::done(true) } else { self.burn(s, now, t, dv, craft) }
            }
            _ => Decision::done(true),
        }
    }

    /// Até a geoestacionária, em várias queimas no apogeu: o motor é fraco para uma só.
    fn geo(&mut self, s: &State, now: f64, craft: &Craft) -> Decision {
        let e = elements(s, Body::Earth);
        let max = 55.0 * 60.0;
        let shorten = |dv: V3| {
            let secs = craft.seconds(norm(dv) * 1000.0);
            if secs.is_finite() && secs > max { scale(dv, max / secs) } else { dv }
        };
        self.trims += 1;
        if self.trims > 24 {
            return Decision::done((e.pe - GEO).abs() < 300.0);
        }
        if e.inc > 0.15 || e.pe < 30_000.0 {
            // No cruzamento do equador mais alto, onde girar o plano custa menos.
            let at = |nu: f64| nu.rem_euclid(360.0);
            let nodes = [at(-e.argp), at(180.0 - e.argp)];
            let nu = if e.e < 0.02 { if astro::wait_for(&e, nodes[0]) < astro::wait_for(&e, nodes[1]) { nodes[0] } else { nodes[1] } } else if nodes[0].to_radians().cos() < nodes[1].to_radians().cos() { nodes[0] } else { nodes[1] };
            let mut wait = astro::wait_for(&e, nu);
            if wait < max * 0.7 {
                wait += e.period;
            }
            let mut t = now + wait * 1000.0;
            let mut p = astro::advance(s, now, t);
            for _ in 0..2 {
                if p.v[2].abs() > 1e-3 {
                    let dt = -p.r[2] / p.v[2];
                    if dt.abs() < e.period / 8.0 {
                        (p, t) = (astro::advance(&p, t, t + dt * 1000.0), t + dt * 1000.0);
                    }
                }
            }
            let low = norm(p.r) - Body::Earth.radius() < 25_000.0;
            let dv = if low { astro::raise(&p, GEO, Body::Earth) } else { astro::plane(&p, 0.0, GEO) };
            return self.burn(s, now, t, shorten(dv), craft);
        }
        // Falta arredondar: cada lado se acerta do lado oposto.
        let (nu, alt) = if (e.ap - GEO).abs() > 40.0 { (0.0, GEO) } else if (e.pe - GEO).abs() > 40.0 { (180.0, GEO) } else { return Decision::done(true) };
        let mut wait = astro::wait_for(&e, nu);
        if wait < 1800.0 {
            wait += e.period;
        }
        let t = now + wait * 1000.0;
        let p = astro::advance(s, now, t);
        self.burn(s, now, t, shorten(astro::raise(&p, alt, Body::Earth)), craft)
    }
}

// ---------- a missão ----------

/// O que o simulador mostra ao computador de bordo.
pub struct Mission {
    pub ascent: Option<Ascent>,
    pub craft: Craft,
    pub s: State,
    pub ms: f64,
    pub auto: bool,
    pub status: Status,
    pub nodes: Vec<Node>,
    /// Estado de que o plano parte, e quantas vezes ele mudou.
    pub origin: (f64, State),
    pub rev: u32,
    pub thrust: f64,
    /// Nariz (inercial).
    pub nose: V3,
    /// Parar a queima no meio, uma vez.
    pub cutoff: bool,
    /// Atitude, giro e propulsores pequenos.
    pub gnc: Adcs,
    /// Porto à vista, na aproximação.
    pub station: Option<Station>,
    /// Modo em que estava antes de virar para uma queima.
    before: Option<Pointing>,
    /// Parando em relação ao porto: refaz a conta a cada passo, porque a nave pode estar girando.
    halting: bool,
    space: Space,
    brain: Brain,
    order: Option<Order>,
    burning: Option<(Order, f64)>,
    check: f64,
    thinking: Option<Receiver<(Brain, Decision)>>,
    /// Segundos até a nave se soltar do lançador.
    release: f64,
    /// Decide na hora, sem outra linha de execução (testes).
    pub sync: bool,
    /// Hora em que a rampa solta o lançador, para o plano da órbita passar pelo destino.
    pub window: f64,
    /// A partir de quando a hora de lançar foi procurada.
    pub from: f64,
}

/// Plano da órbita e hora de lançar, a partir de `from`.
pub fn schedule(space: &Space, site: Site, from: f64) -> (f64, Target, Option<astro::Window>) {
    let p = &space.parking;
    // Uma órbita só passa por onde o destino está se inclinar pelo menos até a latitude dele.
    let reach = |inc: f64, d: V3| inc.max(unit(d)[2].asin().abs().to_degrees() + 1.0);
    let mut inc = p.inc;
    let mut planet = None;
    let t = match space.mission.body() {
        Some(Body::Moon) => {
            let d = |ms: f64| astro::moon(ms + 4.1 * DAY);
            inc = reach(inc, d(from));
            ascent::window(site, inc, from, &d)
        }
        Some(b) => {
            planet = astro::best_window(b, from, p.perigee_km, space.capture.pe, space.capture.ap);
            planet.map_or(from, |w| {
                inc = reach(inc, w.out);
                ascent::window(site, inc, (w.depart - 0.5 * DAY).max(from), &|_| w.out)
            })
        }
        None => from,
    };
    (t, Target { n: ascent::plane_from(site, inc, t), pe: p.perigee_km, ap: p.apogee_km }, planet)
}

/// Giro com que o lançador larga a nave, rad/s.
const TUMBLE: V3 = [0.056, -0.037, 0.07];
/// Com quanto tempo de antecedência a nave vira para a queima, ms.
const TURN_AHEAD: f64 = 180_000.0;

/// Recém-solta: girando, e já tentando parar.
fn tumbling(s: &State, craft: &Craft) -> Adcs {
    let mut c = Adcs::new(Quat::look(s.v, scale(s.r, -1.0)), TUMBLE, craft.mass() < 1500.0);
    c.mode = Pointing::Hold;
    c
}

impl Mission {
    /// Na rampa, com o lançador por baixo. `from`: antes disto não lança.
    pub fn launch(space: &Space, l: &Launcher, site: Site, from: f64) -> Mission {
        let craft = Craft::new(space);
        let (window, target, planet) = schedule(space, site, from);
        let climb = ascent::plan(l, craft.mass(), site, target, window);
        // O relógio da rampa começa pouco antes da hora de lançar.
        let now = window - 600_000.0;
        let a = Ascent::new(l.clone(), craft.mass(), site, target, climb.kick, now);
        let s = a.state();
        let mut m = Mission { ascent: Some(a), status: Status::Pad, window, from, ..Mission::orbiting(space, s, now) };
        m.brain.window = planet;
        m
    }

    /// Já em órbita.
    pub fn orbiting(space: &Space, s: State, ms: f64) -> Mission {
        let craft = Craft::new(space);
        let gnc = tumbling(&s, &craft);
        Mission {
            gnc, station: None, before: None, halting: false, ascent: None, craft, s, ms, auto: true, status: Status::Cruise, nodes: vec![], origin: (ms, s), rev: 0, thrust: 0.0, nose: unit(s.v), cutoff: false,
            space: space.clone(), brain: Brain::new(space), order: None, burning: None, check: ms + 60_000.0, thinking: None, release: 25.0, sync: false, window: ms, from: ms,
        }
    }

    /// Solta atrás de uma estação, torta e fora do eixo do porto, com a mão de quem pilota no comando.
    pub fn approach(space: &Space, s: State, ms: f64) -> Mission {
        let mut m = Mission::orbiting(space, s, ms);
        let (st, craft) = Station::near(s, [180.0, 14.0, -9.0]);
        let tilt = [0.26, -0.19, 0.14];
        m.gnc = Adcs::new(st.port().0.then(Quat::turn(tilt)), [0.0; 3], false);
        (m.s, m.station, m.auto, m.origin) = (craft, Some(st), false, (ms, craft));
        let a = m.around();
        m.gnc.point(Pointing::Manual, &a);
        m
    }

    /// Acendeu. Segurar a contagem não perde a janela: a hora de lançar é esta.
    pub fn ignite(&mut self) {
        if let Some(a) = self.ascent.as_mut().filter(|a| a.phase == ascent::Phase::Pad) {
            a.wait(self.window);
            a.ignite();
        }
    }

    pub fn body(&self) -> Body {
        dominant(self.s.r, self.ms)
    }
    pub fn separated(&self) -> bool {
        self.ascent.is_none()
    }
    pub fn burning(&self) -> bool {
        self.burning.is_some()
    }

    /// Na subida e nas queimas a física anda em passos curtos.
    pub fn fine(&self) -> bool {
        !self.separated()
    }

    /// Aceleração do tempo que ainda deixa ver o que acontece.
    pub fn cap(&self) -> f64 {
        if self.thinking.is_some() {
            return 1.0;
        }
        // Perto da estação, tudo acontece em metros.
        if self.station.is_some() {
            return 20.0;
        }
        match self.status {
            Status::Pad => 1.0,
            Status::Climb => 30.0,
            _ if self.burning() => 120.0,
            // Chega devagar à próxima queima.
            _ => self.order.map_or(864_000.0, |o| ((o.start - self.ms) / 500.0).clamp(5.0, 864_000.0)),
        }
    }
    /// Aceleração que conta a missão em poucos minutos, sem ninguém mexer.
    pub fn pace(&self) -> f64 {
        let x = match self.status {
            Status::Pad => 1.0,
            Status::Climb => 8.0,
            _ if self.burning.is_some_and(|b| b.0.steer == Steer::Nose) => 1.0,
            Status::Done | Status::Failed => 60.0,
            _ if self.station.is_some() => 1.0,
            _ => match (&self.burning, self.order) {
                (Some((o, _)), _) => self.craft.seconds(o.dv).min(7200.0).max(40.0) / 8.0,
                (None, Some(o)) => ((o.start - self.ms) / 1000.0 / 3.0).max(30.0),
                _ => ((self.check - self.ms) / 1000.0 / 3.0).max(30.0),
            },
        };
        x.clamp(1.0, self.cap())
    }

    /// Segundos até pouco antes do próximo acontecimento.
    pub fn jump(&self) -> f64 {
        if !self.separated() || self.station.is_some() || self.thinking.is_some() || self.status != Status::Cruise {
            return 0.0;
        }
        match (&self.burning, self.order) {
            (Some((o, _)), _) => self.craft.seconds(o.dv).min(7200.0) + 1.0,
            (None, Some(o)) => ((o.start - self.ms) / 1000.0 - 10.0).max(0.0),
            _ if self.auto && self.check.is_finite() => ((self.check - self.ms) / 1000.0).max(0.0),
            _ => 0.0,
        }
    }

    /// Queimas pedidas pela estação: o piloto automático sai.
    pub fn fly(&mut self, nodes: Vec<Node>) {
        self.auto = false;
        self.thinking = None;
        self.nodes = nodes;
        self.nodes.retain(|n| n.t > self.ms + 2000.0);
        self.nodes.sort_by(|a, b| a.t.total_cmp(&b.t));
        self.order = None;
        self.origin = (self.ms, self.s);
        if self.status == Status::Done || self.status == Status::Failed && self.separated() && self.body_height() > 0.0 {
            self.status = Status::Cruise;
        }
        self.line_up();
        self.rev += 1;
    }
    pub fn set_auto(&mut self, on: bool) {
        self.halting &= !on;
        if on != self.auto {
            self.auto = on;
            self.order = None;
            self.nodes.clear();
            self.rev += 1;
            self.check = self.ms;
            if on && self.status != Status::Failed && self.separated() && self.station.as_ref().is_none_or(|s| s.state != Docking::Docked) {
                self.status = Status::Cruise;
            }
        }
    }

    /// Prepara a primeira queima da lista, sem o piloto.
    fn line_up(&mut self) {
        self.order = self.nodes.first().map(|n| {
            let p = astro::advance(&self.s, self.ms, n.t);
            let rel = relative(&p, dominant(p.r, n.t), n.t);
            let dv = from_node(n.dv, &rel);
            let total = norm(dv) * 1000.0;
            // Sem propelente para tudo, queima o que houver.
            let secs = self.craft.seconds(total.min(self.craft.dv() * 0.9999));
            Order { start: n.t - if secs.is_finite() { secs * 500.0 } else { 0.0 }, steer: Steer::Fixed(dv), dv: total }
        });
    }

    fn body_height(&self) -> f64 {
        let b = self.body();
        norm(relative(&self.s, b, self.ms).r) - b.radius()
    }

    fn think(&mut self) {
        if self.thinking.is_none() {
            let (mut brain, s, ms, craft) = (self.brain.clone(), self.s, self.ms, self.craft.clone());
            let (tx, rx) = channel();
            let work = move || {
                let d = brain.decide(&s, ms, &craft);
                let _ = tx.send((brain, d));
            };
            if self.sync { work() } else { drop(std::thread::spawn(work)) }
            self.thinking = Some(rx);
            self.origin = (self.ms, self.s);
        }
        let Some((brain, d)) = self.thinking.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.thinking = None;
        self.brain = brain;
        (self.nodes, self.order) = (d.nodes, d.order);
        self.check = d.check.unwrap_or(f64::INFINITY);
        if let Some(ok) = d.end {
            self.status = if ok { Status::Done } else { Status::Failed };
        }
        self.rev += 1;
    }

    /// Avança até `dt` segundos e devolve quanto andou: para na hora de cada queima.
    pub fn step(&mut self, dt: f64) -> f64 {
        if let Some(a) = &mut self.ascent {
            let before = a.phase;
            if before == ascent::Phase::Pad {
                a.wait((a.ms + dt * 1000.0).min(self.window - 5000.0));
            } else {
                a.step(dt);
            }
            (self.s, self.ms, self.thrust, self.nose) = (a.state(), a.ms, a.thrust, a.nose);
            self.status = match a.phase {
                ascent::Phase::Pad => Status::Pad,
                ascent::Phase::Lost => Status::Failed,
                _ => Status::Climb,
            };
            if before == ascent::Phase::Orbit {
                self.release -= dt;
                if self.release <= 0.0 {
                    self.ascent = None;
                    self.status = Status::Cruise;
                    self.s.v = add(self.s.v, scale(unit(self.s.v), 5e-4));
                    self.gnc = tumbling(&self.s, &self.craft);
                    self.check = self.ms + 90_000.0;
                    self.origin = (self.ms, self.s);
                    self.rev += 1;
                    if !self.auto {
                        self.line_up();
                    }
                }
            }
            return dt;
        }
        let used = self.coast(dt);
        self.steer(used);
        used
    }

    /// O que há em volta da nave agora.
    pub fn around(&self) -> Around {
        let dir = |b: Body| unit(sub(position(b, self.ms), self.s.r));
        let burn = match (&self.burning, self.order) {
            (Some((o, _)), _) if o.steer != Steer::Nose => Some(self.nose),
            (None, Some(Order { steer: Steer::Fixed(dv), .. })) => Some(unit(dv)),
            _ => None,
        };
        Around { rel: relative(&self.s, self.body(), self.ms), sun: dir(Body::Sun), earth: dir(Body::Earth), burn, port: self.station.as_ref().map(|s| s.port().0) }
    }

    /// Atitude, propulsores pequenos e contato com a estação, depois que a nave andou `dt` segundos.
    fn steer(&mut self, dt: f64) {
        if dt <= 0.0 {
            return;
        }
        // A estação anda junto, antes de qualquer conta entre as duas.
        if let Some(st) = &mut self.station {
            st.s = astro::advance(&st.s, self.ms - dt * 1000.0, self.ms);
        }
        let a = self.around();
        // Antes de uma queima planejada a nave vira sozinha, e depois volta ao que fazia.
        let soon = a.burn.is_some() && self.order.is_none_or(|o| o.start - self.ms < TURN_AHEAD);
        if soon && self.before.is_none() && self.gnc.mode != Pointing::Burn {
            self.before = Some(self.gnc.mode);
            self.gnc.point(Pointing::Burn, &a);
        } else if !soon && let Some(m) = self.before.take() {
            self.gnc.point(m, &a);
        }
        if let Some(st) = &self.station {
            if st.state == Docking::Docked {
                (self.gnc.push, self.gnc.mode) = ([0.0; 3], Pointing::Dock);
            } else if self.auto && st.state != Docking::Crashed {
                if self.gnc.mode != Pointing::Dock {
                    self.gnc.point(Pointing::Dock, &a);
                }
                if self.gnc.push == [0.0; 3] {
                    self.gnc.push = st.guide(&self.s, &self.gnc);
                }
            } else if self.halting {
                self.gnc.push = st.halt(&self.s, &self.gnc);
                if norm(self.gnc.push) < 1e-3 {
                    (self.gnc.push, self.halting) = ([0.0; 3], false);
                }
            }
        }
        let pushing = self.gnc.push != [0.0; 3];
        let moved = self.gnc.step(dt, &a, self.craft.has_rcs());
        self.s.v = add(self.s.v, scale(moved.dv, 1e-3));
        // Uma nave pequena gira com rodas; numa grande, o braço é de uns 2 m.
        self.craft.sip(norm(moved.dv) + if self.gnc.wheels { 0.0 } else { moved.spent * 0.55 });
        if let Some(st) = &mut self.station {
            let was = st.state;
            st.touch(&mut self.s, &mut self.gnc, dt);
            if st.state != was {
                match st.state {
                    Docking::Docked => self.status = Status::Done,
                    Docking::Crashed => self.status = Status::Failed,
                    _ => {}
                }
            }
        }
        if pushing && self.gnc.push == [0.0; 3] && self.station.is_none() {
            // Mudou de órbita: o plano parte daqui.
            self.replan();
        }
    }

    fn replan(&mut self) {
        self.origin = (self.ms, self.s);
        self.rev += 1;
        if !self.auto {
            self.nodes.retain(|n| n.t > self.ms);
            self.line_up();
        }
    }

    /// O modo da nave diz para onde ela aponta enquanto ninguém pede outra coisa.
    pub fn set_mode(&mut self, m: Mode) {
        let p = match m {
            Mode::Detumble => Pointing::Hold,
            Mode::Safe => Pointing::Sun,
            Mode::Science => Pointing::Nadir,
            Mode::Downlink => Pointing::Earth,
            _ => Pointing::Prograde,
        };
        let a = self.around();
        self.before = None;
        self.gnc.point(p, &a);
        self.gnc.push = [0.0; 3];
    }

    /// Pedido da estação ao controle de atitude.
    pub fn guide(&mut self, g: Guide) {
        if !self.separated() || self.status == Status::Failed {
            return;
        }
        let a = self.around();
        let docked = self.station.as_ref().is_some_and(|s| s.state == Docking::Docked);
        if !matches!(g, Guide::Point(_) | Guide::Turn { .. } | Guide::Spin { .. }) {
            self.halting = false;
        }
        // Com as mãos no comando, o piloto automático sai. Longe da estação, só olhar para outro lado não o atrapalha;
        // perto dela, só olhar para o porto, que é o que ele já faz.
        if self.station.is_some() && g != Guide::Point(Pointing::Dock) || matches!(g, Guide::Translate(_) | Guide::Burn(_)) {
            self.set_auto(false);
        }
        match g {
            Guide::Undock => {
                if let Some(s) = &mut self.station
                    && s.undock(&mut self.s)
                {
                    self.status = Status::Cruise;
                    self.gnc.point(Pointing::Dock, &a);
                }
            }
            Guide::Cut => {
                self.gnc.push = [0.0; 3];
                if self.burning.is_some() {
                    self.finish();
                }
            }
            _ if docked => {}
            Guide::Point(p) => {
                self.before = None;
                self.gnc.point(p, &a);
            }
            Guide::Turn { axis, deg } => self.gnc.turn(axis, deg as f64, &a),
            Guide::Spin { axis, deg_s } => self.gnc.spin(axis, deg_s as f64, &a),
            // Zerado, é para parar: esquece o que faltava empurrar e, perto da estação, anula a velocidade até o porto.
            Guide::Translate([0.0, 0.0, 0.0]) => (self.gnc.push, self.halting) = ([0.0; 3], self.station.is_some()),
            Guide::Translate(v) => {
                for (p, v) in self.gnc.push.iter_mut().zip(v) {
                    *p = (*p + v as f64).clamp(-20.0, 20.0);
                }
            }
            Guide::Burn(dv) => {
                if self.burning.is_none() {
                    let dv = (dv as f64).min(self.craft.dv() * 0.9999);
                    self.burning = Some((Order { start: self.ms, steer: Steer::Nose, dv }, dv));
                }
            }
        }
    }

    /// Anda na trajetória, com as queimas.
    fn coast(&mut self, dt: f64) -> f64 {
        self.thrust = 0.0;
        if self.status == Status::Failed && self.body_height() <= 0.0 {
            self.ms += dt * 1000.0;
            return dt;
        }
        if self.burning.is_some() {
            return self.burn(dt);
        }
        if self.thinking.is_some() || (self.auto && self.station.is_none() && self.order.is_none() && self.status == Status::Cruise && self.ms >= self.check) {
            self.think();
            // Enquanto pensa, o relógio quase para.
            if self.thinking.is_some() {
                return 0.0;
            }
        }
        let mut end = self.ms + dt * 1000.0;
        if let Some(o) = self.order {
            end = end.min(o.start);
        } else if self.auto && self.station.is_none() && self.status == Status::Cruise {
            end = end.min(self.check.max(self.ms));
        }
        let from = self.ms;
        if end > self.ms {
            let path = propagate(&self.s, self.ms, end, None, |p| {
                let b = dominant(p.r, p.t);
                norm(sub(p.r, position(b, p.t))) - b.radius() < b.air().max(0.1) * 0.8
            });
            let p = path.last().unwrap();
            (self.s, self.ms) = (p.state(), p.t);
            let b = self.body();
            if self.body_height() < b.air().max(0.1) * 0.8 {
                // Bateu ou entrou na atmosfera: acabou.
                (self.status, self.order, self.ms) = (Status::Failed, None, end);
                let k = (b.radius() - 0.01) / (self.body_height() + b.radius());
                let rel = relative(&self.s, b, self.ms);
                self.s = State { r: add(position(b, self.ms), scale(rel.r, k)), v: astro::velocity(b, self.ms) };
                self.nodes.clear();
                self.rev += 1;
            }
        }
        if let Some(o) = self.order.filter(|o| self.ms >= o.start - 1.0) {
            self.order = None;
            self.burning = Some((o, o.dv));
        } else if let Some(Order { steer, .. }) = self.order {
            // Vira para a direção da queima com antecedência.
            if let Steer::Fixed(dv) = steer {
                self.nose = unit(dv);
            }
        } else {
            self.nose = frame(&relative(&self.s, self.body(), self.ms))[0];
        }
        (self.ms - from) / 1000.0
    }

    fn burn(&mut self, dt: f64) -> f64 {
        let Some((o, mut left)) = self.burning else { return 0.0 };
        let mut t = 0.0;
        let mut done = false;
        while t < dt && !done {
            let h = (dt - t).min(1.0);
            let dir = match o.steer {
                Steer::Nose => self.gnc.nose(),
                Steer::Fixed(dv) => unit(dv),
                Steer::Brake(b, ap, pe) => brake(&relative(&self.s, b, self.ms), b, ap, pe, self.craft.thrust() / self.craft.mass()),
            };
            self.nose = dir;
            let lim = if let Steer::Brake(..) = o.steer { f64::MAX } else { left };
            let (used, a) = self.craft.fire(h, lim);
            if used <= 0.0 {
                done = true;
                break;
            }
            self.s = push(&self.s, self.ms, used, scale(dir, a));
            self.ms += used * 1000.0;
            t += used;
            left -= a * used;
            self.thrust = self.craft.thrust();
            done = match o.steer {
                Steer::Fixed(_) | Steer::Nose => left <= 1e-6,
                Steer::Brake(b, ap, pe) => {
                    let e = elements(&relative(&self.s, b, self.ms), b);
                    // Passou muito do previsto: para antes de cair.
                    // Quase redonda, vale a energia: o ponto mais alto oscila demais no fim.
                    let there = if ap > pe + 1000.0 { e.ap <= ap } else { e.a <= b.radius() + (ap + pe) / 2.0 };
                    (e.e < 1.0 && there) || e.pe < b.air() * 0.5 + 5.0 || left < -o.dv * 0.5
                }
            };
            if self.cutoff && o.dv > 30.0 && left < o.dv * 0.4 {
                (self.cutoff, done) = (false, true);
            }
        }
        self.burning = (!done).then_some((o, left));
        if done {
            self.burning = Some((o, left));
            self.finish();
        }
        t.max(1e-3)
    }

    /// O motor apagou: confere a rota e prepara a queima seguinte.
    fn finish(&mut self) {
        let Some((o, _)) = self.burning.take() else { return };
        if self.craft.stages.get(self.craft.stage).is_some_and(|s| s.engine.solid) && o.dv > 100.0 {
            self.craft.drop_stage();
        }
        self.check = self.ms + 60_000.0;
        self.origin = (self.ms, self.s);
        if self.auto {
            self.nodes.clear();
        } else {
            if o.steer != Steer::Nose && !self.nodes.is_empty() {
                self.nodes.remove(0);
            }
            self.nodes.retain(|n| n.t > self.ms);
            self.line_up();
        }
        self.rev += 1;
    }

    /// O destino tapa a nave para quem está na Terra.
    pub fn hidden(&self) -> bool {
        let b = self.body();
        if matches!(b, Body::Earth | Body::Sun) {
            return false;
        }
        let p = position(b, self.ms);
        let dir = unit(self.s.r);
        let along = dot(p, dir);
        along > 0.0 && along < norm(self.s.r) && norm(sub(p, scale(dir, along))) < b.radius()
    }

    pub fn goal(&self) -> Goal {
        self.space.mission
    }
    /// Hora da próxima queima ou da próxima conferência da rota.
    pub fn next(&self) -> Option<f64> {
        self.order.map(|o| o.start).or(Some(self.check).filter(|t| self.separated() && self.auto && self.status == Status::Cruise && t.is_finite()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ascent::launchers;
    use crate::profile::presets;

    const T: f64 = 1_797_422_400_000.0;
    const CLA: Site = Site { lat: -2.3733, lon: -44.3964, elev: 40.0 };
    const CAPE: Site = Site { lat: 28.5623, lon: -80.5774, elev: 3.0 };

    fn run(id: &str, l: usize, site: Site, cut: bool) -> Mission {
        let p = presets().into_iter().find(|p| p.0 == id).unwrap().1;
        let mut m = Mission::launch(&p.space, &launchers()[l], site, T);
        m.sync = true;
        m.cutoff = cut;
        m.ignite();
        let t0 = m.ms;
        let mut was = (m.status, false, m.rev);
        for _ in 0..3_000_000 {
            m.step(if m.fine() { 0.05 } else if m.burning() { 2.0 } else { 20_000.0 });
            let now = (m.status, m.burning(), m.rev);
            if now != was {
                let b = m.body();
                let e = elements(&relative(&m.s, b, m.ms), b);
                println!("  T+{:8.3} d {:?} {} em {} pe {:.0} ap {:.0} inc {:.2} | Δv {:.0} massa {:.0} | {:?}", (m.ms - t0) / DAY, m.status, if m.burning() { "queimando" } else { "" }, b.name(), e.pe, e.ap, e.inc, m.craft.dv(), m.craft.mass(), m.nodes.iter().map(|n| (((n.t - t0) / DAY * 100.0).round() / 100.0, n.dv.map(|x| x.round()))).collect::<Vec<_>>());
                was = now;
            }
            if matches!(m.status, Status::Done | Status::Failed) {
                break;
            }
        }
        m
    }
    fn orbit(m: &Mission) -> (Body, astro::Elements) {
        let b = m.body();
        (b, elements(&relative(&m.s, b, m.ms), b))
    }

    #[test]
    fn satelites() {
        for (id, l) in [("nave", 0), ("observacao", 0)] {
            assert_eq!(run(id, l, CLA, false).status, Status::Done, "{id}");
        }
        let m = run("geo", 1, CLA, false);
        let (_, e) = orbit(&m);
        assert!(m.status == Status::Done && (e.pe - GEO).abs() < 100.0 && (e.ap - GEO).abs() < 100.0 && e.inc < 0.3, "{e:?}");
    }

    #[test]
    fn da_rampa_a_orbita_da_lua() {
        for site in [CLA, CAPE] {
            let m = run("lua", 1, site, false);
            let (b, e) = orbit(&m);
            assert!(m.status == Status::Done && b == Body::Moon && (e.pe - 100.0).abs() < 25.0 && (e.ap - 100.0).abs() < 25.0, "{:?} {e:?}", m.status);
        }
    }

    #[test]
    fn motor_que_apaga_no_meio_nao_acaba_com_a_missao() {
        let m = run("lua", 1, CLA, true);
        assert!(m.status == Status::Done && m.body() == Body::Moon);
    }

    #[test]
    fn passagem_pela_lua() {
        let m = run("lua_passagem", 0, CAPE, false);
        assert!(m.status == Status::Done && m.body() == Body::Moon);
    }

    #[test]
    fn marte_e_venus() {
        for (id, body) in [("marte", Body::Mars), ("venus", Body::Venus)] {
            let m = run(id, 1, CAPE, false);
            let (b, e) = orbit(&m);
            assert!(m.status == Status::Done && b == body && e.e < 1.0, "{id}: {:?} {e:?}", m.status);
        }
    }

    #[test]
    fn plano_da_estacao_desliga_o_piloto() {
        let p = presets().into_iter().find(|p| p.0 == "lua").unwrap().1;
        let r = Body::Earth.radius() + 300.0;
        let mut m = Mission::orbiting(&p.space, State { r: [r, 0.0, 0.0], v: [0.0, (Body::Earth.mu() / r).sqrt(), 0.0] }, T);
        m.fly(vec![Node { t: T + 600_000.0, dv: [100.0, 0.0, 0.0] }]);
        assert!(!m.auto);
        while m.ms < T + 700_000.0 {
            m.step(10.0);
        }
        let e = elements(&m.s, Body::Earth);
        // 100 m/s a 300 km levantam o outro lado uns 350 km.
        assert!((620.0..690.0).contains(&e.ap) && m.nodes.is_empty() && !m.burning(), "{e:?}");
    }

    fn circle(alt: f64, inc: f64) -> State {
        let r = Body::Earth.radius() + alt;
        let (s, c) = inc.to_radians().sin_cos();
        State { r: [r, 0.0, 0.0], v: scale([0.0, c, s], (Body::Earth.mu() / r).sqrt()) }
    }
    fn capsule() -> Mission {
        let p = presets().into_iter().find(|p| p.0 == "capsula").unwrap().1;
        Mission::approach(&p.space, circle(420.0, 51.6), T)
    }
    fn seen(m: &Mission) -> crate::dock::View {
        m.station.as_ref().unwrap().view(&m.s, &m.gnc)
    }
    fn run_for(m: &mut Mission, secs: f64) {
        for _ in 0..(secs / 0.05) as usize {
            m.step(0.05);
        }
    }

    #[test]
    fn perto_da_estacao_ninguem_se_mexe_sozinho() {
        let mut m = capsule();
        let v = seen(&m);
        assert!((v.pos[0] - 180.0).abs() < 1.0 && norm(v.vel) < 0.02, "{v:?}");
        run_for(&mut m, 120.0);
        let w = seen(&m);
        // Só a diferença de gravidade, centímetros por segundo depois de dois minutos.
        assert!(norm(sub(w.pos, v.pos)) < 2.0 && norm(w.vel) < 0.03, "{w:?}");
        // Alinha, empurra 0,5 m/s para a frente: chega nessa velocidade, e o propelente diminui.
        let prop = m.craft.prop();
        m.guide(Guide::Point(Pointing::Dock));
        run_for(&mut m, 60.0);
        assert!(m.gnc.error() < 0.05);
        m.guide(Guide::Translate([0.5, 0.0, 0.0]));
        run_for(&mut m, 10.0);
        let w = seen(&m);
        assert!((w.vel[0] - 0.5).abs() < 0.03 && m.craft.prop() < prop && m.craft.prop() > prop - 5.0, "{w:?}");
    }

    #[test]
    fn parar_no_meio_de_um_empurrao_nao_deixa_resto() {
        let mut m = capsule();
        m.guide(Guide::Translate([0.5, 0.2, -0.3]));
        run_for(&mut m, 0.6);
        assert!(m.gnc.push != [0.0; 3] && norm(seen(&m).vel) > 0.05, "{:?}", seen(&m));
        m.guide(Guide::Translate([0.0; 3]));
        run_for(&mut m, 5.0);
        assert!(!m.halting && m.gnc.push == [0.0; 3] && norm(seen(&m).vel) < 0.01, "{:?}", seen(&m));
        // Girando para o porto ao mesmo tempo, também.
        m.guide(Guide::Translate([0.5, 0.0, 0.0]));
        m.guide(Guide::Point(Pointing::Dock));
        run_for(&mut m, 4.0);
        m.guide(Guide::Translate([0.0; 3]));
        run_for(&mut m, 40.0);
        assert!(!m.halting && m.gnc.push == [0.0; 3] && norm(seen(&m).vel) < 0.01, "{:?}", seen(&m));
    }

    #[test]
    fn apontar_para_o_porto_nao_tira_o_piloto_automatico() {
        let mut m = capsule();
        m.set_auto(true);
        m.guide(Guide::Point(Pointing::Dock));
        assert!(m.auto);
        m.guide(Guide::Point(Pointing::Sun));
        assert!(!m.auto);
    }

    #[test]
    fn piloto_automatico_acopla() {
        let mut m = capsule();
        m.set_auto(true);
        let mut t = 0.0;
        while m.status == Status::Cruise && t < 3600.0 {
            t += m.step(0.2);
        }
        println!("acoplou em {t:.0} s, {:?}", seen(&m));
        assert!(m.status == Status::Done && t < 1200.0, "{t} {:?}", seen(&m));
        run_for(&mut m, 60.0);
        assert!(norm(seen(&m).pos) < 1e-3);
        // Solta e se afasta.
        m.guide(Guide::Undock);
        assert!(m.status == Status::Cruise && !m.auto);
        run_for(&mut m, 60.0);
        assert!((2.0..6.0).contains(&seen(&m).pos[0]), "{:?}", seen(&m));
    }

    #[test]
    fn chegar_depressa_bate_e_torto_volta() {
        for (v, want) in [(3.0, Docking::Crashed), (0.4, Docking::Bounced)] {
            let mut m = capsule();
            m.set_auto(true);
            // O piloto alinha; a vinte metros, alguém acelera.
            let mut t = 0.0;
            while seen(&m).pos[0] > 20.0 && t < 600.0 {
                t += m.step(0.1);
            }
            m.guide(Guide::Translate([v, 0.0, 0.0]));
            t = 0.0;
            while m.station.as_ref().unwrap().state == Docking::Free && t < 200.0 {
                t += m.step(0.05);
            }
            assert_eq!(m.station.as_ref().unwrap().state, want);
            assert!(m.status == if want == Docking::Crashed { Status::Failed } else { Status::Cruise } && seen(&m).vel[0] < 0.0);
        }
    }

    #[test]
    fn queima_a_mao_para_o_lado_do_nariz() {
        let p = presets().into_iter().find(|p| p.0 == "observacao").unwrap().1;
        let mut m = Mission::orbiting(&p.space, circle(500.0, 97.0), T);
        m.set_auto(false);
        m.guide(Guide::Point(Pointing::Retrograde));
        run_for(&mut m, 120.0);
        assert!(m.gnc.error() < 0.1);
        let before = elements(&m.s, Body::Earth).pe;
        m.guide(Guide::Burn(20.0));
        let mut t = 0.0;
        while m.burning() {
            t += m.step(0.2);
        }
        let e = elements(&m.s, Body::Earth);
        // 20 m/s para trás baixam o outro lado da órbita uns 70 km.
        assert!((60.0..80.0).contains(&(before - e.pe)) && t > 60.0, "{before} {e:?} {t}");
        m.guide(Guide::Burn(20.0));
        m.step(1.0);
        m.guide(Guide::Cut);
        assert!(!m.burning());
    }
}
