//! Veículo simulado: foguete, sonda em balão ou nave com o lançador dela, e a caixa de ignição.
//!
//! Os sensores saem da física (`physics`, `orbit`) e entram no mesmo computador de voo que
//! roda na placa (`boitata-core`): o que decide abrir o paraquedas aqui é o código de voo.

use boitata_bridge::mission::Status;
use boitata_bridge::scenario::{self, Scenario};
use boitata_bridge::simctl::{pack, Joiner, SimCommand, TC_SIM};
use boitata_bridge::simulator::{Board, Config, Fail, Sim, Start};
use boitata_bridge::{exit_when_stdin_closes, now_ms, planner::Site, profile::*, transport::Transport, Rng};
use boitata_core::auth::key_from_phrase;
use boitata_core::fc::TxQueue;
use boitata_core::frame::{Deframer, Item, Packet};
use boitata_core::msg::{id, TM_VEHICLE};
use boitata_core::pad::PadBox;
use clap::Parser;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Parser, Debug)]
#[command(version, about = "Veículo simulado da Boitatá")]
struct Args {
    /// Endereço do rádio
    #[arg(long, default_value = "udpout:127.0.0.1:14650")]
    link: String,
    /// Cenário de treino: lugar, veículo, vento e falhas prontos (lista com --scenarios)
    #[arg(long)]
    scenario: Option<String>,
    /// Mostra os cenários e sai
    #[arg(long)]
    scenarios: bool,
    /// Perfil pronto: modelo, alta_potencia, universitario, sondagem, balao, nave, lua…
    #[arg(long, default_value = "alta_potencia")]
    preset: String,
    /// Perfil em JSON (o mesmo que a estação guarda); vale mais que --preset
    #[arg(long)]
    profile_file: Option<PathBuf>,
    #[arg(long, default_value_t = -2.3733, allow_hyphen_values = true)]
    lat: f64,
    #[arg(long, default_value_t = -44.3964, allow_hyphen_values = true)]
    lon: f64,
    #[arg(long, default_value_t = 40.0, allow_hyphen_values = true)]
    elev: f64,
    /// Vento constante: de onde sopra / m/s
    #[arg(long, default_value = "90/4")]
    wind: String,
    /// Inclinação da rampa / para onde, graus
    #[arg(long, default_value = "4/90")]
    rail: String,
    /// Frase da chave de comando
    #[arg(long, env = "BOITATA_KEY", default_value = "", hide_env_values = true)]
    key: String,
    /// Aceleração do tempo: até 60 em foguetes e balões, 864000 no espaço; 0 = automática
    #[arg(long)]
    time_scale: Option<f64>,
    /// Nave: começa já em órbita, sem o lançamento
    #[arg(long)]
    in_orbit: bool,
    /// Nave: o rádio só alcança quando ela passa por cima da estação
    #[arg(long)]
    one_station: bool,
    /// Data em que o mundo simulado começa, ms Unix
    #[arg(long)]
    date: Option<f64>,
    /// Sem caixa de ignição: decola sozinho segundos depois de armar
    #[arg(long)]
    no_pad_box: bool,
    /// Segundos entre armar e decolar, no balão e sem a caixa
    #[arg(long, default_value_t = 12.0)]
    release_after: f64,
    /// Falha a treinar (pode repetir)
    #[arg(long, value_enum)]
    fail: Vec<Fail>,
    /// Pacotes perdidos no rádio, %
    #[arg(long, default_value_t = 0.0)]
    loss: f64,
    /// Semente do vento e do ruído
    #[arg(long, default_value_t = 1)]
    seed: u64,
    #[arg(long)]
    exit_with_parent: bool,
}

/// "270/6" → (270, 6)
fn pair(s: &str) -> anyhow::Result<(f64, f64)> {
    let (a, b) = s.split_once('/').ok_or_else(|| anyhow::anyhow!("use dois números separados por barra, como 270/6 (recebido {s:?})"))?;
    Ok((a.trim().parse()?, b.trim().parse()?))
}

/// O veículo, a placa e a caixa de ignição de um treino.
struct Rig {
    sim: Sim,
    board: Board,
    pad: Option<PadBox>,
    scenario: Option<Scenario>,
    run: u32,
    speed: f64,
}

impl Rig {
    fn new(args: &Args, scenario: Option<Scenario>, seed: &mut Rng) -> anyhow::Result<Rig> {
        let profile = match (&scenario, &args.profile_file) {
            (Some(s), _) => s.profile(),
            (None, Some(f)) => serde_json::from_str::<Profile>(&std::fs::read_to_string(f)?)?,
            (None, None) => {
                let ids: Vec<_> = presets().iter().map(|p| p.0).collect();
                presets().into_iter().find(|p| p.0 == args.preset).map(|p| p.1).ok_or_else(|| anyhow::anyhow!("perfil desconhecido: {:?} (use {})", args.preset, ids.join(", ")))?
            }
        };
        profile.check().map_err(anyhow::Error::msg)?;
        let mut fail = args.fail.clone();
        let (mut site, mut wind, mut rail) = (Site { lat: args.lat, lon: args.lon, elev: args.elev }, pair(&args.wind)?, pair(&args.rail)?);
        if let Some(s) = &scenario {
            (site, wind, rail) = (s.site, s.wind, s.rail);
            fail.extend(&s.fails);
            if s.surprise {
                // Na acoplagem, só o que atrapalha a pilotagem.
                let list = if s.from == Start::Near { vec![Fail::Thruster, Fail::Sensor, Fail::Camera] } else { Fail::of(&profile) };
                fail = vec![list[(seed.uniform() * list.len() as f64) as usize]];
            }
        }
        let key = key_from_phrase(&args.key);
        let start = std::time::Instant::now();
        let config = Config { site, wind, rail, fail: vec![], no_pad_box: args.no_pad_box, release_after: args.release_after, loss: args.loss, seed: args.seed, in_orbit: args.in_orbit && scenario.is_none(), from: scenario.as_ref().map_or(Start::Normal, |s| s.from), date: args.date };
        let mut sim = Sim::new(config, profile.clone())?;
        sim.set_fails(fail);
        if args.one_station {
            sim.set_network(false);
        }
        let launched = profile.kind == Kind::Rocket || sim.mission().is_some_and(|m| !m.separated());
        tracing::info!("{}{} pronto em {:.1} s", scenario.as_ref().map_or(String::new(), |s| format!("cenário {}: ", s.id)), profile.name, start.elapsed().as_secs_f64());
        let speed = args.time_scale.or(scenario.as_ref().map(|s| s.speed)).unwrap_or(1.0);
        Ok(Rig {
            sim,
            board: Board::new(&profile, key, seed.next_u64()),
            pad: (launched && !args.no_pad_box).then(|| PadBox::new(key, seed.next_u64() as u32)),
            scenario,
            run: seed.next_u64() as u32,
            speed,
        })
    }
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    let args = Args::parse();
    if args.scenarios {
        for s in scenario::scenarios() {
            println!("{:16} {} em {}", s.id, s.profile().name, s.place);
        }
        return Ok(());
    }
    if args.exit_with_parent {
        exit_when_stdin_closes();
    }
    let find = |id: &str| scenario::find(id).ok_or_else(|| anyhow::anyhow!("cenário desconhecido: {id:?} (veja --scenarios)"));
    let first = args.scenario.as_deref().map(find).transpose()?;
    anyhow::ensure!(args.time_scale.is_none_or(|t| t == 0.0 || (1.0..=864_000.0).contains(&t)), "use --time-scale de 1 a 864000, ou 0 para a automática");
    let link = Transport::open(&args.link)?;
    let mut seed = Rng::new(now_ms());
    let mut rig = Rig::new(&args, first, &mut seed)?;
    tracing::info!("falando por {}", args.link);

    let mut deframer = Deframer::new();
    let mut tx = TxQueue::new();
    let mut buf = [0u8; 2048];
    let started = Instant::now();
    let mut due = started;
    let mut state = rig.board.fc.state;
    let (mut joiner, mut msg_n, mut told) = (Joiner::default(), 0u8, None::<Instant>);
    let (mut paused, mut skip) = (false, false);
    // Eventos de quando ninguém ouvia: a nave guarda e conta depois.
    let mut missed: Vec<Packet> = vec![];
    // O rádio é lido noutra linha de execução: a leitura espera até 200 ms.
    let link = std::sync::Arc::new(link);
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Packet>();
    let reader = link.clone();
    std::thread::spawn(move || {
        loop {
            match reader.read(&mut buf) {
                Ok(n) => {
                    for b in &buf[..n] {
                        if let Some(Item::Packet(p)) = deframer.push(*b)
                            && cmd_tx.send(p).is_err()
                        {
                            return;
                        }
                    }
                }
                Err(e) => {
                    tracing::error!("rádio: {e}");
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
    });

    loop {
        while let Ok(p) = cmd_rx.try_recv() {
            if p.tc && p.apid == TC_SIM {
                let Some(c) = joiner.push::<SimCommand>(&p) else { continue };
                tracing::info!("treino: {c:?}");
                told = None;
                match c {
                    SimCommand::Speed(x) if x.is_finite() => rig.speed = if x <= 0.0 { 0.0 } else { x.clamp(1.0, 864_000.0) },
                    SimCommand::Speed(_) => {}
                    SimCommand::Pause(on) => paused = on,
                    SimCommand::Fails(f) => {
                        rig.sim.set_fails(f);
                        // Quem mexe nas falhas já sabe quais são.
                        if let Some(s) = &mut rig.scenario {
                            s.surprise = false;
                        }
                    }
                    SimCommand::Wind(from, speed) if from.is_finite() && speed.is_finite() => rig.sim.set_wind(from, speed),
                    SimCommand::Wind(..) => {}
                    SimCommand::Skip => skip = true,
                    SimCommand::Autopilot(on) => {
                        if let Some(m) = rig.sim.mission_mut() {
                            m.set_auto(on);
                        }
                    }
                    SimCommand::Network(on) => rig.sim.set_network(on),
                    SimCommand::Plan(nodes) => {
                        if let Some(m) = rig.sim.mission_mut() {
                            m.fly(nodes);
                        }
                    }
                    SimCommand::Restart(id) => {
                        let next = match id.as_deref().map(find) {
                            Some(Err(e)) => {
                                tracing::error!("{e}");
                                continue;
                            }
                            Some(Ok(s)) => Some(s),
                            None => rig.scenario.as_ref().and_then(|s| scenario::find(s.id)),
                        };
                        let speed = rig.speed;
                        match Rig::new(&args, next, &mut seed) {
                            Ok(r) => rig = r,
                            Err(e) => tracing::error!("recomeço: {e}"),
                        }
                        if id.is_none() {
                            rig.speed = speed;
                        }
                        (paused, skip) = (false, false);
                        (state, due) = (rig.board.fc.state, Instant::now());
                        tx.clear();
                        missed.clear();
                    }
                }
            } else if rig.sim.radio() {
                rig.board.fc.command(&p, &mut tx);
                if let Some(r) = rig.pad.as_mut().and_then(|b| b.command(&p)) {
                    let _ = link.write(&r.to_frame());
                }
            }
        }
        let space = rig.sim.mission().is_some_and(|m| m.separated());
        let rate = rig.sim.rate(rig.speed);
        // No espaço a física anda em passos grandes; na subida e nos foguetes, de 10 ms.
        let (dt, real) = if space { (rate * 0.05, 0.05) } else { (0.01, 0.01 / rate) };
        if !paused {
            let jump = if std::mem::take(&mut skip) { rig.sim.mission().map_or(0.0, |m| m.jump()) } else { 0.0 };
            rig.board.step(&mut rig.sim, if jump > 0.0 { jump } else { dt }, &mut tx);
        }
        if told.is_none_or(|t| t.elapsed() > Duration::from_millis(200)) {
            told = Some(Instant::now());
            let mut v = rig.sim.view();
            (v.run, v.paused, v.speed, v.rate) = (rig.run, paused, rig.speed, if paused { 0.0 } else { rate });
            v.scenario = rig.scenario.as_ref().map(|s| s.id.into());
            if rig.scenario.as_ref().is_some_and(|s| s.surprise) {
                v.fails.clear();
            }
            for p in pack(&v, false, &mut msg_n) {
                let _ = link.write(&p.to_frame());
            }
        }
        let fc = &rig.board.fc;
        if fc.state != state {
            tracing::info!("T{:.1} s: {:?} → {:?} a {:.0} m, {:.1} m/s", rig.sim.t(), state, fc.state, fc.alt(), fc.vz());
            state = fc.state;
        }
        if let Some(b) = &mut rig.pad {
            let mut q = heapless::Vec::new();
            // A caixa vive no tempo de verdade: conta o silêncio da estação em segundos reais.
            let mut inputs = rig.sim.pad_inputs();
            inputs.t_ms = started.elapsed().as_millis() as u32;
            let o = b.step(&inputs, &mut q);
            if !paused {
                rig.sim.pad_feedback(o);
            }
            for p in q {
                let _ = link.write(&p.to_frame());
            }
            // Em órbita, a rampa ficou para trás.
            if rig.sim.mission().is_some_and(|m| m.status != Status::Pad && m.separated()) {
                rig.pad = None;
            }
        }
        let heard = rig.sim.radio();
        if heard {
            for p in missed.drain(..) {
                let _ = link.write(&p.to_frame());
            }
        }
        while let Some(p) = tx.pop_front() {
            if heard {
                let _ = link.write(&p.to_frame());
            } else if space && p.apid == TM_VEHICLE | id::EVENT && missed.len() < 64 {
                missed.push(p);
            }
        }
        due += Duration::from_secs_f64(if paused { 0.05 } else { real });
        if let Some(d) = due.checked_duration_since(Instant::now()) {
            // Dormidas curtas demais atrasam; junta alguns passos.
            if d > Duration::from_millis(2) {
                std::thread::sleep(d);
            }
        } else if due.elapsed() > Duration::from_millis(500) {
            due = Instant::now();
        }
    }
}
