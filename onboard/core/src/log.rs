//! Gravação a bordo: a trajetória inteira, com ou sem rádio.
//!
//! O que se grava são os mesmos quadros do rádio, só que mais frequentes, guardados em blocos de 512
//! bytes com soma. Quem lê a telemetria lê a gravação, e um bloco estragado não leva os outros.
//!
//! Nada é apagado sozinho: sem espaço, a gravação simplesmente não está pronta, e a estação segura
//! a contagem. Apagar é um comando, no chão.

use crate::{
    fc::{FlightComputer, LogCmd, TxQueue},
    frame::{crc16, Packet},
    msg::{id, LogFlight, LogInfo, State, MAX_LOG_FLIGHTS},
};
use heapless::{Deque, Vec};

pub const BLOCK: usize = 512;
const HEAD: usize = 12;
const DATA: usize = BLOCK - HEAD - 2;
const MAGIC: [u8; 4] = *b"BTL1";
/// Menor escrita: a palavra de flash do STM32H7.
pub const WORD: usize = 32;
/// Pedaço de bloco em cada pacote de leitura.
pub const PART: usize = 64;
pub const PARTS: u8 = (BLOCK / PART) as u8;
/// Blocos livres para a gravação contar como pronta, 128 KB: um voo comum.
pub const MIN_FREE: u32 = 256;
/// Blocos de antes da decolagem guardados na memória.
const PRE: usize = 4;
const QUEUE: usize = PRE + 4;

/// Memória em que um `WORD` apagado é todo 0xFF e só se escreve uma vez.
pub trait Medium {
    /// Tamanho, múltiplo de `BLOCK`.
    fn size(&self) -> u32;
    fn read(&mut self, at: u32, b: &mut [u8]) -> bool;
    fn write(&mut self, at: u32, b: &[u8; WORD]) -> bool;
}

type Block = [u8; BLOCK];

#[derive(Clone, Copy)]
struct Head {
    flight: u16,
    index: u32,
    used: u16,
}

fn head(b: &[u8]) -> Option<Head> {
    (b[..4] == MAGIC).then(|| Head {
        flight: u16::from_le_bytes([b[4], b[5]]),
        index: u32::from_le_bytes([b[6], b[7], b[8], b[9]]),
        used: u16::from_le_bytes([b[10], b[11]]),
    })
}

/// Confere um bloco lido e devolve (voo, posição dentro do voo, bytes de quadros). Um quadro pode
/// começar num bloco e terminar no seguinte.
pub fn open(b: &Block) -> Option<(u16, u32, &[u8])> {
    let h = head(b)?;
    let used = h.used as usize;
    if used > DATA || crc16(&b[..BLOCK - 2]).to_le_bytes() != b[BLOCK - 2..] {
        return None;
    }
    Some((h.flight, h.index, &b[HEAD..HEAD + used]))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    /// Desarmado: nada interessa.
    Idle,
    /// Armado: guarda na memória os últimos segundos.
    Ready,
    Writing,
    /// Pousou: escreve o que falta e fecha, a partir deste instante.
    Closing(u32),
}

pub struct Recorder {
    total: u32,
    /// Próximo bloco livre.
    next: u32,
    flights: Vec<LogFlight, MAX_LOG_FLIGHTS>,
    mode: Mode,
    cur: Block,
    used: usize,
    index: u32,
    queue: Deque<Block, QUEUE>,
    /// Quantos bytes do bloco da frente já foram escritos.
    written: usize,
    failed: bool,
    read: Option<(u32, u32, u8)>,
    /// Quando contar de novo à estação o que há guardado.
    tell: u32,
}

impl Recorder {
    pub const fn empty() -> Recorder {
        Recorder {
            total: 0, next: 0, flights: Vec::new(), mode: Mode::Idle, cur: [0; BLOCK], used: 0, index: 0, queue: Deque::new(), written: 0, failed: false, read: None, tell: 0,
        }
    }

    /// Procura os voos guardados e o fim da parte escrita.
    pub fn open(&mut self, m: &mut impl Medium) {
        *self = Self::empty();
        self.total = (m.size() / BLOCK as u32).min(u16::MAX as u32);
        let mut b = [0u8; WORD];
        for i in 0..self.total {
            // O que não se lê foi escrito pela metade: conta como ocupado.
            let readable = m.read(i * BLOCK as u32, &mut b);
            if readable && b.iter().all(|x| *x == 0xFF) {
                continue;
            }
            self.next = i + 1;
            let Some(h) = head(&b).filter(|_| readable) else { continue };
            match self.flights.last_mut() {
                Some(f) if f.n == h.flight => f.blocks = (i + 1 - f.first as u32) as u16,
                _ => self.add_flight(h.flight, i),
            }
            self.index = h.index + 1;
        }
    }

    fn add_flight(&mut self, n: u16, first: u32) {
        if self.flights.is_full() {
            self.flights.remove(0);
        }
        let _ = self.flights.push(LogFlight { n, first: first as u16, blocks: 1 });
    }

    pub fn free(&self) -> u32 {
        self.total - self.next
    }
    /// Há onde gravar o próximo voo, ou já está gravando este.
    pub fn ok(&self) -> bool {
        !self.failed && (self.active() || self.free() >= MIN_FREE)
    }
    pub fn active(&self) -> bool {
        matches!(self.mode, Mode::Writing | Mode::Closing(_))
    }
    pub fn info(&self) -> LogInfo {
        LogInfo { total: self.total as u16, used: self.next as u16, active: self.active(), flights: self.flights.clone() }
    }

    /// Um quadro do diário de bordo.
    pub fn push(&mut self, p: &Packet) {
        if self.mode == Mode::Idle {
            return;
        }
        for b in &p.to_frame() {
            if self.used == DATA {
                self.seal();
            }
            self.cur[HEAD + self.used] = *b;
            self.used += 1;
        }
    }

    /// Fecha o bloco atual e o põe na fila de escrita.
    fn seal(&mut self) {
        if self.used == 0 {
            return;
        }
        let used = self.used;
        self.cur[HEAD + used..].fill(0);
        self.cur[10..12].copy_from_slice(&(used as u16).to_le_bytes());
        // Na rampa só interessam os últimos; em voo, a fila cheia perde o mais novo.
        if self.mode == Mode::Ready && self.queue.len() >= PRE {
            self.queue.pop_front();
        }
        let _ = self.queue.push_back(self.cur);
        self.used = 0;
    }

    /// Acompanha a fase do voo; chamar antes de guardar os quadros do passo. `resumed`: este voo já vinha sendo gravado antes do reinício.
    pub fn follow(&mut self, state: State, resumed: bool, t_ms: u32) {
        let flying = matches!(state, State::Boost | State::Coast | State::Ballistic | State::Drogue | State::Main | State::Ascent | State::Descent);
        match self.mode {
            Mode::Idle | Mode::Ready if flying => {
                let n = self.flights.last().map_or(0, |f| f.n);
                if resumed && n != 0 {
                    // O quadro cortado pelo reinício termina aqui e não leva o próximo junto.
                    self.cur[HEAD] = 0;
                    self.used = 1;
                } else {
                    self.index = 0;
                    self.add_flight(n.wrapping_add(1).max(1), self.next);
                    if let Some(f) = self.flights.last_mut() {
                        f.blocks = 0;
                    }
                }
                self.mode = Mode::Writing;
            }
            Mode::Idle if state == State::Armed => self.mode = Mode::Ready,
            Mode::Ready if matches!(state, State::Ground | State::Boot) => {
                self.queue.clear();
                (self.used, self.mode) = (0, Mode::Idle);
            }
            Mode::Writing if !flying => self.mode = Mode::Closing(t_ms),
            // Mais 3 s depois do pouso, para o evento e a posição final.
            Mode::Closing(t0) if t_ms.wrapping_sub(t0) > 3000 => {
                self.seal();
                if self.queue.is_empty() {
                    self.mode = Mode::Idle;
                }
            }
            _ => {}
        }
    }

    /// Escreve no máximo uma palavra: cada uma segura o processador por uns 0,2 ms.
    pub fn write(&mut self, m: &mut impl Medium) {
        if !self.active() || self.next >= self.total {
            if self.active() {
                self.failed = true;
                self.queue.clear();
            }
            return;
        }
        if self.written == 0 {
            let (index, flight) = (self.index, self.flights.last().map_or(0, |f| f.n));
            let Some(b) = self.queue.front_mut() else { return };
            b[..4].copy_from_slice(&MAGIC);
            b[4..6].copy_from_slice(&flight.to_le_bytes());
            b[6..10].copy_from_slice(&index.to_le_bytes());
            let c = crc16(&b[..BLOCK - 2]);
            b[BLOCK - 2..].copy_from_slice(&c.to_le_bytes());
        }
        let Some(b) = self.queue.front() else { return };
        let word: [u8; WORD] = b[self.written..self.written + WORD].try_into().unwrap();
        // Uma palavra que falha estraga o bloco, e a soma acusa; a gravação segue.
        let _ = m.write(self.next * BLOCK as u32 + self.written as u32, &word);
        self.written += WORD;
        if self.written == BLOCK {
            self.written = 0;
            self.queue.pop_front();
            self.next += 1;
            self.index += 1;
            if let Some(f) = self.flights.last_mut() {
                f.blocks = (self.next - f.first as u32) as u16;
            }
        }
    }

    /// Depois de cada passo do computador de voo: guarda o diário, responde aos pedidos da estação.
    /// `true` quando ela mandou apagar; quem cuida da memória apaga e chama `open` de novo.
    pub fn step(&mut self, fc: &mut FlightComputer, tx: &mut TxQueue, m: &mut impl Medium) -> bool {
        let t = fc.now();
        self.follow(fc.state, fc.resumes > 0, t);
        while let Some(p) = fc.journal.pop_front() {
            self.push(&p);
        }
        let mut erase = false;
        match fc.log_cmd.take() {
            Some(LogCmd::Read { first, count }) => self.request(first, count),
            Some(LogCmd::Erase) if !self.active() => (erase, self.tell) = (true, t),
            _ => {}
        }
        // Os pedaços só saem com a fila quase vazia: a telemetria passa na frente.
        for _ in 0..4 {
            if tx.len() >= 8 {
                break;
            }
            let Some(p) = self.serve(m) else { break };
            fc.send(tx, id::LOG_DATA, &p);
        }
        if matches!(fc.state, State::Ground | State::Landed) && !self.active() && (t >= self.tell || self.tell > t + 5000) {
            self.tell = t + 5000;
            fc.send(tx, id::LOG_INFO, &self.info().encode());
        }
        erase
    }

    // ---------- leitura pelo rádio ----------

    /// Atende ao `LogRead`.
    pub fn request(&mut self, first: u16, count: u8) {
        let first = first as u32;
        let end = (first + count as u32).min(self.next);
        self.read = (first < end).then_some((first, end, 0));
    }

    /// Próximo pedaço pedido: `bloco u16, parte u8, bytes`.
    pub fn serve(&mut self, m: &mut impl Medium) -> Option<Vec<u8, { PART + 3 }>> {
        let (block, end, part) = self.read?;
        let mut b = [0u8; PART];
        // Trecho ilegível vai como 0xFF, e a soma do bloco acusa do outro lado.
        if !m.read(block * BLOCK as u32 + part as u32 * PART as u32, &mut b) {
            b.fill(0xFF);
        }
        let mut out = Vec::new();
        let _ = out.extend_from_slice(&(block as u16).to_be_bytes());
        let _ = out.push(part);
        let _ = out.extend_from_slice(&b);
        self.read = if part + 1 < PARTS { Some((block, end, part + 1)) } else { Some((block + 1, end, 0)).filter(|r| r.0 < end) };
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{Deframer, Item};
    use std::{boxed::Box, vec::Vec as StdVec};

    const N: usize = BLOCK * 400;

    /// Memória RAM com as regras da flash.
    struct Ram<const N: usize>([u8; N]);

    impl<const N: usize> Medium for Ram<N> {
        fn size(&self) -> u32 {
            N as u32
        }
        fn read(&mut self, at: u32, b: &mut [u8]) -> bool {
            let at = at as usize;
            self.0.get(at..at + b.len()).map(|s| b.copy_from_slice(s)).is_some()
        }
        fn write(&mut self, at: u32, b: &[u8; WORD]) -> bool {
            let at = at as usize;
            match self.0.get_mut(at..at + WORD) {
                // Como na flash: escrever de novo sem apagar não é permitido.
                Some(s) if s.iter().all(|x| *x == 0xFF) => {
                    s.copy_from_slice(b);
                    true
                }
                _ => false,
            }
        }
    }

    fn ram() -> Box<Ram<N>> {
        Box::new(Ram([0xFF; N]))
    }
    fn packet(i: u16) -> Packet {
        Packet::new(false, 0x102, i, &[i as u8; 55]).unwrap()
    }
    /// Um voo de `n` quadros, com a rampa antes.
    fn fly(r: &mut Recorder, m: &mut Ram<N>, from: u16, n: u16, resumed: bool) {
        for i in 0..n {
            r.follow(State::Coast, resumed, i as u32 * 20);
            r.push(&packet(from + i));
            for _ in 0..4 {
                r.write(m);
            }
        }
    }
    fn land(r: &mut Recorder, m: &mut Ram<N>) {
        for t in 0..400 {
            r.follow(State::Landed, false, t * 10);
            r.write(m);
        }
        for t in 400..600 {
            r.follow(State::Landed, false, t * 10);
            r.write(m);
        }
        assert!(!r.active());
    }
    /// Lê um voo como a estação: pede, junta os pedaços e monta os quadros.
    fn seqs(r: &mut Recorder, m: &mut Ram<N>, f: LogFlight) -> StdVec<u16> {
        let mut raw = std::vec![0u8; f.blocks as usize * BLOCK];
        for b in (0..f.blocks).step_by(8) {
            r.request(f.first + b, 8.min(f.blocks - b) as u8);
            while let Some(p) = r.serve(m) {
                let at = (u16::from_be_bytes([p[0], p[1]]) - f.first) as usize * BLOCK + p[2] as usize * PART;
                raw[at..at + PART].copy_from_slice(&p[3..]);
            }
        }
        let mut d = Deframer::new();
        let mut out = std::vec![];
        for (i, b) in raw.chunks_exact(BLOCK).enumerate() {
            let Some((n, index, data)) = super::open(b.try_into().unwrap()) else { continue };
            assert_eq!((n, index as usize), (f.n, i));
            out.extend(data.iter().filter_map(|x| d.push(*x)).filter_map(|i| if let Item::Packet(p) = i { Some(p.seq) } else { None }));
        }
        out
    }

    #[test]
    fn grava_o_voo_com_os_segundos_da_rampa() {
        let (mut m, mut r) = (ram(), Recorder::empty());
        r.open(&mut *m);
        assert!(r.ok() && r.flights.is_empty());
        // Desarmado, nada; armado, só o fim fica.
        r.push(&packet(1));
        r.follow(State::Armed, false, 0);
        for i in 100..300 {
            r.push(&packet(i));
            r.write(&mut *m);
        }
        assert!(m.0.iter().all(|x| *x == 0xFF), "escreveu antes de decolar");
        fly(&mut r, &mut m, 300, 200, false);
        land(&mut r, &mut m);
        let f = r.flights[0];
        let got = seqs(&mut r, &mut m, f);
        assert!(got[0] > 250 && got[0] < 290, "começa em {}", got[0]);
        assert_eq!(*got.last().unwrap(), 499);
        assert!(got.windows(2).all(|w| w[1] == w[0] + 1), "faltou quadro");
        // Ligar de novo acha o voo, e o seguinte entra depois dele.
        let info = r.info();
        r.open(&mut *m);
        assert_eq!(r.info(), info);
        r.follow(State::Armed, false, 0);
        fly(&mut r, &mut m, 1000, 100, false);
        land(&mut r, &mut m);
        assert_eq!(r.flights.iter().map(|f| f.n).collect::<StdVec<_>>(), [1, 2]);
        assert_eq!(r.flights[1].first, r.flights[0].blocks);
        let g = r.flights[1];
        assert_eq!(*seqs(&mut r, &mut m, g).last().unwrap(), 1099);
        assert_eq!(seqs(&mut r, &mut m, f), got);
    }

    #[test]
    fn reinicio_no_meio_continua_o_mesmo_voo() {
        let (mut m, mut r) = (ram(), Recorder::empty());
        r.open(&mut *m);
        fly(&mut r, &mut m, 0, 200, false);
        // Caiu com um bloco pela metade.
        m.0[r.next as usize * BLOCK..][..WORD].copy_from_slice(&[0x55; WORD]);
        r.open(&mut *m);
        fly(&mut r, &mut m, 500, 200, true);
        land(&mut r, &mut m);
        assert_eq!(r.flights.len(), 1);
        let f = r.flights[0];
        let mut raw = std::vec![];
        for i in 0..f.blocks as usize {
            if let Some((n, _, d)) = super::open(m.0[i * BLOCK..][..BLOCK].try_into().unwrap()) {
                assert_eq!(n, 1);
                raw.extend_from_slice(d);
            }
        }
        let mut d = Deframer::new();
        let got: StdVec<u16> = raw.iter().filter_map(|x| d.push(*x)).filter_map(|i| if let Item::Packet(p) = i { Some(p.seq) } else { None }).collect();
        assert!(got[0] == 0 && *got.last().unwrap() == 699 && got.contains(&500), "{got:?}");
    }

    #[test]
    fn sem_espaco_nao_esta_pronto_e_nao_apaga() {
        let (mut m, mut r) = (ram(), Recorder::empty());
        r.open(&mut *m);
        fly(&mut r, &mut m, 0, 1500, false);
        land(&mut r, &mut m);
        assert!(r.free() < MIN_FREE && !r.ok());
        let before = m.0;
        // Vai assim mesmo até acabar: o que já estava guardado não muda.
        let used = r.next as usize * BLOCK;
        fly(&mut r, &mut m, 5000, 6000, false);
        assert!(!r.ok() && r.free() == 0);
        assert_eq!(m.0[..used], before[..used]);
    }
}
