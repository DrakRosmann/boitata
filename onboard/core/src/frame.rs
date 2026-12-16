//! Enquadramento no rádio: pacote espacial CCSDS (cabeçalho primário de 6 bytes) com
//! CRC-16 no fim, codificado em COBS e terminado por 0x00.
//!
//! O COBS garante que 0x00 só aparece no fim do quadro: depois de um erro ou de ligar o
//! rádio no meio de uma transmissão, o receptor se acerta no próximo zero. O mesmo fluxo
//! aceita frases NMEA em texto puro, de rastreadores GPS simples.

use heapless::Vec;

/// Maior carga útil de um pacote.
pub const MAX_PAYLOAD: usize = 128;
/// Cabeçalho + carga + CRC.
pub const MAX_PACKET: usize = 6 + MAX_PAYLOAD + 2;
/// Com o COBS (1 byte a cada 254) e o zero final.
pub const MAX_FRAME: usize = MAX_PACKET + 2;

pub type Frame = Vec<u8, MAX_FRAME>;

#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    /// Telecomando (solo → veículo) em vez de telemetria.
    pub tc: bool,
    pub apid: u16,
    /// Contagem de sequência (14 bits): mostra quantos pacotes se perderam.
    pub seq: u16,
    pub payload: Vec<u8, MAX_PAYLOAD>,
}

/// CRC-16/CCITT-FALSE, o do controle de erro dos pacotes CCSDS.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for b in data {
        crc ^= (*b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

impl Packet {
    pub fn new(tc: bool, apid: u16, seq: u16, payload: &[u8]) -> Option<Packet> {
        if payload.is_empty() || apid > 0x7FF {
            return None;
        }
        Some(Packet { tc, apid, seq: seq & 0x3FFF, payload: Vec::from_slice(payload).ok()? })
    }

    /// Bytes do pacote (sem COBS), com o CRC.
    pub fn to_bytes(&self) -> Vec<u8, MAX_PACKET> {
        let mut v = Vec::new();
        let id = ((self.tc as u16) << 12) | (1 << 11) | (self.apid & 0x7FF);
        let seq = 0xC000 | (self.seq & 0x3FFF);
        // O CCSDS conta o campo de dados (carga + CRC) menos 1.
        let len = (self.payload.len() + 2 - 1) as u16;
        for w in [id, seq, len] {
            let _ = v.extend_from_slice(&w.to_be_bytes());
        }
        let _ = v.extend_from_slice(&self.payload);
        let crc = crc16(&v);
        let _ = v.extend_from_slice(&crc.to_be_bytes());
        v
    }

    pub fn from_bytes(b: &[u8]) -> Option<Packet> {
        if b.len() < 9 || b.len() > MAX_PACKET {
            return None;
        }
        let (body, crc) = b.split_at(b.len() - 2);
        if crc16(body) != u16::from_be_bytes([crc[0], crc[1]]) {
            return None;
        }
        let w = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
        let (id, seq, len) = (w(0), w(2), w(4));
        if id >> 13 != 0 || len as usize + 1 != b.len() - 6 {
            return None;
        }
        Some(Packet { tc: id & 0x1000 != 0, apid: id & 0x7FF, seq: seq & 0x3FFF, payload: Vec::from_slice(&body[6..]).ok()? })
    }

    /// Quadro pronto para o rádio: COBS + 0x00.
    pub fn to_frame(&self) -> Frame {
        let mut out = Frame::new();
        cobs_encode(&self.to_bytes(), &mut out);
        let _ = out.push(0);
        out
    }
}

/// Só serve para entradas de até 253 bytes, que é o caso (`MAX_PACKET`).
fn cobs_encode(data: &[u8], out: &mut Frame) {
    let mut code_at = out.len();
    let _ = out.push(0);
    let mut code = 1u8;
    for b in data {
        if *b == 0 {
            out[code_at] = code;
            code_at = out.len();
            let _ = out.push(0);
            code = 1;
        } else {
            let _ = out.push(*b);
            code += 1;
        }
    }
    out[code_at] = code;
}

fn cobs_decode(data: &[u8]) -> Option<Vec<u8, MAX_FRAME>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let code = data[i] as usize;
        if code == 0 || i + code > data.len() {
            return None;
        }
        out.extend_from_slice(&data[i + 1..i + code]).ok()?;
        i += code;
        if i < data.len() && code < 0xFF {
            out.push(0).ok()?;
        }
    }
    Some(out)
}

/// O que sai do fluxo de bytes do rádio.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Packet(Packet),
    /// Frase NMEA conferida, sem o `$` e sem o `*XX`.
    Nmea(Vec<u8, 100>),
}

/// Monta quadros a partir de bytes soltos (serial, TCP ou datagramas).
pub struct Deframer {
    buf: Vec<u8, MAX_FRAME>,
    overflow: bool,
    /// Quadros descartados (CRC, COBS ou tamanho).
    pub errors: u32,
}

impl Default for Deframer {
    fn default() -> Self {
        Self::new()
    }
}

impl Deframer {
    pub const fn new() -> Self {
        Deframer { buf: Vec::new(), overflow: false, errors: 0 }
    }

    pub fn push(&mut self, b: u8) -> Option<Item> {
        if b == 0 {
            let got = if self.overflow { None } else { cobs_decode(&self.buf).and_then(|d| Packet::from_bytes(&d)) };
            if got.is_none() && !self.buf.is_empty() {
                self.errors = self.errors.wrapping_add(1);
            }
            self.buf.clear();
            self.overflow = false;
            return got.map(Item::Packet);
        }
        if b == b'\n'
            && let Some(s) = nmea_tail(&self.buf)
        {
            self.buf.clear();
            self.overflow = false;
            return Some(Item::Nmea(s));
        }
        if self.buf.is_full() {
            // Lixo longo sem terminador: guarda só o que chega agora (pode ser NMEA).
            self.buf.clear();
            self.overflow = true;
        }
        let _ = self.buf.push(b);
        None
    }
}

/// Procura `$....*XX` no fim do buffer e confere a soma.
fn nmea_tail(buf: &[u8]) -> Option<Vec<u8, 100>> {
    let end = if buf.last() == Some(&b'\r') { buf.len() - 1 } else { buf.len() };
    let b = &buf[..end];
    let start = b.iter().rposition(|c| *c == b'$')?;
    let s = &b[start + 1..];
    if s.len() < 6 || s[s.len() - 3] != b'*' {
        return None;
    }
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let want = hex(s[s.len() - 2])? << 4 | hex(s[s.len() - 1])?;
    let body = &s[..s.len() - 3];
    if body.iter().fold(0, |a, c| a ^ c) != want {
        return None;
    }
    Vec::from_slice(body).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(d: &mut Deframer, bytes: &[u8]) -> std::vec::Vec<Item> {
        bytes.iter().filter_map(|b| d.push(*b)).collect()
    }

    #[test]
    fn ida_e_volta() {
        for n in 1..=MAX_PAYLOAD {
            let payload: std::vec::Vec<u8> = (0..n).map(|i| (i % 5) as u8).collect();
            let p = Packet::new(n % 2 == 0, 0x101, n as u16, &payload).unwrap();
            let f = p.to_frame();
            assert!(!f[..f.len() - 1].contains(&0));
            assert_eq!(feed(&mut Deframer::new(), &f), vec![Item::Packet(p)]);
        }
    }

    #[test]
    fn crc_conhecido() {
        assert_eq!(crc16(b"123456789"), 0x29B1);
    }

    #[test]
    fn recupera_depois_de_lixo() {
        let p = Packet::new(false, 0x102, 7, &[1, 0, 2, 0, 0, 3]).unwrap();
        let f = p.to_frame();
        let mut d = Deframer::new();
        // Começa no meio de um quadro e depois vem um com um bit trocado.
        assert!(feed(&mut d, &f[4..]).is_empty());
        let mut bad = f.clone();
        bad[5] ^= 0x10;
        assert!(feed(&mut d, &bad).is_empty());
        assert_eq!(d.errors, 2);
        assert_eq!(feed(&mut d, &f), vec![Item::Packet(p.clone())]);
        // Lixo longo sem zero nenhum não trava.
        assert!(feed(&mut d, &[0x55; 1000]).is_empty());
        assert!(feed(&mut d, &[0]).is_empty());
        assert_eq!(feed(&mut d, &f), vec![Item::Packet(p)]);
    }

    #[test]
    fn nmea_no_mesmo_fluxo() {
        let s = b"$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47\r\n";
        let p = Packet::new(false, 0x101, 1, &[9, 9]).unwrap();
        let mut d = Deframer::new();
        let mut all = s.to_vec();
        all.extend_from_slice(&p.to_frame());
        let got = feed(&mut d, &all);
        assert_eq!(got.len(), 2);
        assert!(matches!(&got[0], Item::Nmea(n) if n.starts_with(b"GPGGA,123519")));
        assert_eq!(got[1], Item::Packet(p));
        let mut bad = s.to_vec();
        bad[10] = b'9';
        assert!(feed(&mut Deframer::new(), &bad).is_empty());
    }
}
