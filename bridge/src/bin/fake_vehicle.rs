//! Veículo simulado: foguete, sonda em balão ou nave em órbita, com a caixa de ignição.
//!
//! Os sensores saem da física (`physics`, `orbit`) e entram no mesmo computador de voo que
//! roda na placa (`boitata-core`): o que decide abrir o paraquedas aqui é o código de voo.

use boitata_bridge::simulator::{flight_computer, Config, Fail, Sim};
use boitata_bridge::{exit_when_stdin_closes, now_ms, planner::Site, profile::*, transport::Transport, Rng};
use boitata_core::auth::key_from_phrase;
use boitata_core::fc::TxQueue;
use boitata_core::frame::{Deframer, Item, Packet};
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
    /// Perfil pronto: modelo, alta_potencia, universitario, sondagem, balao ou nave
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
    /// Aceleração do tempo (1 a 60)
    #[arg(long, default_value_t = 1.0)]
    time_scale: f64,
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

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    let args = Args::parse();
    if args.exit_with_parent {
        exit_when_stdin_closes();
    }
    let profile = match &args.profile_file {
        Some(f) => serde_json::from_str::<Profile>(&std::fs::read_to_string(f)?)?,
        None => {
            let ids: Vec<_> = presets().iter().map(|p| p.0).collect();
            presets().into_iter().find(|p| p.0 == args.preset).map(|p| p.1).ok_or_else(|| anyhow::anyhow!("perfil desconhecido: {:?} (use {})", args.preset, ids.join(", ")))?
        }
    };
    profile.check().map_err(anyhow::Error::msg)?;
    anyhow::ensure!((1.0..=60.0).contains(&args.time_scale), "use --time-scale de 1 a 60");
    // A órbita segue o relógio de verdade: a estação prevê as passagens por ele.
    let scale = if profile.kind == Kind::Spacecraft { 1.0 } else { args.time_scale };
    let link = Transport::open(&args.link)?;
    let key = key_from_phrase(&args.key);
    let mut seed = Rng::new(now_ms());
    let mut fc = flight_computer(&profile, key, seed.next_u64() as u32);
    let mut pad = (profile.kind == Kind::Rocket && !args.no_pad_box).then(|| PadBox::new(key, seed.next_u64() as u32));
    tracing::info!("{}: {} por {}", args.preset, profile.name, args.link);
    let site = Site { lat: args.lat, lon: args.lon, elev: args.elev };
    let config = Config { site, wind: pair(&args.wind)?, rail: pair(&args.rail)?, fail: args.fail, no_pad_box: args.no_pad_box, release_after: args.release_after, loss: args.loss, seed: args.seed };
    let mut sim = Sim::new(config, profile.clone())?;

    const DT: f64 = 0.01;
    let mut deframer = Deframer::new();
    let mut tx = TxQueue::new();
    let mut buf = [0u8; 2048];
    let started = Instant::now();
    let mut due = started;
    let mut state = fc.state;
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
            if sim.radio() {
                fc.command(&p, &mut tx);
                if let Some(r) = pad.as_mut().and_then(|b| b.command(&p)) {
                    let _ = link.write(&r.to_frame());
                }
            }
        }
        let s = sim.step(DT);
        let out = fc.step(&s, &mut tx);
        sim.feedback(&fc, out);
        if fc.state != state {
            tracing::info!("T{:.1} s: {:?} → {:?} a {:.0} m, {:.1} m/s", sim.t(), state, fc.state, fc.alt(), fc.vz());
            state = fc.state;
        }
        if out.reboot {
            tracing::info!("reiniciando o computador de voo");
            let params = fc.params.clone();
            fc = flight_computer(&profile, key, seed.next_u64() as u32);
            fc.params = params;
        }
        if let Some(b) = &mut pad {
            let mut q = heapless::Vec::new();
            // A caixa vive no tempo de verdade: conta o silêncio da estação em segundos reais.
            let mut inputs = sim.pad_inputs();
            inputs.t_ms = started.elapsed().as_millis() as u32;
            let o = b.step(&inputs, &mut q);
            sim.pad_feedback(o);
            for p in q {
                let _ = link.write(&p.to_frame());
            }
        }
        while let Some(p) = tx.pop_front() {
            if sim.radio() {
                let _ = link.write(&p.to_frame());
            }
        }
        due += Duration::from_secs_f64(DT / scale);
        if let Some(d) = due.checked_duration_since(Instant::now()) {
            // Dormidas curtas demais atrasam; junta alguns passos.
            if d > Duration::from_millis(2) {
                std::thread::sleep(d);
            }
        } else if due.elapsed() > Duration::from_secs(2) {
            due = Instant::now();
        }
    }
}
