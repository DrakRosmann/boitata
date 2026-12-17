//! Comandos da interface.

use crate::{online, station, Shared};
use boitata_bridge::motor::parse_eng;
use boitata_bridge::simctl::SimCommand;
use boitata_bridge::{profile::Kind, simulator::onboard_params};
use boitata_core::msg::{Cmd, Equipment, Pointing, State};
use boitata_core::params::Params;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize, Debug)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Telecomando sem argumento ou com um número (modo, ligado/desligado).
    Uplink {
        name: String,
        #[serde(default)]
        arg: Option<u8>,
    },
    ParamSet { name: String, value: f32 },
    /// Controle da nave: para onde apontar (nome do modo), girar o alvo, mudar o giro e empurrar.
    /// Graus, °/s e m/s nos eixos do corpo.
    Point { mode: String },
    Turn { axis: u8, deg: f64 },
    Spin { axis: u8, rate: f64 },
    Translate { v: [f64; 3] },
    Burn { dv: f32 },
    /// Fecha um grupo de propulsores ou troca de sensor (`what`: thrusters ou sensor).
    Switch { what: String, to: u8 },
    /// Manda ao veículo os parâmetros que saem do perfil (estágios e altitudes dos paraquedas).
    PushProfile,
    CountStart,
    CountHold,
    CountResume,
    CountScrub,
    Check { index: usize, done: bool },
    Vote { who: String, go: Option<bool> },
    ConfigSet { patch: Box<station::Patch> },
    Plan {
        #[serde(default)]
        runs: Option<usize>,
    },
    /// Busca o vento previsto para daqui a `hours` horas.
    WindFetch {
        #[serde(default)]
        hours: f64,
    },
    TleFetch { query: String },
    TleText { text: String },
    MotorsImport { text: String },
    MotorDelete { name: String },
    Replay {
        #[serde(default)]
        paused: Option<bool>,
        #[serde(default)]
        speed: Option<f64>,
        #[serde(default)]
        seek: Option<f64>,
    },
    FlightNote { n: u32, text: String },
    FlightDelete { n: u32 },
    /// Baixa da memória do veículo o voo de número `n` de lá.
    OnboardFetch { n: u16 },
    OnboardCancel,
    OnboardErase,
    /// Controles do simulador.
    Sim {
        #[serde(rename = "do")]
        action: SimCommand,
    },
}

pub fn execute(s: &Arc<Shared>, c: Command) -> Result<(), String> {
    match c {
        Command::Uplink { name, arg } => {
            let cmd = Cmd::ALL.iter().copied().find(|c| c.name() == name).ok_or_else(|| format!("comando desconhecido: {name}"))?;
            if matches!(cmd, Cmd::PadArm | Cmd::PadFire) {
                return Err("a caixa de ignição só é acionada pela contagem".into());
            }
            if matches!(cmd, Cmd::ParamSet | Cmd::LogRead | Cmd::LogErase | Cmd::Point | Cmd::Turn | Cmd::Spin | Cmd::Translate | Cmd::Burn | Cmd::Switch) {
                return Err("esse comando tem um pedido próprio na ponte".into());
            }
            let arg = match cmd {
                Cmd::Deploy | Cmd::Buzzer | Cmd::SetMode | Cmd::Payload | Cmd::PadSiren => vec![arg.ok_or("falta o argumento do comando")?],
                _ => vec![],
            };
            s.link.command(cmd, &arg)
        }
        Command::Point { mode } => {
            let m = Pointing::ALL.iter().find(|m| m.name() == mode).ok_or_else(|| format!("comando desconhecido: {mode}"))?;
            s.link.command(Cmd::Point, &[*m as u8])
        }
        Command::Turn { axis, deg } => s.link.command(Cmd::Turn, &axis_args(axis, deg * 100.0)?),
        Command::Spin { axis, rate } => s.link.command(Cmd::Spin, &axis_args(axis, rate * 1000.0)?),
        Command::Translate { v } => {
            let mut a = vec![];
            for x in v {
                a.extend(small(x * 1000.0)?.to_be_bytes());
            }
            s.link.command(Cmd::Translate, &a)
        }
        Command::Burn { dv } => s.link.command(Cmd::Burn, &dv.to_be_bytes()),
        Command::Switch { what, to } => {
            let e = match what.as_str() {
                "thrusters" => Equipment::Thrusters,
                "sensor" => Equipment::Sensor,
                _ => return Err(format!("comando desconhecido: {what}")),
            };
            s.link.command(Cmd::Switch, &[e as u8, to])
        }
        Command::ParamSet { name, value } => set_param(s, &name, value),
        Command::PushProfile => {
            let p = s.station.lock().unwrap().profile.clone();
            for (n, v) in onboard_params(&p) {
                set_param(s, n, v)?;
            }
            // Reserva por tempo, com folga sobre o apogeu previsto: abre o paraquedas mesmo se o
            // acelerômetro travar e o estimador não perceber o apogeu.
            let t = s.plan.lock().unwrap().as_ref().map_or(0.0, |r| r.t_apogee);
            if p.kind == Kind::Rocket && t > 0.0 {
                set_param(s, "APOGEE_TMR", (t * 1.2 + 2.0).ceil().min(900.0) as f32)?;
            }
            Ok(())
        }
        Command::CountStart => s.with_launch(|l, cfg, c, now| (l.start(cfg, c, now), vec![])),
        Command::CountResume => s.with_launch(|l, cfg, c, now| (l.resume(cfg, c, now), vec![])),
        Command::CountHold => {
            s.with_launch(|l, _, _, now| ((), l.hold("manual", now)));
            Ok(())
        }
        Command::CountScrub => {
            s.with_launch(|l, _, _, _| ((), l.scrub()));
            Ok(())
        }
        Command::Check { index, done } => {
            s.with_launch(|l, cfg, _, _| (l.check(cfg, index, done), vec![]));
            Ok(())
        }
        Command::Vote { who, go } => {
            s.with_launch(|l, cfg, _, now| ((), l.vote(cfg, &who, go, now)));
            Ok(())
        }
        Command::ConfigSet { patch } => {
            let replan = patch.site.is_some() || patch.rail.is_some() || patch.profile.is_some() || patch.wind.is_some();
            let retrack = patch.site.is_some() || patch.profile.is_some();
            if patch.launch.is_some() && !matches!(s.launch.lock().unwrap().phase, crate::launch::Phase::Idle | crate::launch::Phase::Flight) {
                return Err("cancele a contagem antes de mudar a configuração dela".into());
            }
            let key = patch.key.is_some();
            let nodes = |p: &boitata_bridge::profile::Profile| p.space.plan.as_ref().map_or(vec![], |p| p.nodes.clone());
            let (was, plan, same) = {
                let mut st = s.station.lock().unwrap();
                let (was, name) = (nodes(&st.profile), st.profile.name.clone());
                st.apply(*patch)?;
                (was, nodes(&st.profile), st.profile.name == name)
            };
            // No treino, mexer nas queimas é assumir o comando da nave.
            if same && was != plan && s.sim.lock().unwrap().as_ref().is_some_and(|x| x.state.mission.is_some()) {
                s.link.sim_command(&SimCommand::Plan(plan))?;
            }
            if key {
                let k = s.station.lock().unwrap().key.clone();
                s.link.set_key(&k);
            }
            s.save_station();
            s.emit_station();
            if replan {
                s.replan(150);
            }
            if retrack {
                s.retrack();
            }
            Ok(())
        }
        Command::Plan { runs } => {
            s.replan(runs.unwrap_or(300).min(2000));
            Ok(())
        }
        Command::WindFetch { hours } => {
            let site = s.station.lock().unwrap().site.ok_or("defina antes o local de lançamento")?;
            let at = boitata_bridge::now_ms() + (hours.clamp(0.0, 168.0) * 3_600_000.0) as u64;
            let (wind, t) = online::fetch_wind(site, at)?;
            {
                let mut st = s.station.lock().unwrap();
                st.wind = wind;
                st.wind_source = "open-meteo".into();
                st.wind_time = t;
            }
            s.save_station();
            s.emit_station();
            s.replan(150);
            Ok(())
        }
        Command::TleFetch { query } => set_tle(s, online::fetch_tle(&query)?),
        Command::TleText { text } => set_tle(s, online::parse_tle(&text).ok_or("não achei as duas linhas do TLE no texto")?),
        Command::MotorsImport { text } => {
            let new = parse_eng(&text)?;
            let names: Vec<String> = new.iter().map(|m| m.name.clone()).collect();
            {
                let mut st = s.station.lock().unwrap();
                st.motors.retain(|m| !names.contains(&m.name));
                st.motors.extend(new);
                if st.motors.len() > 500 {
                    return Err("motores demais guardados (máximo 500)".into());
                }
            }
            s.save_station();
            s.emit_station();
            s.emit(json!({"type": "notice", "key": "motors", "names": names}));
            Ok(())
        }
        Command::MotorDelete { name } => {
            s.station.lock().unwrap().motors.retain(|m| m.name != name);
            s.save_station();
            s.emit_station();
            Ok(())
        }
        Command::Replay { paused, speed, seek } => {
            s.link.replay().ok_or("não é uma reprodução")?.control(paused, speed, seek);
            Ok(())
        }
        Command::FlightNote { n, text } => {
            if let Some(f) = s.flights.lock().unwrap().iter_mut().find(|f| f.n == n) {
                f.notes = text.chars().take(2000).collect();
            }
            s.save_flights();
            Ok(())
        }
        Command::OnboardFetch { n } => s.onboard_fetch(n),
        Command::OnboardCancel => {
            s.onboard.lock().unwrap().download = None;
            s.emit(s.onboard_view());
            Ok(())
        }
        Command::OnboardErase => {
            if s.onboard.lock().unwrap().download.is_some() {
                return Err("espere a gravação terminar de baixar antes de apagar".into());
            }
            s.link.command(Cmd::LogErase, &[])
        }
        Command::Sim { action } => s.link.sim_command(&action),
        Command::FlightDelete { n } => {
            s.flights.lock().unwrap().retain(|f| f.n != n);
            s.save_flights();
            Ok(())
        }
    }
}

fn small(v: f64) -> Result<i16, String> {
    let v = v.round();
    if v.is_finite() && v.abs() <= i16::MAX as f64 { Ok(v as i16) } else { Err("pedido grande demais para um comando só".into()) }
}
fn axis_args(axis: u8, v: f64) -> Result<Vec<u8>, String> {
    let mut a = vec![axis];
    a.extend(small(v)?.to_be_bytes());
    Ok(a)
}

fn set_param(s: &Shared, name: &str, value: f32) -> Result<(), String> {
    let i = Params::index(name).ok_or_else(|| format!("parâmetro desconhecido: {name}"))?;
    let d = &boitata_core::params::DEFS[i];
    if !(value >= d.min && value <= d.max) {
        return Err(format!("{name}: use de {} a {}", d.min, d.max));
    }
    if s.vehicle.lock().unwrap().state() == Some(State::Armed) {
        return Err("desarme o veículo antes de mudar parâmetros".into());
    }
    let mut arg = vec![i as u8];
    arg.extend(value.to_be_bytes());
    s.link.command(Cmd::ParamSet, &arg)
}

fn set_tle(s: &Arc<Shared>, (name, l1, l2): (String, String, String)) -> Result<(), String> {
    boitata_bridge::orbit::Sat::from_tle(&name, &l1, &l2)?;
    {
        let mut st = s.station.lock().unwrap();
        st.profile.space = boitata_bridge::profile::Space { name, tle1: l1, tle2: l2, plan: None, ..st.profile.space.clone() };
    }
    s.save_station();
    s.emit_station();
    s.retrack();
    Ok(())
}
