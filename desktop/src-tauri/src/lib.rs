//! Aplicativo desktop da estação Boitatá.
//!
//! A janela mostra a mesma interface do `gcs-web/`. Este processo cuida do resto:
//! sobe a ponte (`boitata-bridge`) e, no modo simulador, o veículo simulado
//! (`boitata-vehicle`), ambos empacotados junto com o app. Trocar de conexão é
//! parar e subir a ponte de novo — as portas são liberadas pelo sistema e um
//! travamento da ponte não derruba a janela.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Manager, RunEvent, State};

/// Portas padrão; mudam com BOITATA_WS_PORT e BOITATA_SIM_PORT (para rodar duas cópias do
/// app ao mesmo tempo, por exemplo).
const DEFAULT_WS_PORT: u16 = 8775;
const DEFAULT_SIM_PORT: u16 = 14650;

fn port(var: &str, default: u16) -> u16 {
    std::env::var(var).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// WebSocket da ponte; só a própria máquina acessa.
fn bridge_ws() -> String {
    format!("127.0.0.1:{}", port("BOITATA_WS_PORT", DEFAULT_WS_PORT))
}
/// Senha do WebSocket desta execução do app: só a janela do app a conhece, então
/// outro programa ou página aberta no navegador não comanda o veículo pela ponte.
fn session_token() -> String {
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

/// Linhas de log guardadas para mostrar na tela de conexão.
const LOG_LINES: usize = 400;

/// Como chegar ao veículo. Vem da tela "Conectar" da interface.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkConfig {
    /// Veículo simulado embutido, com o programa do computador de bordo.
    Simulator {
        /// "meu" (o perfil da estação) ou um pronto: modelo, alta_potencia, universitario,
        /// sondagem, balao ou nave.
        preset: String,
        /// Cenário pronto: traz o veículo, o lugar, o vento e as falhas dele.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scenario: Option<String>,
        /// Segundos simulados por segundo, até 10 dias; 0 = automática.
        #[serde(default)]
        time_scale: Option<f64>,
        /// Falhas para treinar: ignition, drogue, main, baro, gps, continuity, radio, reset,
        /// engine, second_stage ou burn.
        #[serde(default)]
        fail: Option<Vec<String>>,
    },
    /// Rádio de telemetria ou cabo USB.
    Serial { port: String, baud: u32 },
    /// Escuta por UDP (receptor em rede).
    Udp { listen: String },
    /// Conecta por TCP (servidor de telemetria ou TNC).
    Tcp { address: String },
    /// Reproduz um voo gravado (.bvoo); nenhum comando chega a veículo algum.
    Replay { file: String },
}

impl LinkConfig {
    /// Endereço no formato do `--link` da ponte.
    pub fn url(&self) -> Result<String, String> {
        let clean = |s: &str, what: &str| {
            let s = s.trim();
            if s.is_empty() || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
                Err(format!("{what} inválido: {s:?}"))
            } else {
                Ok(s.to_string())
            }
        };
        Ok(match self {
            LinkConfig::Simulator { .. } => format!("udpin:127.0.0.1:{}", port("BOITATA_SIM_PORT", DEFAULT_SIM_PORT)),
            LinkConfig::Serial { port, baud } => {
                if !(1200..=3_000_000).contains(baud) {
                    return Err(format!("velocidade inválida: {baud}"));
                }
                format!("serial:{}:{baud}", clean(port, "porta serial")?)
            }
            LinkConfig::Udp { listen } => format!("udpin:{}", host_port(&clean(listen, "endereço UDP")?)?),
            LinkConfig::Tcp { address } => format!("tcpout:{}", host_port(&clean(address, "endereço TCP")?)?),
            LinkConfig::Replay { file } => format!("reprodução: {file}"),
        })
    }
}

/// Aceita só um valor da lista: ele vira argumento de linha de comando.
fn one_of(what: &str, list: &[&'static str], v: &str) -> Result<String, String> {
    list.iter().find(|k| **k == v).map(|k| k.to_string()).ok_or_else(|| format!("{what} do simulador: valor inválido {v:?}"))
}
const PRESETS: [&str; 17] = [
    "iniciante", "modelo", "alta_potencia", "dois_estagios", "universitario", "sondagem_leve", "sondagem", "balao", "nave", "observacao", "geo", "lua", "lua_passagem", "marte", "venus", "capsula", "modulo_lunar",
];
const FAILS: [&str; 14] = ["ignition", "drogue", "main", "baro", "gps", "continuity", "radio", "reset", "engine", "second_stage", "burn", "thruster", "sensor", "camera"];
const SCENARIOS: [&str; 26] = [
    "primeiro", "competicao", "vento", "dois_estagios", "sondagem", "sem_piloto", "sem_radio", "reinicio", "nao_acende", "surpresa", "balao", "balao_jato", "cubesat", "observacao", "motor_a_menos", "geo",
    "lua_passagem", "lua", "lua_falha", "marte", "venus", "tripulada", "acoplagem", "acoplagem_falhas", "volta", "pouso_lua",
];

/// Argumentos do veículo simulado. `profile`: arquivo com o perfil da estação ("meu").
fn sim_args(preset: &str, time_scale: Option<f64>, fail: &[String], profile: Option<String>, site: Option<(f64, f64, f64)>) -> Result<Vec<String>, String> {
    let mut args = vec!["--link".into(), format!("udpout:127.0.0.1:{}", port("BOITATA_SIM_PORT", DEFAULT_SIM_PORT))];
    match (preset, profile) {
        ("meu", Some(f)) => args.push(format!("--profile-file={f}")),
        // Estação nova, sem perfil salvo: o mesmo de fábrica da ponte.
        ("meu", None) => args.extend(["--preset".into(), "alta_potencia".into()]),
        _ => args.extend(["--preset".into(), one_of("veículo", &PRESETS, preset)?]),
    }
    if let Some(t) = time_scale {
        if t != 0.0 && !(1.0..=864_000.0).contains(&t) {
            return Err(format!("aceleração do simulador inválida: {t}"));
        }
        args.extend(["--time-scale".into(), t.to_string()]);
    }
    for f in fail {
        args.extend(["--fail".into(), one_of("falha", &FAILS, f)?]);
    }
    if let Some((lat, lon, elev)) = site {
        args.extend([format!("--lat={lat}"), format!("--lon={lon}"), format!("--elev={elev}")]);
    }
    Ok(args)
}

fn scenario_args(id: &str) -> Result<Vec<String>, String> {
    Ok(vec!["--link".into(), format!("udpout:127.0.0.1:{}", port("BOITATA_SIM_PORT", DEFAULT_SIM_PORT)), "--scenario".into(), one_of("cenário", &SCENARIOS, id)?])
}

/// Aceita "host:porta" ou só "porta" (escuta em todas as interfaces).
fn host_port(s: &str) -> Result<String, String> {
    let s = s.trim_start_matches("udp://").trim_start_matches("tcp://");
    if let Ok(p) = s.parse::<u16>() {
        return Ok(format!("0.0.0.0:{p}"));
    }
    let (host, port) = s.rsplit_once(':').ok_or_else(|| format!("use host:porta, por exemplo 0.0.0.0:14650 (recebido {s:?})"))?;
    port.parse::<u16>().map_err(|_| format!("porta inválida em {s:?}"))?;
    if host.is_empty() {
        return Err(format!("host vazio em {s:?}"));
    }
    Ok(format!("{host}:{port}"))
}

#[derive(Serialize, Clone)]
pub struct PortInfo {
    pub name: String,
    pub description: String,
}

#[derive(Serialize, Clone)]
pub struct LinkStatus {
    pub running: bool,
    pub config: Option<LinkConfig>,
    /// Código de saída se a ponte terminou sozinha.
    pub exit_code: Option<i32>,
    pub bridge_url: String,
    pub log: Vec<String>,
}

struct Running {
    config: LinkConfig,
    bridge: Child,
    sim: Option<Child>,
    /// Entradas dos filhos: enquanto abertas, eles vivem (`--exit-with-parent`).
    /// Se este processo morrer de qualquer jeito, o sistema as fecha e os filhos saem.
    _stdin: Vec<ChildStdin>,
}

pub struct Supervisor {
    running: Mutex<Option<Running>>,
    exit_code: Mutex<Option<i32>>,
    log: Arc<Mutex<VecDeque<String>>>,
    token: String,
}

impl Default for Supervisor {
    fn default() -> Self {
        Supervisor { running: Mutex::default(), exit_code: Mutex::default(), log: Arc::default(), token: session_token() }
    }
}

/// Um voo gravado pela ponte, para a lista "Reproduzir voo".
#[derive(Serialize, Clone)]
pub struct FlightLog {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    /// Segundos desde 1970.
    pub modified: u64,
}

impl Supervisor {
    fn push_log(log: &Arc<Mutex<VecDeque<String>>>, line: String) {
        let mut l = log.lock().unwrap();
        l.push_back(line);
        while l.len() > LOG_LINES {
            l.pop_front();
        }
    }

    fn stop(&self) {
        if let Some(mut r) = self.running.lock().unwrap().take() {
            if let Some(mut s) = r.sim.take() {
                let _ = s.kill();
                let _ = s.wait();
            }
            let _ = r.bridge.kill();
            let _ = r.bridge.wait();
            Self::push_log(&self.log, "— conexão encerrada".into());
        }
    }

    fn status(&self) -> LinkStatus {
        let mut guard = self.running.lock().unwrap();
        // A ponte morreu sozinha (porta ocupada, rádio desconectado…)?
        if let Some(r) = guard.as_mut() {
            if let Ok(Some(st)) = r.bridge.try_wait() {
                *self.exit_code.lock().unwrap() = st.code();
                if let Some(mut s) = r.sim.take() {
                    let _ = s.kill();
                    let _ = s.wait();
                }
                *guard = None;
            }
        }
        LinkStatus {
            running: guard.is_some(),
            config: guard.as_ref().map(|r| r.config.clone()),
            exit_code: *self.exit_code.lock().unwrap(),
            bridge_url: format!("ws://{}/?token={}", bridge_ws(), self.token),
            log: self.log.lock().unwrap().iter().cloned().collect(),
        }
    }
}

/// Caminho de um executável empacotado ao lado do app (externalBin do Tauri).
fn sidecar(name: &str) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("pasta do executável desconhecida")?;
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let p = dir.join(&file);
    if p.exists() {
        Ok(p)
    } else {
        Err(format!("{file} não encontrado em {}", dir.display()))
    }
}

/// Lê stdout/stderr de um processo para o log, sem as cores do terminal.
fn capture(log: &Arc<Mutex<VecDeque<String>>>, prefix: &'static str, stream: impl Read + Send + 'static) {
    let log = log.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            Supervisor::push_log(&log, format!("{prefix}{}", strip_ansi(&line)));
        }
    });
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn spawn(path: &PathBuf, args: &[String], envs: &[(&str, &str)]) -> std::io::Result<Child> {
    let mut cmd = Command::new(path);
    cmd.args(args).envs(envs.iter().copied()).arg("--exit-with-parent").env("NO_COLOR", "1").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.spawn()
}

#[tauri::command]
fn serial_ports() -> Vec<PortInfo> {
    let mut ports: Vec<PortInfo> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let description = match p.port_type {
                serialport::SerialPortType::UsbPort(u) => {
                    let name = [u.manufacturer, u.product].into_iter().flatten().collect::<Vec<_>>().join(" ");
                    if name.is_empty() { format!("USB {:04x}:{:04x}", u.vid, u.pid) } else { name }
                }
                serialport::SerialPortType::BluetoothPort => "Bluetooth".into(),
                serialport::SerialPortType::PciPort => "PCI".into(),
                serialport::SerialPortType::Unknown => String::new(),
            };
            PortInfo { name: p.port_name, description }
        })
        .collect();
    // Portas USB (rádios, controladoras) primeiro.
    ports.sort_by_key(|p| (p.description.is_empty(), p.name.clone()));
    ports
}

fn logs_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("logs"))
}

#[tauri::command]
fn list_logs(app: tauri::AppHandle) -> Result<Vec<FlightLog>, String> {
    let dir = logs_dir(&app)?;
    let Ok(rd) = std::fs::read_dir(&dir) else { return Ok(vec![]) };
    let mut out: Vec<FlightLog> = rd
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "bvoo"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some(FlightLog {
                name: e.file_name().to_string_lossy().into_owned(),
                path: e.path().to_string_lossy().into_owned(),
                bytes: m.len(),
                modified: m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs(),
            })
        })
        // Arquivos de 0 a poucos bytes: conexão sem veículo.
        .filter(|l| l.bytes > 1024)
        .collect();
    out.sort_by_key(|l| std::cmp::Reverse(l.modified));
    Ok(out)
}

#[tauri::command]
fn start_link(app: tauri::AppHandle, sup: State<'_, Supervisor>, config: LinkConfig) -> Result<LinkStatus, String> {
    let url = config.url()?;
    sup.stop();
    *sup.exit_code.lock().unwrap() = None;

    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&data).map_err(|e| format!("não foi possível criar {}: {e}", data.display()))?;
    let real = data.join("estacao.json");
    let (mut station, mut flights) = (real.clone(), data.join("voos.json"));
    if matches!(config, LinkConfig::Simulator { .. }) {
        // Treino: trabalha numa cópia. O que se mexe nele não toca na configuração nem no
        // diário dos voos de verdade.
        station = data.join("estacao-simulador.json");
        flights = data.join("voos-simulador.json");
        let _ = std::fs::remove_file(&station);
        if real.is_file() {
            std::fs::copy(&real, &station).map_err(|e| format!("{}: {e}", station.display()))?;
        }
    }

    Supervisor::push_log(&sup.log, format!("— conectando: {url}"));
    // O token vai por variável de ambiente (BOITATA_TOKEN): não aparece na lista de processos.
    let mut bridge_args: Vec<String> = vec![
        "--ws".into(),
        bridge_ws(),
        "--station-file".into(),
        station.to_string_lossy().into_owned(),
        "--flights-file".into(),
        flights.to_string_lossy().into_owned(),
    ];
    if let LinkConfig::Replay { file } = &config {
        let f = PathBuf::from(file);
        if !f.is_file() {
            return Err(format!("arquivo não encontrado: {file}"));
        }
        bridge_args.extend(["--replay".into(), file.clone()]);
    } else {
        bridge_args.extend(["--link".into(), url.clone(), "--log-dir".into(), logs_dir(&app)?.to_string_lossy().into_owned()]);
    }
    let mut bridge = spawn(&sidecar("boitata-bridge")?, &bridge_args, &[("BOITATA_TOKEN", &sup.token)]).map_err(|e| format!("falha ao iniciar a ponte: {e}"))?;
    capture(&sup.log, "", bridge.stdout.take().unwrap());
    capture(&sup.log, "", bridge.stderr.take().unwrap());
    let mut stdin = vec![bridge.stdin.take().unwrap()];

    let sim = if let LinkConfig::Simulator { preset, scenario, time_scale, fail } = &config {
        // O veículo simulado nasce com a chave e no local que a estação já usa.
        let saved: serde_json::Value = std::fs::read(&real).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let s = &saved["site"];
        let site = s["lat"].as_f64().zip(s["lon"].as_f64()).zip(s["elev"].as_f64()).map(|((a, b), c)| (a, b, c));
        let profile = data.join("perfil-simulador.json");
        let mine = saved["profile"].is_object() && std::fs::write(&profile, saved["profile"].to_string()).is_ok();
        let key = saved["key"].as_str().unwrap_or("").to_string();
        let args = match scenario {
            Some(s) => scenario_args(s),
            None => sim_args(preset, *time_scale, fail.as_deref().unwrap_or(&[]), mine.then(|| profile.to_string_lossy().into_owned()), site),
        };
        let args = match args {
            Ok(a) => a,
            Err(e) => {
                let _ = bridge.kill();
                let _ = bridge.wait();
                return Err(e);
            }
        };
        match sidecar("boitata-vehicle").and_then(|p| spawn(&p, &args, &[("BOITATA_KEY", key.as_str())]).map_err(|e| e.to_string())) {
            Ok(mut c) => {
                capture(&sup.log, "[simulador] ", c.stdout.take().unwrap());
                capture(&sup.log, "[simulador] ", c.stderr.take().unwrap());
                stdin.push(c.stdin.take().unwrap());
                Some(c)
            }
            Err(e) => {
                let _ = bridge.kill();
                let _ = bridge.wait();
                return Err(format!("falha ao iniciar o simulador: {e}"));
            }
        }
    } else {
        None
    };

    *sup.running.lock().unwrap() = Some(Running { config, bridge, sim, _stdin: stdin });
    // Dá tempo de a ponte abrir as portas; se morrer logo, a tela mostra o motivo.
    std::thread::sleep(Duration::from_millis(500));
    let st = sup.status();
    if !st.running {
        let tail: Vec<_> = st.log.iter().rev().take(4).rev().cloned().collect();
        return Err(format!("a ponte encerrou ao iniciar:\n{}", tail.join("\n")));
    }
    Ok(st)
}

#[tauri::command]
fn stop_link(sup: State<'_, Supervisor>) -> LinkStatus {
    sup.stop();
    sup.status()
}

#[tauri::command]
fn link_status(sup: State<'_, Supervisor>) -> LinkStatus {
    sup.status()
}

pub fn run() {
    let app = tauri::Builder::default()
        .manage(Supervisor::default())
        .invoke_handler(tauri::generate_handler![serial_ports, start_link, stop_link, link_status, list_logs])
        .build(tauri::generate_context!())
        .expect("falha ao iniciar o aplicativo");
    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            handle.state::<Supervisor>().stop();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_da_ponte() {
        let sim = LinkConfig::Simulator { preset: "modelo".into(), scenario: None, time_scale: None, fail: None };
        assert_eq!(sim.url().unwrap(), "udpin:127.0.0.1:14650");
        assert_eq!(LinkConfig::Serial { port: "/dev/ttyUSB0".into(), baud: 57600 }.url().unwrap(), "serial:/dev/ttyUSB0:57600");
        assert_eq!(LinkConfig::Serial { port: "COM3".into(), baud: 115200 }.url().unwrap(), "serial:COM3:115200");
        assert_eq!(LinkConfig::Udp { listen: "14650".into() }.url().unwrap(), "udpin:0.0.0.0:14650");
        assert_eq!(LinkConfig::Udp { listen: "udp://0.0.0.0:14651".into() }.url().unwrap(), "udpin:0.0.0.0:14651");
        assert_eq!(LinkConfig::Tcp { address: "127.0.0.1:5770".into() }.url().unwrap(), "tcpout:127.0.0.1:5770");
    }

    #[test]
    fn recusa_enderecos_ruins() {
        assert!(LinkConfig::Serial { port: "".into(), baud: 57600 }.url().is_err());
        assert!(LinkConfig::Serial { port: "/dev/tty USB0".into(), baud: 57600 }.url().is_err());
        assert!(LinkConfig::Serial { port: "/dev/ttyUSB0".into(), baud: 7 }.url().is_err());
        assert!(LinkConfig::Udp { listen: "0.0.0.0:99999".into() }.url().is_err());
        assert!(LinkConfig::Tcp { address: "sem-porta".into() }.url().is_err());
        assert!(LinkConfig::Tcp { address: ":5760".into() }.url().is_err());
    }

    #[test]
    fn json_da_interface() {
        let c: LinkConfig = serde_json::from_str(r#"{"kind":"serial","port":"/dev/ttyACM0","baud":921600}"#).unwrap();
        assert_eq!(c, LinkConfig::Serial { port: "/dev/ttyACM0".into(), baud: 921600 });
        let c: LinkConfig = serde_json::from_str(r#"{"kind":"simulator","preset":"balao","time_scale":10,"fail":["gps"]}"#).unwrap();
        assert_eq!(c, LinkConfig::Simulator { preset: "balao".into(), scenario: None, time_scale: Some(10.0), fail: Some(vec!["gps".into()]) });
    }

    #[test]
    fn argumentos_do_simulador() {
        let a = sim_args("nave", Some(5.0), &["gps".into()], None, Some((-2.3, -44.4, 40.0))).unwrap();
        assert_eq!(a[2..], ["--preset", "nave", "--time-scale", "5", "--fail", "gps", "--lat=-2.3", "--lon=-44.4", "--elev=40"]);
        assert_eq!(sim_args("meu", None, &[], Some("/a b/p.json".into()), None).unwrap()[2..], ["--profile-file=/a b/p.json"]);
        assert_eq!(sim_args("meu", None, &[], None, None).unwrap()[2..], ["--preset", "alta_potencia"]);
        assert!(sim_args("nave --link x", None, &[], None, None).is_err());
        assert!(sim_args("modelo", Some(1e6), &[], None, None).is_err() && sim_args("lua", Some(0.0), &[], None, None).is_ok());
        assert_eq!(scenario_args("lua").unwrap()[2..], ["--scenario", "lua"]);
        assert!(scenario_args("lua --link x").is_err());
        assert!(sim_args("modelo", None, &["tudo".into()], None, None).is_err());
    }

    #[test]
    fn token_por_execucao() {
        let a = Supervisor::default();
        let b = Supervisor::default();
        assert_eq!(a.token.len(), 32);
        assert_ne!(a.token, b.token);
        assert!(a.status().bridge_url.ends_with(&format!("/?token={}", a.token)));
        let c: LinkConfig = serde_json::from_str(r#"{"kind":"replay","file":"/tmp/x.bvoo"}"#).unwrap();
        assert_eq!(c, LinkConfig::Replay { file: "/tmp/x.bvoo".into() });
    }

    #[test]
    fn tira_cores() {
        assert_eq!(strip_ansi("\u{1b}[32m INFO\u{1b}[0m ok"), " INFO ok");
    }
}
