//! O que a estação sabe do veículo agora, e o que dá para concluir daí: distância, para onde
//! apontar a antena, vento medido e pouso previsto.

use boitata_bridge::adcs::Quat;
use boitata_bridge::astro::{self, Body};
use boitata_bridge::entry;
use boitata_bridge::geo::{self, dist_bearing};
use boitata_bridge::mission::nearest;
use boitata_bridge::orbit::{tle_from_orbit, Sat};
use boitata_bridge::physics::{air, terminal, WindLayer};
use boitata_bridge::planner::{predict_apogee, predict_impact, predict_landing, Site};
use boitata_bridge::profile::{Kind, Profile};
use boitata_bridge::propulsion::{self, Burn};
use boitata_core::frame::Packet;
use boitata_core::msg::{self, Attitude, Contact, Docking, Entry, Lander, Pointing, Target, deploy, flag, id, Ack, Class, Cmd, Env, Event, EventCode, LogInfo, Nav, Orbit, PadStatus, Param, Reason, Space, State, Status, Trajectory};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

const MAX_TRACK: usize = 20_000;

#[derive(Clone, Debug, Serialize)]
pub struct EventView {
    pub n: u8,
    pub t_ms: u32,
    /// Segundos desde a decolagem, se já houve.
    pub t: Option<f64>,
    pub code: String,
    pub arg: u8,
    pub alt: f32,
    pub vz: f32,
    pub at: u64,
    /// O astro de que o evento fala (esfera de influência, captura, passagem).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<&'static str>,
}

#[derive(Clone, Copy, Serialize)]
pub struct TrackPoint(pub f64, pub f64, pub f64, pub f32, pub f32); // t (s de bordo), lat, lon, alt, vz

/// Novidades de um pacote, para avisar as interfaces.
pub enum News {
    Event(EventView),
    Ack { pad: bool, ack: Ack, cmd: String, reason: String },
    Param { name: String, value: f32, index: u8, count: u8 },
    /// O computador de bordo é outro ou reiniciou.
    Session { pad: bool, session: u32 },
    Orbit,
    /// Entrou numa órbita que fica, ou chegou ao destino.
    Outcome(&'static str),
    LogInfo(LogInfo),
    LogData(Vec<u8>),
}

#[derive(Default)]
pub struct Vehicle {
    pub status: Option<Status>,
    pub nav: Option<Nav>,
    pub env: Option<Env>,
    pub space: Option<Space>,
    pub orbit: Option<Orbit>,
    pub trajectory: Option<Trajectory>,
    pub craft: Option<Attitude>,
    /// Porto à vista da nave, e quando a notícia dele chegou.
    pub target: Option<(Target, Instant)>,
    pub entry: Option<Entry>,
    pub lander: Option<Lander>,
    /// Pouso previsto da cápsula.
    splash: Option<entry::Splash>,
    /// Instante da decolagem, ms Unix, de quem manda a trajetória com a hora.
    liftoff_epoch: Option<f64>,
    /// Astro em volta do qual ela está, e o que já se contou dela lá.
    body: Option<Body>,
    told: (bool, bool),
    pub pad: Option<PadStatus>,
    /// Só um rastreador GPS (NMEA), sem computador de bordo da Boitatá.
    pub tracker: bool,
    heard: Option<Instant>,
    pad_heard: Option<Instant>,
    pub last_fix: Option<(f64, f64, f32, u64)>,
    pub events: Vec<EventView>,
    seen: Vec<(u8, u32)>,
    pub track: Vec<TrackPoint>,
    pub liftoff_ms: Option<u32>,
    landed_ms: Option<u32>,
    pub params: BTreeMap<String, f32>,
    seq: HashMap<u16, u16>,
    received: u64,
    lost: u64,
    window: Vec<(Instant, u32, u32)>,
    /// Vento medido pela deriva no balão ou no paraquedas, por faixa de 250 m: (leste, norte, n).
    drift: BTreeMap<i32, (f64, f64, f64)>,
    /// Velocidade vertical suavizada, para a previsão de pouso.
    sink: f64,
    /// Maior pressão dinâmica do voo, Pa, e quando (ms de bordo).
    max_q: (f64, u32),
    /// Quando começou a descida de paraquedas (ms de bordo).
    descent_ms: Option<u32>,
}

fn class_name(c: u8) -> Option<&'static str> {
    Class::from_u8(c).map(|c| match c {
        Class::Rocket => "rocket",
        Class::Probe => "probe",
        Class::Spacecraft => "spacecraft",
        Class::Launcher => "launcher",
    })
}

fn finite(v: f32) -> Value {
    if v.is_finite() { json!(v) } else { Value::Null }
}

impl Vehicle {
    pub fn connected(&self) -> bool {
        let limit = if self.state().is_some_and(|s| s >= State::Detumble) { 5 } else { 3 };
        self.heard.is_some_and(|t| t.elapsed() < Duration::from_secs(limit))
    }
    pub fn pad_connected(&self) -> bool {
        self.pad_heard.is_some_and(|t| t.elapsed() < Duration::from_secs(3))
    }
    /// Reprodução pausada: o silêncio não é perda de sinal.
    pub fn hold(&mut self) {
        let now = Instant::now();
        self.heard = self.heard.map(|_| now);
        self.pad_heard = self.pad_heard.map(|_| now);
        // Só o que ainda valia continua valendo.
        self.target = self.target.filter(|(_, at)| now.duration_since(*at) < Duration::from_secs(3)).map(|(t, _)| (t, now));
    }
    pub fn state(&self) -> Option<State> {
        self.status.and_then(|s| State::from_u8(s.state))
    }
    pub fn kind(&self) -> Option<&'static str> {
        self.status.and_then(|s| class_name(s.class))
    }
    pub fn in_flight(&self) -> bool {
        self.state().is_some_and(|s| matches!(s, State::Boost | State::Coast | State::Ballistic | State::Drogue | State::Main | State::Ascent | State::Descent))
    }
    /// Já é nave: nasceu em órbita ou se soltou do lançador.
    pub fn in_space(&self) -> bool {
        self.state().is_some_and(|s| s >= State::Detumble)
    }
    pub fn has(&self, f: u16) -> bool {
        self.status.is_some_and(|s| s.flags & f != 0)
    }

    pub fn flight_time(&self) -> Option<f64> {
        if let (Some(t0), Some(j)) = (self.liftoff_epoch, self.trajectory) {
            return Some((j.epoch_ms as f64 - t0) / 1000.0);
        }
        let t0 = self.liftoff_ms?;
        let now = self.landed_ms.or(self.nav.map(|n| n.t_ms))?;
        Some(now.saturating_sub(t0) as f64 / 1000.0)
    }

    fn count(&mut self, p: &Packet) {
        let source = p.apid & 0x700;
        let last = self.seq.insert(source, p.seq);
        let gap = match last {
            // Uma diferença enorme é reinício ou pacote velho, não perda.
            Some(l) => match p.seq.wrapping_sub(l) & 0x3FFF {
                0 => 0,
                d if d < 2000 => d as u32 - 1,
                _ => 0,
            },
            None => 0,
        };
        self.received += 1;
        self.lost += gap as u64;
        let now = Instant::now();
        self.window.push((now, 1, gap));
        self.window.retain(|w| now.duration_since(w.0) < Duration::from_secs(5));
    }

    pub fn on_packet(&mut self, p: &Packet, now: u64) -> Vec<News> {
        if p.tc {
            return vec![];
        }
        self.count(p);
        let pad = p.apid & 0x700 == msg::TM_PAD;
        let code = p.apid & 0xFF;
        let b = &p.payload;
        if pad {
            self.pad_heard = Some(Instant::now());
        } else {
            self.heard = Some(Instant::now());
            self.tracker = false;
        }
        let mut news = vec![];
        match code {
            id::PAD if pad => {
                if let Some(s) = PadStatus::decode(b) {
                    if self.pad.is_none_or(|o| o.session != s.session) {
                        news.push(News::Session { pad: true, session: s.session });
                    }
                    self.pad = Some(s);
                }
            }
            id::ACK => {
                if let Some(a) = Ack::decode(b) {
                    news.push(News::Ack {
                        pad,
                        ack: a,
                        cmd: Cmd::from_u8(a.cmd).map_or_else(|| format!("{}", a.cmd), |c| c.name().into()),
                        reason: Reason::from_u8(a.reason).map_or("None", Reason::name).into(),
                    });
                }
            }
            _ if pad => {}
            id::STATUS => {
                if let Some(s) = Status::decode(b) {
                    if self.status.is_none_or(|o| o.session != s.session) {
                        news.push(News::Session { pad: false, session: s.session });
                        self.params.clear();
                        (self.craft, self.target, self.entry, self.lander) = (None, None, None, None);
                        // Reiniciou na bancada: números e relógio recomeçam, e um evento novo pode
                        // ser igual a um velho. Em voo os dois continuam, e os eventos ainda repetidos
                        // pelo rádio já foram vistos.
                        if self.status.is_some() {
                            self.seen.retain(|(_, t)| *t > 10_000);
                        }
                    }
                    self.status = Some(s);
                }
            }
            id::NAV => {
                if let Some(n) = Nav::decode(b) {
                    self.on_nav(n, now);
                }
            }
            id::EVENT => {
                if let Some(e) = Event::decode(b)
                    && !self.seen.contains(&(e.n, e.t_ms))
                {
                    self.seen.push((e.n, e.t_ms));
                    news.push(News::Event(self.on_event(&e, now)));
                }
            }
            id::PARAM => {
                if let Some(p) = Param::decode(b) {
                    self.params.insert(p.name.to_string(), p.value);
                    news.push(News::Param { name: p.name.to_string(), value: p.value, index: p.index, count: p.count });
                }
            }
            id::ENV => self.env = Env::decode(b).or(self.env),
            id::SPACE => self.space = Space::decode(b).or(self.space),
            id::ORBIT => {
                if let Some(o) = Orbit::decode(b)
                    && self.orbit != Some(o)
                {
                    self.orbit = Some(o);
                    news.push(News::Orbit);
                }
            }
            id::TRAJECTORY => {
                if let Some(j) = Trajectory::read(b) {
                    self.on_trajectory(j, &mut news);
                }
            }
            id::ATTITUDE => self.craft = Attitude::decode(b).or(self.craft),
            id::TARGET => self.target = Target::decode(b).map(|a| (a, Instant::now())).or(self.target),
            id::ENTRY => self.entry = Entry::decode(b).or(self.entry),
            id::LANDER => self.lander = Lander::decode(b).or(self.lander),
            id::LOG_INFO => news.extend(LogInfo::decode(b).map(News::LogInfo)),
            id::LOG_DATA => news.push(News::LogData(b.to_vec())),
            _ => {}
        }
        news
    }

    fn on_event(&mut self, e: &Event, now: u64) -> EventView {
        let code = EventCode::from_u8(e.code);
        match code {
            Some(EventCode::Armed) => {
                // Voo novo: limpa o anterior.
                self.events.clear();
                self.track.clear();
                self.drift.clear();
                self.max_q = (0.0, 0);
                self.liftoff_ms = None;
                self.landed_ms = None;
                self.liftoff_epoch = None;
            }
            Some(EventCode::Liftoff) => {
                self.liftoff_ms = Some(e.t_ms);
                let late = self.nav.map_or(0, |n| n.t_ms.saturating_sub(e.t_ms));
                self.liftoff_epoch = self.trajectory.map(|j| j.epoch_ms as f64 - late as f64);
            }
            Some(EventCode::Landed) => self.landed_ms = Some(e.t_ms),
            _ => {}
        }
        // Longe da Terra, a altura é sobre o astro que manda ali, e não a do GPS.
        let far = self.body.filter(|b| *b != Body::Earth).zip(self.trajectory).map(|(b, j)| {
            let s = astro::State { r: [j.x, j.y, j.z], v: [j.vx, j.vy, j.vz] };
            (b.name(), (astro::norm(astro::relative(&s, b, j.epoch_ms as f64).r) - b.radius()) * 1000.0)
        });
        let v = EventView {
            n: e.n,
            t_ms: e.t_ms,
            // O relógio de bordo dá a volta em 49 dias: numa viagem longa vale a hora da trajetória.
            t: match (self.liftoff_epoch, self.trajectory) {
                (Some(t0), Some(j)) if code != Some(EventCode::Liftoff) && self.in_space() => Some((j.epoch_ms as f64 - t0) / 1000.0),
                _ => self.liftoff_ms.map(|t0| (e.t_ms as f64 - t0 as f64) / 1000.0),
            },
            body: far.map(|f| f.0),
            code: code.map_or_else(|| format!("{}", e.code), |c| c.name().into()),
            arg: e.arg,
            alt: far.map_or(e.alt, |f| f.1 as f32),
            vz: e.vz,
            at: now,
        };
        self.events.push(v.clone());
        if self.events.len() > 200 {
            self.events.remove(0);
        }
        v
    }

    /// O que dá para concluir da trajetória: entrou em órbita, mudou de astro, foi capturada, passou.
    fn on_trajectory(&mut self, j: Trajectory, news: &mut Vec<News>) {
        let s = astro::State { r: [j.x, j.y, j.z], v: [j.vx, j.vy, j.vz] };
        self.trajectory = Some(j);
        if !self.in_space() {
            self.body = None;
            return;
        }
        let ms = j.epoch_ms as f64;
        let b = astro::dominant(s.r, ms);
        let rel = astro::relative(&s, b, ms);
        let e = astro::elements(&rel, b);
        let before = self.body.replace(b);
        if before != Some(b) {
            self.told = (false, false);
            if before.is_some() {
                news.push(self.derived("Influence", b, ms, &rel));
            }
        }
        // Em volta do Sol toda nave a caminho está: não é chegada.
        let bound = b != Body::Sun && e.e < 1.0 && e.ap < b.soi() && e.pe > b.air();
        if !self.told.0 && bound && j.thrust_n == 0.0 {
            self.told.0 = true;
            // Quem já nasceu em órbita da Terra não acabou de chegar nela.
            if before.is_some_and(|x| x != b) || b != Body::Earth || self.liftoff_ms.is_some() {
                news.push(self.derived("Orbit", b, ms, &rel));
                news.push(News::Outcome(if b == Body::Earth { "orbit" } else { "arrived" }));
            }
        }
        // Passou do ponto mais próximo sem ficar.
        let away = astro::dot(rel.r, rel.v) > 0.0;
        if !self.told.1 && away && e.e >= 1.0 && !matches!(b, Body::Earth | Body::Sun) {
            self.told.1 = true;
            news.push(self.derived("Flyby", b, ms, &rel));
            news.push(News::Outcome("arrived"));
        }
    }

    fn derived(&mut self, code: &str, b: Body, ms: f64, rel: &astro::State) -> News {
        let alt = (astro::norm(rel.r) - b.radius()) * 1000.0;
        let t = self.liftoff_epoch.map(|t0| (ms - t0) / 1000.0);
        let v = EventView { n: 0, t_ms: self.nav.map_or(0, |n| n.t_ms), t, code: code.into(), arg: 0, alt: alt as f32, vz: 0.0, at: ms as u64, body: Some(b.name()) };
        self.events.push(v.clone());
        News::Event(v)
    }

    fn on_nav(&mut self, n: Nav, now: u64) {
        if n.fix >= 2 {
            self.last_fix = Some((n.lat, n.lon, n.alt_msl, now));
        }
        let st = self.state();
        let hanging = matches!(st, Some(State::Ascent | State::Descent | State::Drogue | State::Main));
        if hanging && n.fix >= 3 {
            let e = self.drift.entry((n.alt / 250.0).floor() as i32).or_default();
            // Média que esquece devagar: a descida atualiza o que a subida mediu.
            let k = 1.0 / (e.2 + 1.0).min(20.0);
            *e = (e.0 + (n.ve as f64 - e.0) * k, e.1 + (n.vn as f64 - e.1) * k, e.2 + 1.0);
        }
        self.sink += (n.vz as f64 - self.sink) * 0.1;
        self.descent_ms = if matches!(st, Some(State::Descent | State::Drogue | State::Main)) { self.descent_ms.or(Some(n.t_ms)) } else { None };
        // No espaço quem conta é a trajetória, não o rastro no mapa.
        if (self.liftoff_ms.is_some() || self.in_flight()) && !self.in_space() {
            let t = n.t_ms as f64 / 1000.0;
            // Um ponto por pacote na subida; depois basta 1 por segundo.
            let every = if matches!(st, Some(State::Boost | State::Coast)) { 0.0 } else { 1.0 };
            let have_pos = n.fix >= 2;
            let (lat, lon) = if have_pos { (n.lat, n.lon) } else { self.last_fix.map_or((0.0, 0.0), |f| (f.0, f.1)) };
            if self.track.last().is_none_or(|p| t - p.0 >= every || t < p.0) && self.landed_ms.is_none() {
                self.track.push(TrackPoint(t, lat, lon, n.alt, n.vz));
                if self.track.len() > MAX_TRACK {
                    // Metade da resolução, o voo inteiro.
                    let mut i = 0;
                    self.track.retain(|_| {
                        i += 1;
                        i % 2 == 0
                    });
                }
            }
        }
        self.nav = Some(n);
        if let Some(q) = self.q()
            && q > self.max_q.0
            // Só na subida: quem cai de volta passa por pressões maiores.
            && n.vz > 0.0
            && self.liftoff_ms.is_some()
        {
            self.max_q = (q, n.t_ms);
        }
    }

    /// Pressão dinâmica, Pa, com o ar padrão na altitude medida e sem contar o vento.
    fn q(&self) -> Option<f64> {
        let n = self.nav?;
        if self.tracker || self.in_space() {
            return None;
        }
        let h = if n.fix >= 2 { n.alt_msl } else { n.alt } as f64;
        let v = (n.vz as f64).hypot((n.vn as f64).hypot(n.ve as f64));
        Some(if h > 85_000.0 { 0.0 } else { 0.5 * air(h.max(0.0)).rho * v * v })
    }

    /// Motores e propelente: o que o lançador manda, ou a curva do motor do foguete.
    fn propulsion(&self, p: &Profile) -> Option<propulsion::Propulsion> {
        match p.kind {
            Kind::Rocket if self.kind().is_none_or(|k| k == "rocket") && !self.tracker => {
                let flying = self.liftoff_ms.is_some();
                let stage = self.status.map_or(0, |s| s.stage.max(1) as usize - 1);
                let last = self.events.iter().rev().find(|e| matches!(e.code.as_str(), "Liftoff" | "StageIgnition"));
                let out = last.is_some_and(|l| self.events.iter().any(|e| e.code == "Burnout" && e.t_ms > l.t_ms));
                // Continuou depois de um reinício sem que a ignição tenha chegado: já queimou.
                let late = flying && matches!(self.state(), Some(State::Coast | State::Ballistic | State::Drogue | State::Main | State::Landed));
                let since = last.zip(self.nav).filter(|_| flying).map(|(l, n)| n.t_ms.saturating_sub(l.t_ms) as f64 / 1000.0);
                Some(propulsion::rocket(&p.rocket, Burn { stage: if flying { stage } else { 0 }, since: since.or(late.then_some(1e6)), out: out || late }))
            }
            Kind::Spacecraft if self.kind().is_none_or(|k| k == "launcher") => {
                let l = p.space.launcher.as_ref()?;
                if self.in_space() {
                    // Solta: o lançador ficou para trás, e os números são da nave.
                    return self.trajectory.map(|j| propulsion::released(l, &j));
                }
                let craft = p.space.payload_kg + p.space.stages.iter().map(|s| s.dry_kg + s.prop_kg).sum::<f64>();
                Some(propulsion::launcher(l, craft, self.trajectory.as_ref(), self.nav.map_or(0.0, |n| n.alt_msl as f64)))
            }
            _ => None,
        }
    }

    /// Para onde aponta o nariz e para onde ele vai, graus. Sem valor quando a atitude não quer dizer
    /// nada: pendurado no paraquedas, no balão, no chão depois do pouso.
    fn attitude(&self) -> Value {
        let Some(n) = self.nav.filter(|_| !self.tracker && matches!(self.kind(), Some("rocket" | "launcher"))) else { return Value::Null };
        if matches!(self.state(), Some(State::Boot | State::Drogue | State::Main | State::Landed)) || self.in_space() {
            return Value::Null;
        }
        let (ve, vn, vz) = (n.ve as f64, n.vn as f64, n.vz as f64);
        let (h, v) = (ve.hypot(vn), vz.hypot(ve.hypot(vn)));
        let (t, a) = ((n.tilt as f64).to_radians(), (n.tilt_az as f64).to_radians());
        let nose = [t.sin() * a.sin(), t.sin() * a.cos(), t.cos()];
        let moving = v > 10.0;
        let off = (nose[0] * ve + nose[1] * vn + nose[2] * vz) / v.max(1e-9);
        json!({
            "pitch": 90.0 - n.tilt, "heading": n.tilt_az, "roll_rate": n.roll_rate,
            "path": moving.then(|| vz.atan2(h).to_degrees()), "track": (moving && h > 1.0).then(|| ve.atan2(vn).to_degrees().rem_euclid(360.0)),
            "off": moving.then(|| off.clamp(-1.0, 1.0).acos().to_degrees()),
        })
    }

    /// Para onde isto vai se o motor parar agora: o apogeu de um foguete, a órbita de um lançador.
    fn coast(&self, site: Option<Site>, p: &Profile) -> Value {
        if p.kind == Kind::Rocket && matches!(self.state(), Some(State::Boost | State::Coast)) {
            let (Some(n), Some(b)) = (self.nav, self.propulsion(p)) else { return Value::Null };
            let st = &p.rocket.stages[b.stage - 1];
            let cda = st.cd * std::f64::consts::PI * st.diameter_m.powi(2) / 4.0;
            let (h, t) = predict_apogee(n.alt as f64, [n.ve as f64, n.vn as f64, n.vz as f64], b.mass, cda, site.map_or(0.0, |s| s.elev));
            return json!({"apogee": h, "eta": t});
        }
        let Some(j) = self.trajectory.filter(|_| self.kind() == Some("launcher")) else { return Value::Null };
        let s = astro::State { r: [j.x, j.y, j.z], v: [j.vx, j.vy, j.vz] };
        let e = astro::elements(&s, Body::Earth);
        json!({"pe": e.pe, "ap": e.ap.is_finite().then_some(e.ap), "inc": e.inc})
    }

    /// Frase NMEA de um rastreador simples (GGA dá posição e altitude; RMC, a velocidade).
    pub fn on_nmea(&mut self, s: &str, site: Option<Site>, now: u64) -> bool {
        let f: Vec<&str> = s.split(',').collect();
        let coord = |v: &str, h: &str| -> Option<f64> {
            let dot = v.find('.').unwrap_or(v.len());
            let deg: f64 = v.get(..dot.checked_sub(2)?)?.parse().ok()?;
            let min: f64 = v.get(dot - 2..)?.parse().ok()?;
            let d = deg + min / 60.0;
            Some(if matches!(h, "S" | "W") { -d } else { d })
        };
        let kind = f[0].get(2..).unwrap_or("");
        // Só assume o rastreador quando não há computador de bordo falando.
        if self.status.is_some() && self.connected() && !self.tracker {
            return false;
        }
        let mut n = self.nav.unwrap_or_default();
        match kind {
            "GGA" if f.len() > 9 => {
                let q: u8 = f[6].parse().unwrap_or(0);
                let (Some(lat), Some(lon)) = (coord(f[2], f[3]), coord(f[4], f[5])) else { return false };
                let alt: f32 = f[9].parse().unwrap_or(0.0);
                let t = (now % 86_400_000) as u32;
                let dt = t.saturating_sub(n.t_ms) as f32 / 1000.0;
                let rel = alt - site.map_or(0.0, |s| s.elev as f32);
                n.vz = if self.tracker && (0.2..10.0).contains(&dt) { n.vz + ((rel - n.alt) / dt - n.vz) * 0.4 } else { 0.0 };
                (n.lat, n.lon, n.alt_msl, n.alt, n.t_ms) = (lat, lon, alt, rel, t);
                n.sats = f[7].parse().unwrap_or(0);
                n.fix = if q > 0 { 3 } else { 0 };
            }
            "RMC" if f.len() > 8 => {
                let v = f[7].parse::<f32>().unwrap_or(0.0) * 0.514_444;
                let c = f[8].parse::<f32>().unwrap_or(0.0).to_radians();
                (n.vn, n.ve) = (v * c.cos(), v * c.sin());
            }
            _ => return false,
        }
        self.tracker = true;
        self.heard = Some(Instant::now());
        self.on_nav(n, now);
        true
    }

    /// Vento medido em voo, completado por cima e por baixo com o previsto.
    pub fn wind(&self, planned: &[WindLayer]) -> Vec<WindLayer> {
        let mut w: Vec<WindLayer> = self
            .drift
            .iter()
            .filter(|(_, d)| d.2 >= 3.0)
            .map(|(bin, (e, n, _))| WindLayer { alt: (*bin as f64 + 0.5) * 250.0, speed: e.hypot(*n), from: (-e).atan2(-n).to_degrees().rem_euclid(360.0) })
            .filter(|l| l.alt > 0.0)
            .collect();
        let (lo, hi) = (w.first().map_or(f64::MAX, |l| l.alt), w.last().map_or(f64::MIN, |l| l.alt));
        w.extend(planned.iter().filter(|l| l.alt < lo - 100.0 || l.alt > hi + 100.0));
        w.sort_by(|a, b| a.alt.total_cmp(&b.alt));
        w
    }

    pub fn landing(&self, site: Site, p: &Profile, planned: &[WindLayer]) -> Option<((f64, f64), f64)> {
        let n = self.nav?;
        let st = self.state();
        let falling = matches!(st, Some(State::Drogue | State::Main | State::Descent)) || (self.tracker && self.sink < -1.5);
        if !falling || self.landed_ms.is_some() || n.alt < 5.0 {
            return None;
        }
        let (lat, lon, _, _) = self.last_fix?;
        let rocket = p.kind == Kind::Rocket;
        let last = p.rocket.stages.last();
        let mass = if rocket { p.rocket.payload_kg + last.map_or(0.0, |s| s.dry_kg + s.motor.total_kg - s.motor.propellant_kg) } else { p.balloon.payload_kg };
        let main = (st == Some(State::Drogue) && rocket).then(|| {
            let at = self.params.get("MAIN_ALT").map_or(p.recovery.main_alt, |v| *v as f64);
            (at, terminal(mass, p.rocket.main.cda(), site.elev))
        });
        // Logo depois do apogeu ele ainda está acelerando: a velocidade medida não diz nada, e
        // vale a que o paraquedas do perfil daria. Passado o transitório, vale a medida.
        let mut sink = self.sink.min(-1.0);
        // (Sem `descent_ms`, o estado já mudou e a navegação da descida ainda não chegou.)
        if self.descent_ms.is_none_or(|t| n.t_ms.saturating_sub(t) < 12_000) && !self.tracker {
            let chute = match st {
                Some(State::Main) => p.rocket.main,
                _ if rocket => p.rocket.drogue,
                _ => p.balloon.chute,
            };
            sink = -terminal(mass, chute.cda(), site.elev + n.alt as f64);
        }
        Some(predict_landing((lat, lon), n.alt as f64, sink, site.elev, &self.wind(planned), main))
    }

    /// Onde bate se nenhum paraquedas abrir (na queima, se o motor parar agora). Também quando ele
    /// foi comandado e a descida mostra que não abriu. Devolve o lugar, segundos, m/s.
    pub fn impact(&self, site: Site, p: &Profile, planned: &[WindLayer]) -> Option<((f64, f64), f64, f64)> {
        let n = self.nav?;
        if p.kind != Kind::Rocket || self.landed_ms.is_some() || n.alt < 5.0 || self.tracker {
            return None;
        }
        let (lat, lon, _, _) = self.last_fix?;
        let stages = &p.rocket.stages;
        let i = (self.status?.stage.max(1) as usize - 1).min(stages.len() - 1);
        let st = &stages[i];
        // O propelente do estágio atual conta como queimado: é o caso que vai mais longe.
        let mass = p.rocket.payload_kg + st.dry_kg + st.motor.total_kg - st.motor.propellant_kg + stages[i + 1..].iter().map(|s| s.dry_kg + s.motor.total_kg).sum::<f64>();
        let free = match self.state()? {
            State::Boost | State::Coast | State::Ballistic => true,
            s @ (State::Drogue | State::Main) => {
                let chute = if s == State::Main { p.rocket.main } else { p.rocket.drogue };
                let t = self.descent_ms.map_or(0, |t| n.t_ms.saturating_sub(t));
                t > 4000 && -n.vz as f64 > 1.8 * terminal(mass, chute.cda(), site.elev + n.alt as f64)
            }
            _ => false,
        };
        let cda = st.cd * std::f64::consts::PI * st.diameter_m.powi(2) / 4.0;
        free.then(|| predict_impact((lat, lon), n.alt as f64, [n.ve as f64, n.vn as f64, n.vz as f64], mass, cda, site.elev, &self.wind(planned)))
    }

    /// Onde a cápsula cai, pela trajetória que ela manda. Pesado demais para cada pacote: uma vez por segundo.
    pub fn foresee(&mut self, p: &Profile) {
        self.splash = None;
        let (Some(c), Some(j)) = (p.space.capsule, self.trajectory.filter(|_| self.in_space() && self.state() != Some(State::Down))) else { return };
        let (s, ms) = (astro::State { r: [j.x, j.y, j.z], v: [j.vx, j.vy, j.vz] }, j.epoch_ms as f64);
        if astro::norm(s.r) > 10_000.0 {
            return;
        }
        let fall = |b: f64| entry::predict(&c, &p.recovery, p.space.payload_kg, &s, ms, b);
        self.splash = match self.craft.filter(|a| self.entry.is_some() && a.mode == Pointing::Entry as u8) {
            // A inclinação de agora, até o fim.
            Some(a) => fall(entry::bank(Quat([a.qw, a.qx, a.qy, a.qz].map(|v| v as f64 / msg::Q as f64)), &s)),
            // Ainda em órbita: para que lado vai inclinar não se sabe, e vale o meio.
            None => fall(entry::NOMINAL).zip(fall(-entry::NOMINAL)).map(|(a, b)| {
                let (d, dir) = dist_bearing((a.lat, a.lon), (b.lat, b.lon));
                let (e, n) = (d / 2.0 * dir.to_radians().sin(), d / 2.0 * dir.to_radians().cos());
                let (lat, lon) = geo::offset(a.lat, a.lon, e, n);
                entry::Splash { lat, lon, ..a }
            }),
        };
    }

    /// Órbita calculada do estado que a nave manda, ou dos elementos dela.
    pub fn onboard_sat(&self) -> Option<Sat> {
        if let Some(j) = self.trajectory {
            return self.in_space().then(|| Sat::from_state("", &astro::State { r: [j.x, j.y, j.z], v: [j.vx, j.vy, j.vz] }, j.epoch_ms as f64, 60.0));
        }
        let (a, b) = tle_from_orbit(&self.orbit?);
        Sat::from_tle("", &a, &b).ok()
    }

    /// Azimute, elevação e distância (m) da antena da estação até o veículo.
    pub fn look(&self, site: Site) -> Option<(f64, f64, f64)> {
        let (lat, lon, alt, _) = self.last_fix?;
        Some(geo::look((site.lat, site.lon, site.elev), (lat, lon, alt as f64)))
    }

    pub fn view(&self, site: Option<Site>, p: &Profile, planned: &[WindLayer]) -> Value {
        let s = self.status.unwrap_or_default();
        let n = self.nav.unwrap_or_default();
        let h = self.has(flag::ARMED);
        let d = |b: u8| s.deploy & b != 0;
        let (rx, lost) = self.window.iter().fold((0, 0), |a, w| (a.0 + w.1, a.1 + w.2));
        let pos = self.last_fix.map(|(la, lo, ..)| (la, lo));
        let away = site.zip(pos).map(|(s, p)| dist_bearing((s.lat, s.lon), p));
        let look = site.and_then(|s| self.look(s));
        let land = site.and_then(|s| self.landing(s, p, planned));
        let hit = site.and_then(|s| self.impact(s, p, planned));
        let msl = if self.nav.is_some() { site.map_or(0.0, |s| s.elev) + n.alt.max(0.0) as f64 } else { 0.0 };
        let speed = (n.vz as f64).hypot((n.vn as f64).hypot(n.ve as f64));
        let pad = self.pad.map(|p| {
            let f = |b: u16| p.flags & b != 0;
            json!({
                "connected": self.pad_connected(), "key": f(flag::PAD_KEY), "armed": f(flag::PAD_ARMED), "continuity": f(flag::PAD_CONT), "siren": f(flag::PAD_SIREN),
                "firing": f(flag::PAD_FIRING), "fired": f(flag::PAD_FIRED), "batt": p.batt_mv as f32 / 1000.0, "wind": finite(p.wind), "wind_dir": p.wind_dir, "gust": finite(p.gust),
                "temp": finite(p.temp_c), "humidity": p.humidity, "pressure": finite(p.pressure),
            })
        });
        let env = self.env.map(|e| json!({"temp": finite(e.temp_c), "humidity": finite(e.humidity), "uv": finite(e.uv), "radiation": finite(e.radiation), "light": finite(e.light)}));
        let space = self.space.map(|s| {
            json!({
                "soc": s.soc, "sunlit": s.sunlit != 0, "solar_w": s.solar_mw as f32 / 1000.0, "load_w": s.load_mw as f32 / 1000.0,
                "rates": [s.rate_x as f32 / 100.0, s.rate_y as f32 / 100.0, s.rate_z as f32 / 100.0], "point_err": s.point_err as f32 / 100.0,
                "wheels": [s.wheel_x, s.wheel_y, s.wheel_z], "stored_kb": s.stored_kb, "sent_kb": s.sent_kb, "panel_c": s.panel_c, "boots": s.boots, "antenna": s.antenna != 0,
            })
        });
        let quat = |q: [i16; 4]| q.map(|c| c as f64 / msg::Q as f64);
        let rate = |r: i16| r as f64 / 1000.0;
        let craft = self.craft.filter(|_| self.in_space()).map(|a| {
            json!({
                "t_ms": a.t_ms, "mode": Pointing::from_u8(a.mode).map(Pointing::name), "q": quat([a.qw, a.qx, a.qy, a.qz]), "goal": quat([a.gw, a.gx, a.gy, a.gz]),
                "rate": [rate(a.rate_x), rate(a.rate_y), rate(a.rate_z)], "jets": a.jets,
            })
        });
        // Sem notícia do porto por uns segundos: saiu de vista.
        let dock = self.target.filter(|(_, at)| craft.is_some() && self.heard.is_some_and(|h| h.duration_since(*at) < Duration::from_secs(3))).map(|(t, _)| {
            json!({"t_ms": t.t_ms, "state": Docking::from_u8(t.state).map(Docking::name), "pos": [t.x, t.y, t.z], "vel": [t.vx, t.vy, t.vz], "q": quat([t.pw, t.px, t.py, t.pz])})
        });
        let entry = self.entry.filter(|_| self.in_space()).map(|e| json!({"t_ms": e.t_ms, "g": e.acc / 9.80665, "flux": e.flux, "shield": e.shield_c, "mains": e.mains, "fitted": e.fitted}));
        let lander = self.lander.filter(|_| self.in_space()).map(|l| {
            json!({
                "t_ms": l.t_ms, "contact": Contact::from_u8(l.contact).map(Contact::name), "h": l.h, "x": l.x, "y": l.y, "v": [l.vx, l.vy, l.vz], "want": [l.wx, l.wy, l.wz],
                "throttle": l.throttle, "q": quat([l.pw, l.px, l.py, l.pz]),
            })
        });
        let splash = self.splash.map(|f| {
            let (z, miss) = nearest(entry::Spot { lat: f.lat, lon: f.lon });
            let (id, lat, lon) = entry::ZONES[z];
            json!({"lat": f.lat, "lon": f.lon, "t": f.t, "max_g": f.max_g, "zone": {"id": id, "lat": lat, "lon": lon}, "miss": miss})
        });
        json!({
            "connected": self.connected(), "known": self.status.is_some() || self.tracker, "tracker": self.tracker,
            "kind": self.kind(), "state": self.state().map(State::name), "stage": s.stage, "armed": h,
            "gps": self.has(flag::GPS), "baro": self.has(flag::BARO), "imu": self.has(flag::IMU), "logging": self.has(flag::LOG),
            "low_batt": self.has(flag::LOW_BATT), "lockout": self.has(flag::LOCKOUT), "buzzer": self.has(flag::BUZZER), "default_key": self.has(flag::DEFAULT_KEY), "payload_on": self.has(flag::PAYLOAD),
            "deploy": {"drogue_cmd": d(deploy::DROGUE_CMD), "main_cmd": d(deploy::MAIN_CMD), "drogue_ok": d(deploy::DROGUE_OK), "main_ok": d(deploy::MAIN_OK), "drogue_ready": d(deploy::DROGUE_READY), "main_ready": d(deploy::MAIN_READY)},
            "batt": s.batt_mv as f32 / 1000.0, "current": s.batt_ma as f32 / 1000.0, "temp": s.temp_c, "tc_ok": s.tc_ok, "tc_bad": s.tc_bad,
            "max_alt": s.max_alt, "max_v": s.max_vel, "max_g": s.max_acc / 9.80665, "fw": format!("{}.{}.{}", s.fw_major, s.fw_minor, s.fw_patch), "params_crc": s.params_crc,
            "t_ms": n.t_ms, "t_flight": self.flight_time(), "lat": pos.map(|p| p.0), "lon": pos.map(|p| p.1), "alt_msl": n.alt_msl, "alt": n.alt, "vz": n.vz, "vn": n.vn, "ve": n.ve,
            "speed": speed, "mach": if self.tracker || self.in_space() || msl > 90_000.0 { Value::Null } else { json!(speed / air(msl).sound) },
            "acc": n.acc, "g": n.acc.iter().map(|v| v * v).sum::<f32>().sqrt() / 9.80665, "tilt": n.tilt, "tilt_az": n.tilt_az, "roll_rate": n.roll_rate, "pressure": finite(n.pressure), "sats": n.sats, "fix": n.fix,
            "pos_at": self.last_fix.map(|f| f.3),
            "dist": away.map(|a| a.0), "bearing": away.map(|a| a.1), "look": look.map(|(az, el, r)| json!({"az": az, "el": el, "range": r})),
            "landing": land.map(|((la, lo), eta)| json!({"lat": la, "lon": lo, "eta": eta, "dist": site.map(|s| dist_bearing((s.lat, s.lon), (la, lo)).0)})),
            "impact": hit.map(|((la, lo), eta, v)| json!({"lat": la, "lon": lo, "eta": eta, "v": v, "dist": site.map(|s| dist_bearing((s.lat, s.lon), (la, lo)).0)})),
            "loss": if rx + lost > 0 { lost as f64 * 100.0 / (rx + lost) as f64 } else { 0.0 }, "rate": rx as f64 / 5.0, "received": self.received, "lost": self.lost,
            "pad": pad, "env": env, "space": space, "craft": craft, "dock": dock, "entry": entry, "lander": lander, "splash": splash,
            "prop": self.propulsion(p), "att": self.attitude(), "coast": self.coast(site, p),
            "q": self.q(), "max_q": self.max_q.0, "max_q_t": self.liftoff_ms.filter(|_| self.max_q.0 > 0.0).map(|t0| self.max_q.1.saturating_sub(t0) as f64 / 1000.0),
            "traj": self.trajectory.map(|j| json!({"ms": j.epoch_ms, "r": [j.x, j.y, j.z], "v": [j.vx, j.vy, j.vz], "thrust": j.thrust_n, "prop": j.prop_kg, "mass": j.mass_kg, "stage": j.stage, "speed": astro::norm([j.vx, j.vy, j.vz])})),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rastreador_nmea() {
        let mut v = Vehicle::default();
        let site = Some(Site { lat: 48.1, lon: 11.5, elev: 500.0 });
        assert!(v.on_nmea("GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,", site, 1000));
        let n = v.nav.unwrap();
        assert!((n.lat - 48.1173).abs() < 1e-4 && (n.lon - 11.51667).abs() < 1e-4 && (n.alt - 45.4).abs() < 0.01);
        assert!(v.tracker && v.connected() && !v.on_nmea("GPGSV,1,2", site, 1000));
        assert!(v.on_nmea("GNRMC,123519,A,4807.038,S,01131.000,W,022.4,090.0,230394,,", site, 1000));
        assert!((v.nav.unwrap().ve - 11.52).abs() < 0.01);
        assert!(!v.on_nmea("GPGGA,,,,,,0,,,,,,,", site, 1000));
        assert!(!v.on_nmea("GPGGA,1,4.1,N,1.1,E,1,08,0.9,545.4,M", site, 1000));
    }

    #[test]
    fn eventos_repetidos_contam_uma_vez() {
        let mut v = Vehicle::default();
        let e = Event { t_ms: 5000, n: 3, code: EventCode::Liftoff as u8, arg: 1, alt: 0.0, vz: 9.0 };
        let pkt = |seq| Packet::new(false, msg::TM_VEHICLE | id::EVENT, seq, &e.encode()).unwrap();
        assert_eq!(v.on_packet(&pkt(1), 0).len(), 1);
        assert_eq!(v.on_packet(&pkt(4), 0).len(), 0);
        assert_eq!((v.events.len(), v.received, v.lost), (1, 2, 2));
    }

    #[test]
    fn vento_medido_na_deriva() {
        let mut v = Vehicle { status: Some(Status { class: 2, state: State::Ascent as u8, ..Default::default() }), ..Default::default() };
        for i in 0..200 {
            v.on_nav(Nav { t_ms: i * 100, alt: i as f32 * 5.0, vz: 5.0, ve: 10.0, fix: 3, sats: 9, ..Default::default() }, 0);
        }
        let w = v.wind(&[WindLayer { alt: 10.0, speed: 3.0, from: 0.0 }, WindLayer { alt: 500.0, speed: 3.0, from: 0.0 }, WindLayer { alt: 9000.0, speed: 30.0, from: 0.0 }]);
        assert_eq!(w.len(), 6, "{w:?}");
        assert!((w[2].speed - 10.0).abs() < 0.01 && (w[2].from - 270.0).abs() < 0.01);
        assert_eq!(w[5].alt, 9000.0);
    }
}
