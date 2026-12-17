//! boitata-bridge: rádio ↔ WebSocket para a estação de solo Boitatá.

// O `json!` da telemetria tem dezenas de campos.
#![recursion_limit = "512"]

mod commands;
mod launch;
mod link;
mod online;
mod rotator;
mod state;
mod station;

use boitata_bridge::astro;
use boitata_bridge::orbit::{self, Pass, Sat};
use boitata_bridge::planner::{self, Plan};
use boitata_bridge::profile::{presets, Kind};
use boitata_bridge::onboard::{self, Download};
use boitata_bridge::simctl::{Joiner, SimState, TM_SIM};
use boitata_bridge::{ascent, file_stamp, geo, mission, motor, now_ms, scenario};
use boitata_core::frame::Item;
use boitata_core::log;
use boitata_core::msg::{flag, AckResult, LogInfo, State};
use boitata_core::params;
use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message as WsMsg;

#[derive(Parser, Debug)]
#[command(version, about = "Ponte rádio ↔ WebSocket da estação de solo Boitatá")]
struct Args {
    /// Rádio: serial:/dev/ttyUSB0:57600, udpin:IP:PORTA, udpout:IP:PORTA ou tcpout:IP:PORTA
    #[arg(long, default_value = "udpin:0.0.0.0:14650")]
    link: String,
    /// Endereço do WebSocket para a interface. Só esta máquina por padrão; use 0.0.0.0:8775
    /// para abrir na rede (aí a ponte exige token).
    #[arg(long, default_value = "127.0.0.1:8775")]
    ws: String,
    /// Token exigido das interfaces (ws://host:8775/?token=...). Sem ele e escutando na rede,
    /// a ponte gera um e mostra no log.
    #[arg(long, env = "BOITATA_TOKEN")]
    token: Option<String>,
    /// Pasta onde cada voo é gravado em .bvoo
    #[arg(long, default_value = "logs")]
    log_dir: PathBuf,
    /// Não grava o voo
    #[arg(long)]
    no_log: bool,
    /// Reproduz um voo gravado (.bvoo) em vez de ligar o rádio
    #[arg(long)]
    replay: Option<PathBuf>,
    /// Velocidade da reprodução
    #[arg(long, default_value_t = 1.0)]
    replay_speed: f64,
    /// Configuração da estação (local, veículo, contagem, vento, chave)
    #[arg(long, default_value = "estacao.json")]
    station_file: PathBuf,
    /// Diário de voos
    #[arg(long, default_value = "voos.json")]
    flights_file: PathBuf,
    /// Sai quando a entrada padrão fechar (usado pelo app desktop)
    #[arg(long)]
    exit_with_parent: bool,
}

/// Nave acompanhada: pelo TLE da configuração ou pelos elementos que ela manda.
#[derive(Default)]
pub struct Tracked {
    pub sat: Option<Sat>,
    pub onboard: bool,
    /// Nem rádio nem TLE: a órbita inicial do perfil.
    pub planned: bool,
    pub passes: Vec<Pass>,
    pub ground: Vec<(u64, f64, f64)>,
    pub computed: u64,
}

/// O simulador do outro lado, quando é um.
pub struct Sim {
    pub state: SimState,
    at: Instant,
}

/// Memória de gravação do veículo: o que ele diz ter e o que está sendo baixado.
#[derive(Default)]
pub struct Onboard {
    pub info: Option<LogInfo>,
    pub download: Option<Download>,
}

pub struct Shared {
    pub link: link::Link,
    pub vehicle: Mutex<state::Vehicle>,
    pub station: Mutex<station::Station>,
    pub launch: Mutex<launch::Launch>,
    pub flights: Mutex<Vec<station::Flight>>,
    pub plan: Mutex<Option<Arc<Plan>>>,
    /// Pedido de plano mais novo: os anteriores são descartados ao terminar.
    pub plan_seq: AtomicU64,
    pub tracked: Mutex<Tracked>,
    pub onboard: Mutex<Onboard>,
    pub aim: rotator::Aim,
    pub sim: Mutex<Option<Sim>>,
    /// Configuração de verdade, guardada enquanto um cenário de treino ocupa o lugar dela.
    real: Mutex<Option<station::Station>>,
    /// Subida prevista do lançador.
    climb: Mutex<Value>,
    retracking: AtomicBool,
    pub tx: broadcast::Sender<Arc<String>>,
    pub clients: AtomicUsize,
    station_file: PathBuf,
    flights_file: PathBuf,
}

impl Shared {
    pub fn emit(&self, v: Value) {
        let _ = self.tx.send(Arc::new(v.to_string()));
    }
    pub fn error(&self, m: impl std::fmt::Display) {
        self.emit(json!({"type": "error", "message": m.to_string()}));
    }
    pub fn emit_station(&self) {
        let v = self.station.lock().unwrap().view();
        self.emit(v);
    }
    /// Hora da estação, ms Unix: a do mundo simulado durante um treino.
    pub fn now(&self) -> u64 {
        match &*self.sim.lock().unwrap() {
            Some(s) => (s.state.epoch + s.at.elapsed().as_secs_f64().min(1.0) * 1000.0 * s.state.rate) as u64,
            None => now_ms(),
        }
    }
    pub fn save_station(&self) {
        // A configuração de um cenário de treino não ocupa o lugar da de verdade.
        if self.real.lock().unwrap().is_some() {
            return;
        }
        station::save(&self.station_file, &*self.station.lock().unwrap());
    }
    pub fn flights_view(&self) -> Value {
        json!({"type": "flights", "flights": *self.flights.lock().unwrap()})
    }
    pub fn save_flights(&self) {
        station::save(&self.flights_file, &*self.flights.lock().unwrap());
        self.emit(self.flights_view());
    }
    pub fn params_view(&self) -> Value {
        let p = self.vehicle.lock().unwrap().params.clone();
        let defs: Vec<Value> = params::DEFS.iter().map(|d| json!({"name": d.name, "default": d.default, "min": d.min, "max": d.max})).collect();
        json!({"type": "params", "values": p, "defs": defs})
    }
    fn plan_view(&self) -> Value {
        json!({"type": "plan", "plan": self.plan.lock().unwrap().as_deref()})
    }

    fn sim_view(&self) -> Value {
        json!({"type": "sim", "sim": self.sim.lock().unwrap().as_ref().map(|s| &s.state)})
    }

    /// Configuração trocada por inteiro: avisa as telas e refaz as contas.
    fn replan_and_track(self: &Arc<Self>) {
        self.emit_station();
        self.replan(150);
        let s = self.clone();
        std::thread::spawn(move || s.retrack());
    }

    /// Recalcula o voo previsto em segundo plano.
    pub fn replan(self: &Arc<Self>, runs: usize) {
        let seq = self.plan_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let s = self.clone();
        std::thread::spawn(move || {
            let st = s.station.lock().unwrap().clone();
            let craft = st.profile.kind == Kind::Spacecraft;
            *s.climb.lock().unwrap() = if craft { s.predict_climb(&st) } else { json!({"type": "ascent"}) };
            if s.plan_seq.load(Ordering::SeqCst) != seq {
                return;
            }
            let v = s.climb.lock().unwrap().clone();
            s.emit(v);
            let Some(site) = st.site.filter(|_| !craft) else {
                *s.plan.lock().unwrap() = None;
                s.emit(s.plan_view());
                return;
            };
            let r = planner::plan(&st.profile, site, st.rail, &st.wind, runs);
            if s.plan_seq.load(Ordering::SeqCst) != seq {
                return;
            }
            let err = r.as_ref().err().cloned();
            *s.plan.lock().unwrap() = r.ok().map(Arc::new);
            let mut v = s.plan_view();
            v["error"] = json!(err);
            s.emit(v);
        });
    }

    /// Desde quando procurar a hora de lançar: a mesma que o simulador usou, ou agora.
    fn launch_from(&self) -> f64 {
        let sim = self.sim.lock().unwrap().as_ref().and_then(|s| s.state.mission.as_ref().map(|m| m.from));
        sim.unwrap_or(now_ms() as f64)
    }

    fn predict_climb(&self, st: &station::Station) -> Value {
        let (Some(site), Some(l)) = (st.site, &st.profile.space.launcher) else { return json!({"type": "ascent"}) };
        let sp = &st.profile.space;
        let (window, target, _) = mission::schedule(sp, site, self.launch_from());
        let payload = mission::Craft::new(sp).mass();
        json!({"type": "ascent", "window": window, "payload": payload, "climb": ascent::plan(l, payload, site, target, window)})
    }

    /// Refaz a órbita acompanhada (TLE novo, elementos novos ou de tempos em tempos).
    pub fn retrack(&self) {
        let now = self.now();
        let st = self.station.lock().unwrap().clone();
        let onboard = self.vehicle.lock().unwrap().onboard_sat();
        let (sat, is_onboard) = match onboard {
            Some(s) => (Some(s), true),
            None if st.profile.kind == Kind::Spacecraft && !st.profile.space.tle1.is_empty() => {
                let t = &st.profile.space;
                (Sat::from_tle(&t.name, &t.tle1, &t.tle2).map_err(|e| self.error(e)).ok(), false)
            }
            None => (None, false),
        };
        let mut parking = st.profile.space.parking;
        // Com lançador, o plano da órbita é o da hora de lançar.
        if let Some(site) = st.site.filter(|_| sat.is_none() && st.profile.kind == Kind::Spacecraft && st.profile.space.launcher.is_some()) {
            let n = mission::schedule(&st.profile.space, site, self.launch_from()).1.n;
            (parking.raan, parking.inc, parking.epoch_ms) = (n[0].atan2(-n[1]).to_degrees(), n[2].clamp(-1.0, 1.0).acos().to_degrees(), now);
        }
        let planned = sat.is_none() && st.profile.kind == Kind::Spacecraft && parking.perigee_km > 0.0;
        let sat = if planned { let (a, b) = orbit::tle_from_orbit(&orbit::parking_orbit(&parking)); Sat::from_tle(&st.profile.name, &a, &b).ok() } else { sat };
        let (passes, ground) = match &sat {
            Some(s) => (st.site.map(|p| s.passes((p.lat, p.lon, p.elev), now, 48.0, 0.0)).unwrap_or_default(), s.ground_track(now, 100)),
            None => (vec![], vec![]),
        };
        *self.tracked.lock().unwrap() = Tracked { sat, onboard: is_onboard, planned, passes, ground, computed: now };
        self.emit(self.orbit_view());
    }

    /// A trajetória calculada já não é a da nave (queimou), ou está acabando.
    fn off_track(&self) -> bool {
        let (j, space) = {
            let v = self.vehicle.lock().unwrap();
            (v.trajectory, v.in_space())
        };
        let Some(j) = j.filter(|_| space) else { return false };
        let t = self.tracked.lock().unwrap();
        let ms = j.epoch_ms as f64;
        let Some(sat) = t.sat.as_ref().filter(|_| t.onboard) else { return true };
        let off = sat.teme(ms).map_or(f64::MAX, |(r, _)| astro::norm(astro::sub(r, [j.x, j.y, j.z])));
        off > 1.0 + 1e-4 * astro::norm([j.x, j.y, j.z]) || sat.until().is_some_and(|u| u < ms + 50.0 * 3.6e6)
    }

    fn orbit_view(&self) -> Value {
        // Pelos elementos de bordo não vem nome: vale o do perfil.
        let profile = self.station.lock().unwrap().profile.name.clone();
        let t = self.tracked.lock().unwrap();
        json!({
            "type": "orbit", "name": t.sat.as_ref().map(|s| if s.name.trim().is_empty() { profile } else { s.name.clone() }), "tle": t.sat.as_ref().and_then(|s| s.tle.clone()), "onboard": t.onboard, "planned": t.planned,
            "passes": t.passes, "ground": t.ground,
        })
    }

    /// Onde a nave acompanhada está agora, vista da estação.
    fn sat_now(&self, now: u64) -> Value {
        let (site, freq) = {
            let s = self.station.lock().unwrap();
            (s.site, s.profile.freq_mhz)
        };
        let t = self.tracked.lock().unwrap();
        let Some(s) = &t.sat else { return Value::Null };
        // Logo depois de uma queima, o último estado recebido vale mais que a trajetória antiga.
        let last = if t.onboard { self.vehicle.lock().unwrap().trajectory } else { None };
        let fresh = last.filter(|j| now.abs_diff(j.epoch_ms) < 120_000).map(|j| {
            let p = astro::advance(&astro::State { r: [j.x, j.y, j.z], v: [j.vx, j.vy, j.vz] }, j.epoch_ms as f64, now as f64);
            (p.r, p.v)
        });
        let Some((r, v)) = fresh.or_else(|| s.teme(now as f64)).or_else(|| last.map(|j| ([j.x, j.y, j.z], [j.vx, j.vy, j.vz]))) else { return Value::Null };
        let ms = now as f64;
        let (lat, lon, alt) = orbit::geodetic(orbit::ecef(r, v, ms).0);
        let look = site.map(|p| orbit::look_from((p.lat, p.lon, p.elev), r, v, ms));
        let body = astro::dominant(r, ms);
        let rel = astro::relative(&astro::State { r, v }, body, ms);
        let height = if body == astro::Body::Earth { alt } else { astro::norm(rel.r) - body.radius() };
        let next = t.passes.iter().find(|p| p.los > now);
        json!({
            "r": r, "v": v, "lat": lat, "lon": lon, "alt_km": alt, "speed": astro::norm(v), "sunlit": orbit::sunlit(r, ms),
            "body": body.name(), "height": height, "rel_speed": astro::norm(rel.v),
            "look": look, "doppler": look.map(|l| l.doppler(freq)), "freq_mhz": freq, "next_aos": next.map(|p| p.aos), "next_los": next.map(|p| p.los),
        })
    }

    fn cond(&self) -> launch::Cond {
        let v = self.vehicle.lock().unwrap();
        let st = self.station.lock().unwrap();
        let plan = self.plan.lock().unwrap();
        let status = v.status.unwrap_or_default();
        let nav = v.nav.unwrap_or_default();
        let pad = v.pad.filter(|_| v.pad_connected());
        let pf = |b: u16| pad.is_some_and(|p| p.flags & b != 0);
        let rocket = v.kind() == Some("rocket");
        let launched = v.in_flight() || v.state() == Some(State::Landed) || (v.kind() == Some("launcher") && v.in_space());
        use boitata_core::msg::deploy::*;
        // Vento: o anemômetro da rampa ou, sem ele, a previsão de até 3 h atrás.
        let forecast = st.wind.first().filter(|l| l.alt <= 20.0 && st.wind_time > 0 && now_ms().abs_diff(st.wind_time) < 3 * 3_600_000).map(|l| l.speed);
        launch::Cond {
            rocket,
            pad: rocket || v.kind() == Some("launcher"),
            connected: v.connected(),
            sensors: v.tracker || (v.has(flag::BARO) && v.has(flag::IMU)),
            gps_sats: Some(if nav.fix >= 3 { nav.sats } else { 0 }),
            batt_ok: !v.has(flag::LOW_BATT),
            logging: v.tracker || v.has(flag::LOG),
            ready: status.deploy & DROGUE_READY != 0 && status.deploy & MAIN_READY != 0,
            tilt: nav.tilt as f64,
            armed: v.tracker || v.state() == Some(State::Armed) || v.in_flight(),
            lifted: launched,
            pad_link: pad.is_some(),
            pad_key: pf(flag::PAD_KEY),
            pad_cont: pf(flag::PAD_CONT),
            pad_armed: pf(flag::PAD_ARMED),
            wind: pad.map(|p| p.wind as f64).filter(|w| w.is_finite()).or(forecast),
            gust: pad.map(|p| p.gust as f64).filter(|w| w.is_finite()),
            range: plan.as_ref().zip(st.site).map(|(p, s)| {
                let reach = |c, r95| geo::dist_bearing((s.lat, s.lon), c).0 + r95;
                let fall = p.ballistic.as_ref().filter(|_| st.launch.safe_ballistic).map_or(0.0, |b| reach(b.center, b.r95));
                reach(p.center, p.r95).max(fall)
            }),
            ui: self.clients.load(Ordering::SeqCst) > 0,
        }
    }

    pub fn launch_view(&self) -> Value {
        let c = self.cond();
        let cfg = self.station.lock().unwrap().launch.clone();
        self.launch.lock().unwrap().view(&cfg, &c, now_ms())
    }

    /// Mexe na contagem e executa o que ela pedir.
    pub fn with_launch<T>(&self, f: impl FnOnce(&mut launch::Launch, &launch::Config, &launch::Cond, u64) -> (T, Vec<launch::Action>)) -> T {
        let c = self.cond();
        let cfg = self.station.lock().unwrap().launch.clone();
        let (r, acts) = f(&mut self.launch.lock().unwrap(), &cfg, &c, now_ms());
        for a in acts {
            use boitata_core::msg::Cmd;
            let cmd = match a {
                launch::Action::PadArm => Cmd::PadArm,
                launch::Action::PadFire => Cmd::PadFire,
                launch::Action::PadDisarm => Cmd::PadDisarm,
            };
            // Desarmar uma caixa que não existe não é erro.
            if let Err(e) = self.link.command(cmd, &[])
                && a != launch::Action::PadDisarm
            {
                self.error(e);
            }
        }
        r
    }

    // ---------- gravação de bordo ----------

    pub fn onboard_view(&self) -> Value {
        let o = self.onboard.lock().unwrap();
        let flights: Vec<Value> = o.info.iter().flat_map(|i| &i.flights).map(|f| json!({"n": f.n, "bytes": f.blocks as usize * log::BLOCK})).collect();
        json!({
            "type": "onboard",
            "total": o.info.as_ref().map(|i| i.total as usize * log::BLOCK), "used": o.info.as_ref().map(|i| i.used as usize * log::BLOCK),
            "flights": flights,
            "download": o.download.as_ref().map(|d| json!({"n": d.flight.n, "done": d.progress().0, "total": d.progress().1})),
        })
    }

    pub fn onboard_fetch(&self, n: u16) -> Result<(), String> {
        if self.link.log_dir.is_none() {
            return Err("a ponte está sem pasta de gravações (--no-log)".into());
        }
        {
            let mut o = self.onboard.lock().unwrap();
            let f = o.info.as_ref().and_then(|i| i.flights.iter().find(|f| f.n == n)).copied().ok_or("esse voo não está na memória do veículo")?;
            o.download = Some(Download::new(f));
        }
        self.onboard_pump();
        self.emit(self.onboard_view());
        Ok(())
    }

    /// Pede os próximos blocos, quando é hora.
    fn onboard_pump(&self) {
        let ask = self.onboard.lock().unwrap().download.as_mut().and_then(Download::next);
        if let Some((first, count)) = ask {
            let [a, b] = first.to_be_bytes();
            if let Err(e) = self.link.command(boitata_core::msg::Cmd::LogRead, &[a, b, count]) {
                self.onboard.lock().unwrap().download = None;
                self.error(format!("gravação de bordo: {e}"));
                self.emit(self.onboard_view());
            }
        }
    }

    /// Baixou tudo: grava o arquivo e liga ao diário, completando o que o rádio não trouxe.
    fn onboard_save(&self, d: &Download) -> Result<String, String> {
        let folder = self.link.log_dir.as_ref().ok_or("sem pasta de gravações")?;
        let (packets, bad) = d.packets();
        if packets.is_empty() {
            return Err("a gravação de bordo veio vazia ou ilegível".into());
        }
        // Refaz o voo como se ele chegasse pelo rádio agora.
        let mut v = state::Vehicle::default();
        for p in &packets {
            v.on_packet(p, 0);
        }
        // No mesmo relógio de bordo, dá para saber a hora; depois de religado, vale a de agora.
        let now = now_ms();
        let last = packets.iter().rev().find_map(onboard::time_of).unwrap_or(0);
        let clock = self.vehicle.lock().unwrap().nav.map_or(0, |n| n.t_ms);
        let liftoff = v.liftoff_ms.unwrap_or(0);
        let known = self.flights.lock().unwrap().iter().rposition(|f| f.liftoff_ms == liftoff && liftoff > 0 && Some(f.kind.as_str()) == v.kind());
        let end = match known {
            Some(i) => self.flights.lock().unwrap()[i].at + last.saturating_sub(liftoff) as u64,
            None => now - clock.saturating_sub(last) as u64,
        };
        let path = folder.join(format!("{}_bordo-{}.bvoo", file_stamp(end), d.flight.n));
        std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&path, onboard::to_bvoo(&packets, end))).map_err(|e| format!("{}: {e}", path.display()))?;
        tracing::info!("gravação de bordo em {} ({} quadros, {bad} blocos estragados)", path.display(), packets.len());
        let file = path.display().to_string();
        let st = self.station.lock().unwrap().clone();
        let status = v.status.unwrap_or_default();
        {
            let mut all = self.flights.lock().unwrap();
            let i = known.unwrap_or_else(|| {
                let n = all.iter().map(|f| f.n).max().unwrap_or(0) + 1;
                all.push(station::Flight { n, at: end.saturating_sub(last.saturating_sub(liftoff) as u64), vehicle: st.profile.name.clone(), kind: v.kind().unwrap_or("").into(), outcome: "lost".into(), liftoff_ms: liftoff, ..Default::default() });
                all.len() - 1
            });
            let f = &mut all[i];
            f.onboard_file = Some(file.clone());
            (f.max_alt, f.max_v, f.max_g) = (status.max_alt, status.max_vel, status.max_acc / 9.80665);
            f.duration_s = v.flight_time().unwrap_or(f.duration_s);
            if v.events.iter().any(|e| e.code == "Landed") {
                f.outcome = "landed".into();
            }
            if let Some(p) = v.last_fix.map(|f| (f.0, f.1)) {
                f.landing = Some(p);
                f.landing_dist = st.site.map(|s| geo::dist_bearing((s.lat, s.lon), p).0);
            }
        }
        self.save_flights();
        Ok(file)
    }

    fn on_log_data(&self, b: &[u8]) {
        let done = {
            let mut o = self.onboard.lock().unwrap();
            let Some(d) = &mut o.download else { return };
            d.on_data(b);
            d.done().then(|| o.download.take()).flatten()
        };
        if let Some(d) = done {
            match self.onboard_save(&d) {
                Ok(f) => self.emit(json!({"type": "notice", "key": "onboard", "names": [f]})),
                Err(e) => self.error(e),
            }
            self.emit(self.onboard_view());
        } else {
            self.onboard_pump();
        }
    }

    /// O voo já no diário que é o de agora (uma nave continua depois de entrar em órbita).
    fn same_flight(&self) -> Option<u32> {
        let liftoff = self.vehicle.lock().unwrap().liftoff_ms?;
        let name = self.station.lock().unwrap().profile.name.clone();
        self.flights.lock().unwrap().last().filter(|f| f.liftoff_ms == liftoff && f.vehicle == name && f.log_file == self.link.log_file()).map(|f| f.n)
    }

    fn close_flight(&self, outcome: &str) {
        if self.link.replay().is_some() {
            return;
        }
        if let Some(n) = self.same_flight() {
            let time = self.vehicle.lock().unwrap().flight_time();
            if let Some(f) = self.flights.lock().unwrap().iter_mut().find(|f| f.n == n).filter(|f| f.outcome != outcome && f.outcome != "landed") {
                f.outcome = outcome.into();
                f.duration_s = time.unwrap_or(f.duration_s);
            }
            return self.save_flights();
        }
        let f = {
            let v = self.vehicle.lock().unwrap();
            let st = self.station.lock().unwrap();
            let (Some(_), Some(s)) = (v.liftoff_ms, v.status) else { return };
            let end = v.last_fix.map(|f| (f.0, f.1)).filter(|_| outcome != "orbit");
            station::Flight {
                n: 0,
                at: self.now().saturating_sub((v.flight_time().unwrap_or(0.0) * 1000.0) as u64),
                vehicle: st.profile.name.clone(),
                kind: v.kind().unwrap_or("").into(),
                max_alt: s.max_alt,
                max_v: s.max_vel,
                max_g: s.max_acc / 9.80665,
                duration_s: v.flight_time().unwrap_or(0.0),
                predicted_apogee: self.plan.lock().unwrap().as_ref().map(|p| p.apogee),
                landing: end,
                landing_dist: st.site.zip(end).map(|(s, p)| geo::dist_bearing((s.lat, s.lon), p).0),
                outcome: outcome.into(),
                log_file: self.link.log_file(),
                notes: String::new(),
                onboard_file: None,
                liftoff_ms: v.liftoff_ms.unwrap_or(0),
            }
        };
        {
            let mut all = self.flights.lock().unwrap();
            let n = all.iter().map(|f| f.n).max().unwrap_or(0) + 1;
            tracing::info!("voo nº {n} registrado: {:.0} m, {:.0} s", f.max_alt, f.duration_s);
            all.push(station::Flight { n, ..f });
        }
        self.save_flights();
    }
}

/// Notícias do simulador: relógio, recomeço, cenário novo e o plano do piloto automático.
fn on_sim(s: &Arc<Shared>, new: SimState) {
    let old = s.sim.lock().unwrap().replace(Sim { state: new.clone(), at: Instant::now() }).map(|x| x.state);
    let fresh = old.as_ref().is_none_or(|o| o.run != new.run);
    if fresh {
        if old.is_some() {
            *s.vehicle.lock().unwrap() = Default::default();
            *s.onboard.lock().unwrap() = Default::default();
            *s.launch.lock().unwrap() = Default::default();
            s.emit(json!({"type": "track_reset"}));
            s.emit(json!({"type": "events", "events": []}));
            s.emit(s.onboard_view());
        }
        if let Some(sc) = new.scenario.as_deref().and_then(scenario::find) {
            let mut st = s.station.lock().unwrap();
            s.real.lock().unwrap().get_or_insert_with(|| st.clone());
            st.train(&sc);
        }
        s.replan_and_track();
    }
    let Some(m) = &new.mission else { return };
    let was = old.as_ref().and_then(|o| o.mission.as_ref()).filter(|_| !fresh);
    if was.is_none_or(|w| w.rev != m.rev) {
        {
            let mut st = s.station.lock().unwrap();
            if st.profile.kind == Kind::Spacecraft {
                st.profile.space.plan = m.plan.clone();
            }
        }
        s.emit_station();
    }
    if was.is_some_and(|w| w.status != "failed") && m.status == "failed" {
        s.close_flight("lost");
    }
}

fn receive_loop(shared: Arc<Shared>) {
    let s = shared.clone();
    let mut joiner = Joiner::default();
    shared.link.run(move |input| {
        let now = s.now();
        let item = match input {
            link::Input::Reset => {
                *s.vehicle.lock().unwrap() = Default::default();
                s.emit(json!({"type": "track_reset"}));
                s.emit(json!({"type": "events", "events": []}));
                return;
            }
            link::Input::Item(i) => i,
        };
        match item {
            Item::Nmea(n) => {
                if let Ok(t) = std::str::from_utf8(&n) {
                    let site = s.station.lock().unwrap().site;
                    s.vehicle.lock().unwrap().on_nmea(t, site, now);
                }
            }
            Item::Packet(p) if !p.tc && p.apid == TM_SIM => {
                if s.link.trusts_sim()
                    && let Some(x) = joiner.push(&p)
                {
                    on_sim(&s, x);
                }
            }
            Item::Packet(p) => {
                let news = s.vehicle.lock().unwrap().on_packet(&p, now);
                for n in news {
                    on_news(&s, n);
                }
            }
        }
    });
}

fn on_news(s: &Arc<Shared>, n: state::News) {
    use state::News::*;
    match n {
        Event(e) => {
            tracing::info!("evento: {} a {:.0} m", e.code, e.alt);
            if e.code == "Armed" {
                // Voo novo: as telas esquecem o anterior.
                s.emit(json!({"type": "track_reset"}));
                s.emit(json!({"type": "events", "events": []}));
            }
            let landed = e.code == "Landed";
            s.emit(json!({"type": "event", "event": e}));
            if landed {
                s.close_flight("landed");
            }
        }
        Ack { pad, ack, cmd, reason } => {
            if s.link.on_ack(pad, &ack).is_some() && cmd != "Ping" && (cmd != "LogRead" || ack.result != AckResult::Ok as u8) {
                let result = AckResult::from_u8(ack.result).map_or("Unknown", AckResult::name);
                tracing::info!("{cmd}: {result} {}", if reason == "None" { "" } else { &reason });
                s.emit(json!({"type": "ack", "cmd": cmd, "result": result, "reason": reason}));
                // A caixa recusou armar ou acender: a contagem não pode seguir como se nada fosse.
                if pad && result != "Ok" && (cmd == "PadArm" || cmd == "PadFire") {
                    s.with_launch(|l, _, _, now| ((), l.hold("pad_denied", now)));
                }
            }
        }
        Param { name, value, index, count } => {
            s.emit(json!({"type": "param", "name": name, "value": value}));
            if index + 1 == count {
                s.emit(s.params_view());
            }
        }
        Session { pad, session } => {
            s.link.set_session(pad, session);
            if !pad && s.link.replay().is_none() {
                let _ = s.link.command(boitata_core::msg::Cmd::ParamList, &[]);
            }
        }
        LogInfo(i) => {
            let mut o = s.onboard.lock().unwrap();
            // Memória apagada ou outro voo: o que se baixava já não é o que está lá.
            if o.download.as_ref().is_some_and(|d| !i.flights.contains(&d.flight)) {
                o.download = None;
            }
            if o.info.as_ref() != Some(&i) {
                o.info = Some(i);
                drop(o);
                s.emit(s.onboard_view());
            }
        }
        LogData(b) => s.on_log_data(&b),
        Outcome(o) => s.close_flight(o),
        // O cálculo das passagens leva uns instantes: fora da linha do rádio.
        Orbit => {
            let s = s.clone();
            std::thread::spawn(move || s.retrack());
        }
    }
}

async fn periodic(shared: Arc<Shared>) {
    let mut every = tokio::time::interval(Duration::from_millis(100));
    let mut tick = 0u64;
    let mut sent_track = 0usize;
    let mut lost_for = 0u32;
    loop {
        every.tick().await;
        tick += 1;
        let wall = now_ms();
        // O simulador foi embora: a hora volta a ser a de verdade, e a configuração também.
        let silent = shared.sim.lock().unwrap().as_ref().map_or(0.0, |s| s.at.elapsed().as_secs_f64());
        let paused = shared.link.replay().is_some_and(|r| r.paused());
        if silent > 5.0 && !paused {
            *shared.sim.lock().unwrap() = None;
            let real = shared.real.lock().unwrap().take();
            if let Some(st) = real {
                *shared.station.lock().unwrap() = st;
                shared.replan_and_track();
            }
        }
        if tick.is_multiple_of(2) {
            let v = shared.sim_view();
            if silent > 0.0 || !v["sim"].is_null() || tick.is_multiple_of(10) {
                shared.emit(v);
            }
        }
        if shared.sim.lock().unwrap().as_ref().is_some_and(|s| s.state.paused) {
            shared.vehicle.lock().unwrap().hold();
        }
        let now = shared.now();
        for c in shared.link.tick() {
            if c != boitata_core::msg::Cmd::Ping {
                shared.emit(json!({"type": "ack", "cmd": c.name(), "result": "Timeout", "reason": "None"}));
            }
        }
        if let Some(r) = shared.link.replay() {
            if r.paused() {
                shared.vehicle.lock().unwrap().hold();
            }
            if tick.is_multiple_of(5) {
                shared.emit(r.view());
            }
        } else {
            shared.with_launch(|l, cfg, c, now| ((), l.tick(cfg, c, now)));
            if tick.is_multiple_of(10) && shared.launch.lock().unwrap().wants_ping(wall) {
                shared.link.ping_pad();
            }
        }
        if shared.onboard.lock().unwrap().download.is_some() {
            shared.onboard_pump();
            if tick.is_multiple_of(5) {
                shared.emit(shared.onboard_view());
            }
        }
        if tick.is_multiple_of(10) {
            shared.link.flush_log();
            // Sem sinal por 10 min em voo: fecha o voo no diário.
            let lost = {
                let v = shared.vehicle.lock().unwrap();
                v.in_flight() && !v.connected()
            };
            lost_for = if lost { lost_for + 1 } else { 0 };
            if lost_for == 600 {
                shared.close_flight("lost");
            }
        }
        let stale = tick.is_multiple_of(6000) || (tick.is_multiple_of(50) && shared.tracked.lock().unwrap().passes.first().is_some_and(|p| p.los + 5000 < now)) || (tick.is_multiple_of(10) && shared.off_track());
        if stale && !shared.retracking.swap(true, Ordering::SeqCst) {
            let s = shared.clone();
            std::thread::spawn(move || {
                s.retrack();
                s.retracking.store(false, Ordering::SeqCst);
            });
        }

        let (mut v, new_track) = {
            let st = shared.station.lock().unwrap().clone();
            let mut veh = shared.vehicle.lock().unwrap();
            if tick.is_multiple_of(10) {
                veh.foresee(&st.profile);
            }
            if veh.track.len() < sent_track {
                sent_track = 0;
                shared.emit(json!({"type": "track_reset"}));
            }
            let fresh: Vec<_> = veh.track[sent_track..].to_vec();
            sent_track = veh.track.len();
            (veh.view(st.site, &st.profile, &st.wind), fresh)
        };
        v["sat"] = shared.sat_now(now);
        v["type"] = json!("telemetry");
        v["t"] = json!(now);
        v["link"] = json!({"down": *shared.link.down.lock().unwrap(), "rx_bytes": shared.link.rx_bytes.load(Ordering::Relaxed), "errors": shared.link.errors.load(Ordering::Relaxed)});
        // Para o rotor: a nave pelo SGP4; foguete e sonda pela posição recebida.
        let look = if v["sat"]["look"].is_object() { &v["sat"]["look"] } else if v["connected"] == json!(true) { &v["look"] } else { &Value::Null };
        shared.aim.set(look["az"].as_f64().zip(look["el"].as_f64()));
        shared.emit(v);
        if !new_track.is_empty() {
            shared.emit(json!({"type": "track", "points": new_track}));
        }
        if tick.is_multiple_of(2) {
            shared.emit(shared.launch_view());
        }
    }
}

/// Comparação que leva o mesmo tempo para qualquer token (não vaza o prefixo certo).
fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Token do pedido de conexão: `?token=...` na URL.
fn request_token(query: Option<&str>) -> Option<String> {
    query?.split('&').find_map(|kv| kv.strip_prefix("token=")).map(|t| t.to_string())
}

/// Token aleatório de 128 bits em hexadecimal (sem dependências: SipHash com chave aleatória).
fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
        h.write_u64(i ^ std::process::id() as u64);
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

async fn client(shared: Arc<Shared>, stream: tokio::net::TcpStream, url: String, token: Option<Arc<String>>) -> anyhow::Result<()> {
    use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
    let peer = stream.peer_addr()?;
    #[allow(clippy::result_large_err)]
    let check = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        match &token {
            Some(t) if !request_token(req.uri().query()).is_some_and(|got| same_token(&got, t)) => {
                tracing::warn!("{peer}: conexão recusada (token ausente ou errado)");
                let mut r = ErrorResponse::new(Some("token ausente ou errado: use ws://host:porta/?token=...".into()));
                *r.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::UNAUTHORIZED;
                Err(r)
            }
            _ => Ok(resp),
        }
    };
    let ws = tokio_tungstenite::accept_hdr_async(stream, check).await?;
    tracing::info!("interface conectada: {peer}");
    let (mut sink, mut source) = ws.split();
    let mut rx = shared.tx.subscribe();
    let first = {
        let presets: Vec<Value> = presets().into_iter().map(|(id, p)| json!({"id": id, "profile": p})).collect();
        let scenarios: Vec<Value> = scenario::scenarios().iter().map(|s| json!({"id": s.id, "group": s.group, "preset": s.preset, "place": s.place})).collect();
        let replay = shared.link.replay().map(|r| r.file.clone());
        let v = shared.vehicle.lock().unwrap();
        vec![
            json!({"type": "hello", "bridge": "boitata-bridge", "version": env!("CARGO_PKG_VERSION"), "link": replay.clone().unwrap_or(url), "replay": replay.is_some(), "log_file": shared.link.log_file(), "presets": presets, "motors": motor::generic_motors(), "engines": motor::space_engines(), "launchers": ascent::launchers(), "scenarios": scenarios}),
            json!({"type": "track_reset"}),
            json!({"type": "track", "points": v.track}),
            json!({"type": "events", "events": v.events}),
        ]
    };
    let station = shared.station.lock().unwrap().view();
    let rest = [station, shared.params_view(), shared.flights_view(), shared.onboard_view(), shared.plan_view(), shared.orbit_view(), shared.launch_view(), shared.climb.lock().unwrap().clone(), shared.sim_view()];
    for m in first.into_iter().chain(rest) {
        sink.send(WsMsg::text(m.to_string())).await?;
    }
    shared.clients.fetch_add(1, Ordering::SeqCst);
    let writer = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(t) => {
                    if sink.send(WsMsg::text(t.as_str())).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(n)) => tracing::warn!("{peer}: {n} mensagens descartadas (cliente lento)"),
                Err(_) => break,
            }
        }
    });
    while let Some(msg) = source.next().await {
        let text = match msg {
            Ok(WsMsg::Text(t)) => t,
            Ok(WsMsg::Close(_)) | Err(_) => break,
            _ => continue,
        };
        match serde_json::from_str::<commands::Command>(&text) {
            Ok(c) => {
                // Alguns comandos vão à internet: fora da linha do WebSocket.
                let s = shared.clone();
                let done = tokio::task::spawn_blocking(move || {
                    if let Err(e) = commands::execute(&s, c) {
                        s.error(e);
                    }
                });
                // Um de cada vez, na ordem em que chegaram, salvo os demorados.
                let _ = tokio::time::timeout(Duration::from_millis(300), done).await;
            }
            Err(e) => shared.error(format!("comando inválido: {e}")),
        }
    }
    writer.abort();
    shared.clients.fetch_sub(1, Ordering::SeqCst);
    tracing::info!("interface desconectada: {peer}");
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    let args = Args::parse();
    if args.exit_with_parent {
        boitata_bridge::exit_when_stdin_closes();
    }
    let source = match &args.replay {
        Some(p) => {
            let r = link::Player::open(p, args.replay_speed)?;
            tracing::info!("reproduzindo {} ({:.0} s)", p.display(), r.duration_s());
            link::Source::Replay(r)
        }
        None => {
            // Endereço errado é erro já; rádio desligado a ponte espera.
            if let Err(e) = boitata_bridge::transport::Transport::open(&args.link)
                && (e.kind() == std::io::ErrorKind::InvalidInput || args.link.starts_with("udp"))
            {
                anyhow::bail!("{}: {e}", args.link);
            }
            link::Source::Live { url: args.link.clone(), conn: Mutex::new(None) }
        }
    };
    let log_dir = (!args.no_log && args.replay.is_none()).then(|| args.log_dir.clone());
    if let Some(d) = &log_dir {
        tracing::info!("voos gravados em {}", d.display());
    }
    // Na rede, a ponte nunca fica aberta sem token.
    let local = args.ws.starts_with("127.") || args.ws.starts_with("localhost:") || args.ws.starts_with("[::1]");
    let token = match (args.token.clone().filter(|t| !t.is_empty()), local) {
        (Some(t), _) => Some(t),
        (None, true) => None,
        (None, false) => {
            let t = random_token();
            tracing::warn!("WebSocket aberto na rede sem --token: use ws://<IP desta máquina>:{}/?token={t}", args.ws.rsplit(':').next().unwrap_or("8775"));
            Some(t)
        }
    };
    let token = token.map(Arc::new);
    let st: station::Station = station::load(&args.station_file);
    tracing::info!("configuração em {}", args.station_file.display());
    let shared = Arc::new(Shared {
        link: link::Link::new(source, log_dir),
        vehicle: Mutex::default(),
        launch: Mutex::default(),
        flights: Mutex::new(station::load(&args.flights_file)),
        plan: Mutex::new(None),
        plan_seq: AtomicU64::new(0),
        tracked: Mutex::default(),
        onboard: Mutex::default(),
        aim: rotator::Aim::default(),
        sim: Mutex::new(None),
        real: Mutex::new(None),
        climb: Mutex::new(json!({"type": "ascent"})),
        retracking: AtomicBool::new(false),
        tx: broadcast::channel(1024).0,
        clients: AtomicUsize::new(0),
        station_file: args.station_file.clone(),
        flights_file: args.flights_file.clone(),
        station: Mutex::new(st),
    });
    shared.link.set_key(&shared.station.lock().unwrap().key.clone());
    shared.replan(150);
    shared.retrack();
    let s = shared.clone();
    std::thread::Builder::new().name("radio".into()).spawn(move || receive_loop(s))?;
    let s = shared.clone();
    std::thread::Builder::new().name("rotor".into()).spawn(move || rotator::run(s))?;
    let listener = TcpListener::bind(&args.ws).await.map_err(|e| anyhow::anyhow!("{}: {e}", args.ws))?;
    tracing::info!("WebSocket em ws://{}", args.ws);
    tokio::spawn(periodic(shared.clone()));
    let url = args.link.clone();
    loop {
        let (stream, _) = listener.accept().await?;
        let (s, u, t) = (shared.clone(), url.clone(), token.clone());
        tokio::spawn(async move {
            if let Err(e) = client(s, stream, u, t).await {
                tracing::debug!("cliente: {e}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn token_na_url() {
        assert_eq!(request_token(Some("x=1&token=abc&y=2")), Some("abc".into()));
        assert_eq!(request_token(Some("x=1")), None);
        assert!(same_token("abc", "abc") && !same_token("abc", "abd") && !same_token("abc", "abcd"));
        assert_ne!(random_token(), random_token());
    }
}
