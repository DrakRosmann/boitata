//! Ligação com o rádio: lê e monta quadros, grava o voo, repete gravações e envia telecomandos.

use boitata_bridge::simctl::{pack, SimCommand};
use boitata_bridge::transport::Transport;
use boitata_bridge::{file_stamp, now_ms, BVOO_MAGIC};
use boitata_core::auth::{key_from_phrase, Key};
use boitata_core::frame::{Deframer, Item, Packet};
use boitata_core::msg::{Ack, Cmd, Command, TC_PAD, TC_VEHICLE};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};


pub enum Source {
    Live { url: String, conn: Mutex<Option<Arc<Transport>>> },
    Replay(Player),
}

/// Reprodução de um voo gravado.
pub struct Player {
    pub file: String,
    /// (ms desde o começo, bytes recebidos)
    records: Vec<(u64, Vec<u8>)>,
    start_ms: u64,
    ctl: Mutex<Ctl>,
}

struct Ctl {
    pos_ms: f64,
    speed: f64,
    paused: bool,
    last: Instant,
    /// Próximo registro a entregar.
    next: usize,
    /// Pulou para trás: quem lê tem de esquecer o estado.
    rewound: bool,
}

impl Player {
    pub fn open(path: &Path, speed: f64) -> anyhow::Result<Player> {
        let data = std::fs::read(path)?;
        let mut b = data.strip_prefix(BVOO_MAGIC.as_slice()).ok_or_else(|| anyhow::anyhow!("{} não é uma gravação da Boitatá", path.display()))?;
        let mut records = vec![];
        let mut first = None;
        while b.len() >= 11 {
            let us = u64::from_be_bytes(b[..8].try_into()?);
            let (dir, n) = (b[8], u16::from_be_bytes([b[9], b[10]]) as usize);
            // Gravação cortada no meio (queda de energia): vale até aqui.
            if b.len() < 11 + n {
                break;
            }
            let t0 = *first.get_or_insert(us);
            if dir == 0 {
                records.push((us.saturating_sub(t0) / 1000, b[11..11 + n].to_vec()));
            }
            b = &b[11 + n..];
        }
        anyhow::ensure!(!records.is_empty(), "{} está vazio", path.display());
        Ok(Player {
            file: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            start_ms: first.unwrap_or(0) / 1000,
            records,
            ctl: Mutex::new(Ctl { pos_ms: 0.0, speed: speed.clamp(0.1, 100.0), paused: false, last: Instant::now(), next: 0, rewound: false }),
        })
    }

    pub fn duration_s(&self) -> f64 {
        self.records.last().map_or(0.0, |r| r.0 as f64 / 1000.0)
    }

    pub fn view(&self) -> serde_json::Value {
        let c = self.ctl.lock().unwrap();
        serde_json::json!({"type": "replay", "file": self.file, "t": c.pos_ms / 1000.0, "duration": self.duration_s(), "speed": c.speed, "paused": c.paused, "start_ms": self.start_ms})
    }

    pub fn control(&self, paused: Option<bool>, speed: Option<f64>, seek_s: Option<f64>) {
        let mut c = self.ctl.lock().unwrap();
        if let Some(p) = paused {
            c.paused = p;
        }
        if let Some(s) = speed.filter(|s| s.is_finite()) {
            c.speed = s.clamp(0.1, 100.0);
        }
        if let Some(t) = seek_s.filter(|s| s.is_finite()) {
            let t = t.clamp(0.0, self.duration_s()) * 1000.0;
            if t < c.pos_ms {
                c.next = 0;
                c.rewound = true;
            }
            c.pos_ms = t;
        }
        c.last = Instant::now();
    }

    pub fn paused(&self) -> bool {
        self.ctl.lock().unwrap().paused
    }

    /// Registros que venceram desde a última chamada, e se é preciso recomeçar do zero.
    fn due(&self) -> (Vec<&[u8]>, bool) {
        let mut c = self.ctl.lock().unwrap();
        let now = Instant::now();
        if !c.paused {
            c.pos_ms = (c.pos_ms + now.duration_since(c.last).as_secs_f64() * 1000.0 * c.speed).min(self.duration_s() * 1000.0);
        }
        c.last = now;
        let from = c.next;
        while c.next < self.records.len() && self.records[c.next].0 as f64 <= c.pos_ms {
            c.next += 1;
        }
        let items = self.records[from..c.next].iter().map(|r| r.1.as_slice()).collect();
        (items, std::mem::take(&mut c.rewound))
    }
}

/// O que a leitura entrega ao resto da ponte.
pub enum Input {
    Item(Item),
    /// A reprodução voltou atrás: esquecer tudo.
    Reset,
}

pub struct Link {
    pub source: Source,
    pub log_dir: Option<PathBuf>,
    log: Mutex<Option<(PathBuf, BufWriter<File>)>>,
    log_failed: AtomicBool,
    pub rx_bytes: AtomicU64,
    pub errors: AtomicU64,
    pub up: Mutex<[Uplink; 2]>,
    key: Mutex<Key>,
    pub down: Mutex<Option<String>>,
    sim_n: Mutex<u8>,
}

impl Link {
    pub fn new(source: Source, log_dir: Option<PathBuf>) -> Link {
        Link {
            source,
            log_dir,
            log: Mutex::new(None),
            log_failed: AtomicBool::new(false),
            rx_bytes: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            up: Mutex::new([Uplink::new(TC_VEHICLE), Uplink::new(TC_PAD)]),
            key: Mutex::new([0; 32]),
            down: Mutex::new(None),
            sim_n: Mutex::new(0),
        }
    }

    pub fn set_key(&self, phrase: &str) {
        *self.key.lock().unwrap() = key_from_phrase(phrase);
    }

    pub fn replay(&self) -> Option<&Player> {
        match &self.source {
            Source::Replay(p) => Some(p),
            _ => None,
        }
    }

    /// Só um simulador desta máquina (ou a gravação de um) mexe no relógio da estação.
    pub fn trusts_sim(&self) -> bool {
        match &self.source {
            Source::Replay(_) => true,
            Source::Live { conn, .. } => conn.lock().unwrap().as_ref().is_some_and(|t| t.local()),
        }
    }

    pub fn sim_command(&self, c: &SimCommand) -> Result<(), String> {
        if self.replay().is_some() || !self.trusts_sim() {
            return Err("esse comando é só para o simulador".into());
        }
        for p in pack(c, true, &mut self.sim_n.lock().unwrap()) {
            self.write(&p.to_frame());
        }
        Ok(())
    }

    /// Lê para sempre. Se o rádio for desligado, tenta reabrir a cada segundo.
    pub fn run(&self, mut on: impl FnMut(Input)) {
        let mut d = Deframer::new();
        match &self.source {
            Source::Replay(p) => loop {
                let (items, reset) = p.due();
                if reset {
                    d = Deframer::new();
                    on(Input::Reset);
                }
                for b in items {
                    self.feed(&mut d, b, &mut on);
                }
                std::thread::sleep(Duration::from_millis(20));
            },
            Source::Live { url, conn } => loop {
                let open = conn.lock().unwrap().clone();
                let t = match open {
                    Some(t) => t,
                    None => match Transport::open(url) {
                        Ok(t) => {
                            tracing::info!("rádio em {url}");
                            let t = Arc::new(t);
                            *conn.lock().unwrap() = Some(t.clone());
                            *self.down.lock().unwrap() = None;
                            t
                        }
                        Err(e) => {
                            let msg = format!("{url}: {e}");
                            if self.down.lock().unwrap().replace(msg.clone()).as_ref() != Some(&msg) {
                                tracing::warn!("rádio: {msg}");
                            }
                            std::thread::sleep(Duration::from_secs(1));
                            continue;
                        }
                    },
                };
                let mut buf = [0u8; 2048];
                match t.read(&mut buf) {
                    Ok(0) => {}
                    Ok(n) => {
                        self.record(0, &buf[..n]);
                        self.feed(&mut d, &buf[..n], &mut on);
                    }
                    Err(e) => {
                        tracing::warn!("rádio desconectado: {e}");
                        *self.down.lock().unwrap() = Some(e.to_string());
                        *conn.lock().unwrap() = None;
                    }
                }
            },
        }
    }

    fn feed(&self, d: &mut Deframer, b: &[u8], on: &mut impl FnMut(Input)) {
        self.rx_bytes.fetch_add(b.len() as u64, Ordering::Relaxed);
        for x in b {
            if let Some(i) = d.push(*x) {
                on(Input::Item(i));
            }
        }
        self.errors.store(d.errors as u64, Ordering::Relaxed);
    }

    fn write(&self, data: &[u8]) {
        if let Source::Live { conn, .. } = &self.source {
            let t = conn.lock().unwrap().clone();
            if let Some(t) = t
                && let Err(e) = t.write(data)
            {
                tracing::debug!("envio: {e}");
                return;
            }
            self.record(1, data);
        }
    }

    // ---------- gravação ----------

    fn record(&self, dir: u8, data: &[u8]) {
        let Some(folder) = &self.log_dir else { return };
        if self.log_failed.load(Ordering::Relaxed) {
            return;
        }
        let mut guard = self.log.lock().unwrap();
        // O arquivo nasce com o primeiro byte do veículo, não com os nossos comandos.
        if guard.is_none() && dir == 1 {
            return;
        }
        if guard.is_none() {
            let path = folder.join(format!("{}.bvoo", file_stamp(now_ms())));
            let made = std::fs::create_dir_all(folder).and_then(|_| File::create(&path)).and_then(|f| {
                let mut w = BufWriter::new(f);
                w.write_all(BVOO_MAGIC)?;
                Ok(w)
            });
            match made {
                Ok(w) => {
                    tracing::info!("gravando o voo em {}", path.display());
                    *guard = Some((path, w));
                }
                Err(e) => {
                    tracing::warn!("não foi possível gravar o voo em {}: {e}", folder.display());
                    self.log_failed.store(true, Ordering::Relaxed);
                    return;
                }
            }
        }
        if let Some((_, w)) = guard.as_mut() {
            let _ = w.write_all(&(now_ms() * 1000).to_be_bytes());
            let _ = w.write_all(&[dir]);
            let _ = w.write_all(&(data.len() as u16).to_be_bytes());
            let _ = w.write_all(data);
        }
    }

    pub fn flush_log(&self) {
        if let Some((_, w)) = self.log.lock().unwrap().as_mut() {
            let _ = w.flush();
        }
    }

    pub fn log_file(&self) -> Option<String> {
        self.log.lock().unwrap().as_ref().map(|(p, _)| p.display().to_string())
    }

    // ---------- telecomando ----------

    pub fn set_session(&self, pad: bool, session: u32) {
        self.up.lock().unwrap()[pad as usize].set_session(session);
    }

    /// Põe o comando na fila; a confirmação chega por `on_ack`.
    pub fn command(&self, cmd: Cmd, args: &[u8]) -> Result<(), String> {
        if self.replay().is_some() {
            return Err("reprodução de voo: nenhum comando é enviado".into());
        }
        let pad = cmd as u8 >= Cmd::PadArm as u8;
        let key = *self.key.lock().unwrap();
        let first = self.up.lock().unwrap()[pad as usize].push(cmd, args, &key)?;
        if let Some(f) = first {
            self.write(&f);
        }
        Ok(())
    }

    /// Sinal de vida para a caixa de ignição, que desarma se não ouvir a estação.
    pub fn ping_pad(&self) {
        let key = *self.key.lock().unwrap();
        let f = {
            let mut up = self.up.lock().unwrap();
            if up[1].queue.is_empty() { up[1].push(Cmd::Ping, &[], &key).ok().flatten() } else { None }
        };
        if let Some(f) = f {
            self.write(&f);
        }
    }

    pub fn on_ack(&self, pad: bool, a: &Ack) -> Option<Cmd> {
        let key = *self.key.lock().unwrap();
        let (done, next) = self.up.lock().unwrap()[pad as usize].ack(a, &key);
        if let Some(f) = next {
            self.write(&f);
        }
        done
    }

    /// Repete o que ainda não foi confirmado. Devolve os que desistiram.
    pub fn tick(&self) -> Vec<Cmd> {
        let key = *self.key.lock().unwrap();
        let mut lost = vec![];
        let frames: Vec<_> = self.up.lock().unwrap().iter_mut().flat_map(|u| u.tick(&key, &mut lost)).collect();
        for f in frames {
            self.write(&f);
        }
        lost
    }
}

const RETRY: Duration = Duration::from_millis(400);
const MAX_TRIES: u8 = 8;

struct Pending {
    cmd: Cmd,
    args: Vec<u8>,
    counter: u32,
    tries: u8,
    sent: Instant,
}

/// Telecomandos para um destino, um de cada vez, com repetição até a confirmação.
pub struct Uplink {
    apid: u16,
    session: Option<u32>,
    counter: u32,
    seq: u16,
    queue: VecDeque<Pending>,
}

impl Uplink {
    fn new(apid: u16) -> Self {
        Uplink { apid, session: None, counter: 0, seq: 0, queue: VecDeque::new() }
    }

    fn set_session(&mut self, s: u32) {
        if self.session != Some(s) {
            // Reiniciou: comandos da sessão antiga já não valem.
            self.session = Some(s);
            self.queue.clear();
        }
    }

    fn push(&mut self, cmd: Cmd, args: &[u8], key: &Key) -> Result<Option<Vec<u8>>, String> {
        if self.session.is_none() {
            return Err(if self.apid == TC_PAD { "caixa de ignição sem sinal" } else { "veículo sem sinal" }.into());
        }
        // Desarmar e ignição não esperam a fila: cortam o que estiver pendente.
        if matches!(cmd, Cmd::PadDisarm | Cmd::PadFire | Cmd::Deploy | Cmd::Cutdown) {
            self.queue.clear();
        } else if self.queue.iter().any(|p| p.cmd == cmd && p.args == args) {
            return Ok(None);
        } else if self.queue.len() >= 32 {
            return Err("muitos comandos esperando confirmação".into());
        }
        // Segundos Unix como piso: o contador só cresce, mesmo reiniciando a ponte.
        self.counter = (self.counter + 1).max((now_ms() / 1000) as u32);
        self.queue.push_back(Pending { cmd, args: args.to_vec(), counter: self.counter, tries: 0, sent: Instant::now() });
        Ok(if self.queue.len() == 1 { self.transmit(key) } else { None })
    }

    fn transmit(&mut self, key: &Key) -> Option<Vec<u8>> {
        let (apid, session) = (self.apid, self.session?);
        let p = self.queue.front_mut()?;
        p.tries += 1;
        p.sent = Instant::now();
        self.seq = (self.seq + 1) & 0x3FFF;
        let c = Command { cmd: p.cmd as u8, counter: p.counter, args: p.args.as_slice().try_into().ok()? };
        Packet::new(true, apid, self.seq, &c.encode(key, apid, session)).map(|p| p.to_frame().to_vec())
    }

    fn ack(&mut self, a: &Ack, key: &Key) -> (Option<Cmd>, Option<Vec<u8>>) {
        match self.queue.front() {
            Some(p) if p.counter == a.counter && p.cmd as u8 == a.cmd => {
                let cmd = p.cmd;
                self.queue.pop_front();
                (Some(cmd), self.transmit(key))
            }
            _ => (None, None),
        }
    }

    fn tick(&mut self, key: &Key, lost: &mut Vec<Cmd>) -> Option<Vec<u8>> {
        let p = self.queue.front()?;
        if p.sent.elapsed() < RETRY {
            return None;
        }
        if p.tries >= MAX_TRIES {
            lost.push(p.cmd);
            self.queue.pop_front();
        }
        self.transmit(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const K: Key = [7; 32];

    #[test]
    fn fila_e_confirmacao() {
        let mut u = Uplink::new(TC_VEHICLE);
        assert!(u.push(Cmd::Arm, &[], &K).is_err(), "sem sessão não há como assinar");
        u.set_session(5);
        assert!(u.push(Cmd::Arm, &[], &K).unwrap().is_some());
        assert!(u.push(Cmd::Arm, &[], &K).unwrap().is_none());
        assert!(u.push(Cmd::ParamList, &[], &K).unwrap().is_none());
        assert_eq!(u.queue.len(), 2);
        let c = u.queue[0].counter;
        assert!(u.queue[1].counter > c);
        assert_eq!(u.ack(&Ack { counter: c + 9, cmd: Cmd::Arm as u8, ..Default::default() }, &K).0, None);
        let (done, next) = u.ack(&Ack { counter: c, cmd: Cmd::Arm as u8, ..Default::default() }, &K);
        assert!(done == Some(Cmd::Arm) && next.is_some());
        // Abrir paraquedas passa na frente de tudo.
        u.push(Cmd::Deploy, &[0], &K).unwrap();
        assert_eq!(u.queue.len(), 1);
        u.set_session(6);
        assert!(u.queue.is_empty());
    }

    #[test]
    fn gravacao_cortada_ainda_abre() {
        let dir = std::env::temp_dir().join(format!("boitata-teste-{}", std::process::id()));
        let l = Link::new(Source::Live { url: "x".into(), conn: Mutex::new(None) }, Some(dir.clone()));
        l.record(1, b"antes do veiculo");
        l.record(0, b"abc");
        l.record(1, b"cmd");
        l.record(0, b"def");
        l.flush_log();
        let path = PathBuf::from(l.log_file().unwrap());
        let mut data = std::fs::read(&path).unwrap();
        data.truncate(data.len() - 1);
        std::fs::write(&path, &data).unwrap();
        let p = Player::open(&path, 1.0).unwrap();
        assert_eq!(p.records.iter().map(|r| r.1.as_slice()).collect::<Vec<_>>(), [b"abc"]);
        std::fs::write(&path, b"outra coisa").unwrap();
        assert!(Player::open(&path, 1.0).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
