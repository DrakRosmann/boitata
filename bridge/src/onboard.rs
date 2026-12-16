//! Gravação de bordo: baixa pelo rádio os blocos de um voo e os transforma num `.bvoo` comum.

use boitata_core::frame::{Deframer, Item, Packet};
use boitata_core::log::{open, BLOCK, PART, PARTS};
use boitata_core::msg::{id, LogFlight};
use std::time::{Duration, Instant};

/// Blocos por pedido.
const WINDOW: u16 = 32;
/// Silêncio que faz pedir de novo o que falta.
const QUIET: Duration = Duration::from_millis(1500);
const ALL: u8 = u8::MAX;
const _: () = assert!(PARTS == 8);

pub struct Download {
    pub flight: LogFlight,
    blocks: Vec<[u8; BLOCK]>,
    /// Um bit por pedaço já recebido.
    have: Vec<u8>,
    /// Pedido em aberto: primeiro e um depois do último.
    asked: Option<(u16, u16)>,
    last: Instant,
}

impl Download {
    pub fn new(flight: LogFlight) -> Download {
        Download { flight, blocks: vec![[0xFF; BLOCK]; flight.blocks as usize], have: vec![0; flight.blocks as usize], asked: None, last: Instant::now() }
    }

    /// Pacote `LOG_DATA`: `bloco u16, parte u8, bytes`.
    pub fn on_data(&mut self, b: &[u8]) {
        if b.len() < 3 + PART || b[2] >= PARTS {
            return;
        }
        let Some(i) = u16::from_be_bytes([b[0], b[1]]).checked_sub(self.flight.first).map(usize::from).filter(|i| *i < self.blocks.len()) else { return };
        let at = b[2] as usize * PART;
        self.blocks[i][at..at + PART].copy_from_slice(&b[3..3 + PART]);
        self.have[i] |= 1 << b[2];
        self.last = Instant::now();
    }

    /// Blocos completos e total.
    pub fn progress(&self) -> (usize, usize) {
        (self.have.iter().filter(|h| **h == ALL).count(), self.have.len())
    }
    pub fn done(&self) -> bool {
        self.have.iter().all(|h| *h == ALL)
    }

    /// O que pedir agora (primeiro bloco, quantos); `None` enquanto o pedido anterior rende.
    pub fn next(&mut self) -> Option<(u16, u8)> {
        let missing = |r: std::ops::Range<u16>| r.clone().find(|i| self.have[*i as usize] != ALL);
        if let Some((a, b)) = self.asked
            && missing(a..b).is_some()
            && self.last.elapsed() < QUIET
        {
            return None;
        }
        let n = self.have.len() as u16;
        let a = missing(0..n)?;
        let end = (a + WINDOW).min(n);
        let b = (a..end).rev().find(|i| self.have[*i as usize] != ALL)? + 1;
        self.asked = Some((a, b));
        self.last = Instant::now();
        Some((self.flight.first + a, (b - a) as u8))
    }

    /// Os quadros gravados, na ordem, e quantos blocos vieram estragados.
    pub fn packets(&self) -> (Vec<Packet>, usize) {
        packets(&self.blocks, self.flight.n)
    }
}

pub fn packets(blocks: &[[u8; BLOCK]], flight: u16) -> (Vec<Packet>, usize) {
    let mut d = Deframer::new();
    let (mut out, mut bad) = (vec![], 0);
    for b in blocks {
        match open(b) {
            Some((n, _, data)) if n == flight => out.extend(data.iter().filter_map(|x| d.push(*x)).filter_map(|i| if let Item::Packet(p) = i { Some(p) } else { None })),
            _ => bad += 1,
        }
    }
    (out, bad)
}

/// Relógio de bordo do quadro, ms. Quase toda mensagem começa por ele.
pub fn time_of(p: &Packet) -> Option<u32> {
    matches!(p.apid & 0xFF, id::STATUS | id::NAV | id::EVENT | id::ENV).then(|| p.payload.get(..4).map(|b| u32::from_be_bytes(b.try_into().unwrap()))).flatten()
}

/// Monta o arquivo. `end_ms`: hora Unix, em ms, do último quadro.
pub fn to_bvoo(packets: &[Packet], end_ms: u64) -> Vec<u8> {
    let last = packets.iter().rev().find_map(time_of).unwrap_or(0);
    let mut out = crate::BVOO_MAGIC.to_vec();
    let mut t = packets.iter().find_map(time_of).unwrap_or(0);
    for p in packets {
        // Nunca para trás: um quadro fora de ordem quebraria a reprodução.
        t = time_of(p).unwrap_or(t).max(t);
        let f = p.to_frame();
        out.extend(((end_ms.saturating_sub(last.saturating_sub(t) as u64)) * 1000).to_be_bytes());
        out.push(0);
        out.extend((f.len() as u16).to_be_bytes());
        out.extend_from_slice(&f);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use boitata_core::log::{Medium, Recorder, WORD};
    use boitata_core::msg::{Nav, State, TM_VEHICLE};

    struct Mem(Vec<u8>);
    impl Medium for Mem {
        fn size(&self) -> u32 {
            self.0.len() as u32
        }
        fn read(&mut self, at: u32, b: &mut [u8]) -> bool {
            b.copy_from_slice(&self.0[at as usize..][..b.len()]);
            true
        }
        fn write(&mut self, at: u32, b: &[u8; WORD]) -> bool {
            self.0[at as usize..][..WORD].copy_from_slice(b);
            true
        }
    }

    #[test]
    fn baixa_com_perda_e_monta_o_arquivo() {
        let (mut m, mut r) = (Mem(vec![0xFF; BLOCK * 300]), Recorder::empty());
        r.open(&mut m);
        for i in 0..800u32 {
            r.follow(State::Coast, false, i * 20);
            r.push(&Packet::new(false, TM_VEHICLE | id::NAV, i as u16, &Nav { t_ms: 1000 + i * 20, alt: i as f32, ..Default::default() }.encode()).unwrap());
            (0..4).for_each(|_| r.write(&mut m));
        }
        for i in 800..1300u32 {
            r.follow(State::Landed, false, i * 20);
            r.write(&mut m);
        }
        let mut d = Download::new(r.info().flights[0]);
        let (mut luck, mut asks) = (crate::Rng::new(1), 0);
        while !d.done() {
            d.last -= QUIET;
            let (first, n) = d.next().unwrap();
            asks += 1;
            assert!(asks < 200, "não termina");
            r.request(first, n);
            while let Some(p) = r.serve(&mut m) {
                // Três em cada dez pacotes se perdem.
                if luck.uniform() > 0.3 {
                    d.on_data(&p);
                }
            }
        }
        assert_eq!(d.next(), None);
        let (p, bad) = d.packets();
        assert_eq!((p.len(), bad), (800, 0));
        let f = to_bvoo(&p, 5_000_000);
        assert!(f.starts_with(b"BOITATA1\n"));
        let first = u64::from_be_bytes(f[9..17].try_into().unwrap());
        assert_eq!(first / 1000, 5_000_000 - 799 * 20);
        // Um bloco estragado custa só os quadros dele.
        d.blocks[3][100] ^= 1;
        let (p, bad) = d.packets();
        assert!(bad == 1 && p.len() > 780, "{}", p.len());
    }
}
