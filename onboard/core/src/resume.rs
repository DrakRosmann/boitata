//! Retomada do voo depois de um reinício (queda de tensão, cão de guarda, defeito).
//!
//! A cada passo em voo o computador entrega uma foto do que não se recupera pelos sensores. A placa
//! a guarda numa memória que sobrevive ao reinício. Ao ligar, a foto sozinha não basta: ela pode ser
//! de ontem, e abrir um paraquedas na bancada machuca alguém. Só vale se o veículo estiver mesmo
//! subindo ou descendo, o que o barômetro mostra em meio segundo.

use crate::{
    frame::crc16,
    msg::{Class, State},
};

pub const SIZE: usize = 64;
const MAGIC: [u8; 4] = *b"BTR1";

/// Quanto o relógio de bordo avança pela partida, ms. O tempo real parado não se conhece.
pub const BOOT_MS: u32 = 500;
/// Movimento vertical que prova que está voando, m/s: mais que um elevador, menos que o
/// paraquedas mais lento.
pub const MOVING: f32 = 3.0;
/// Entre as duas leituras que medem essa velocidade, ms.
pub const WINDOW_MS: u32 = 500;
/// Sem movimento por este tempo, a foto é velha, ms.
pub const GIVE_UP_MS: u32 = 3000;
/// Reinícios seguidos depois dos quais uma saída já comandada não é repetida: o próprio pulso
/// pode estar derrubando a tensão.
pub const MAX_REPULSE: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub class: Class,
    pub state: State,
    pub stage: u8,
    pub commanded: [bool; 2],
    pub confirmed: [bool; 2],
    pub resumes: u8,
    pub event_n: u8,
    pub t_ms: u32,
    pub t_liftoff: u32,
    pub t_apogee: Option<u32>,
    /// Referência da rampa: pressão e altitude do GPS.
    pub p0: f32,
    pub gps_alt0: f32,
    pub h: f32,
    pub v: f32,
    pub max_alt: f32,
    pub max_vel: f32,
    pub max_acc: f32,
}

impl Snapshot {
    /// Com zeros no lugar do CRC não valida: memória apagada ou nunca escrita é recusada.
    pub fn encode(&self) -> [u8; SIZE] {
        let mut b = [0u8; SIZE];
        b[..4].copy_from_slice(&MAGIC);
        let bits = |v: [bool; 2]| v[0] as u8 | (v[1] as u8) << 1;
        b[4..11].copy_from_slice(&[self.class as u8, self.state as u8, self.stage, bits(self.commanded) | bits(self.confirmed) << 2, self.resumes, self.event_n, self.t_apogee.is_some() as u8]);
        let words = [
            self.t_ms, self.t_liftoff, self.t_apogee.unwrap_or(0), self.p0.to_bits(), self.gps_alt0.to_bits(), self.h.to_bits(), self.v.to_bits(),
            self.max_alt.to_bits(), self.max_vel.to_bits(), self.max_acc.to_bits(),
        ];
        for (i, w) in words.iter().enumerate() {
            b[12 + i * 4..16 + i * 4].copy_from_slice(&w.to_le_bytes());
        }
        let c = crc16(&b[..SIZE - 2]);
        b[SIZE - 2..].copy_from_slice(&c.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8; SIZE]) -> Option<Snapshot> {
        if b[..4] != MAGIC || crc16(&b[..SIZE - 2]).to_le_bytes() != b[SIZE - 2..] {
            return None;
        }
        let w = |i: usize| u32::from_le_bytes([b[12 + i * 4], b[13 + i * 4], b[14 + i * 4], b[15 + i * 4]]);
        let f = |i: usize| Some(f32::from_bits(w(i))).filter(|v| v.is_finite());
        let bit = |n: u8| b[7] & (1 << n) != 0;
        let state = State::from_u8(b[5]).filter(|s| survives(*s))?;
        Some(Snapshot {
            class: Class::from_u8(b[4])?,
            state,
            stage: b[6],
            commanded: [bit(0), bit(1)],
            confirmed: [bit(2), bit(3)],
            resumes: b[8],
            event_n: b[9],
            t_ms: w(0),
            t_liftoff: w(1),
            t_apogee: (b[10] == 1).then(|| w(2)),
            p0: f(3)?,
            gps_alt0: f(4)?,
            h: f(5)?,
            v: f(6)?,
            max_alt: f(7)?,
            max_vel: f(8)?,
            max_acc: f(9)?,
        })
    }
}

/// Fases em que faz sentido guardar a foto. Armado conta: o reinício pode vir do tranco da
/// decolagem.
pub fn survives(s: State) -> bool {
    matches!(s, State::Armed | State::Boost | State::Coast | State::Ballistic | State::Drogue | State::Main | State::Ascent | State::Descent)
}

/// Das duas cópias gravadas alternadamente, a mais nova que estiver inteira: o reinício pode pegar
/// uma delas no meio da escrita.
pub fn newest(a: &[u8; SIZE], b: &[u8; SIZE]) -> Option<Snapshot> {
    match (Snapshot::decode(a), Snapshot::decode(b)) {
        (Some(x), Some(y)) => Some(if x.t_ms.wrapping_sub(y.t_ms) < u32::MAX / 2 { x } else { y }),
        (x, y) => x.or(y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(t_ms: u32) -> Snapshot {
        Snapshot {
            class: Class::Rocket, state: State::Drogue, stage: 2, commanded: [true, false], confirmed: [true, false], resumes: 1, event_n: 9,
            t_ms, t_liftoff: 5, t_apogee: Some(17), p0: 100_500.0, gps_alt0: 40.0, h: 812.5, v: -18.0, max_alt: 1600.0, max_vel: 190.0, max_acc: 99.0,
        }
    }

    #[test]
    fn ida_e_volta_e_lixo() {
        let s = snap(1000);
        let b = s.encode();
        assert_eq!(Snapshot::decode(&b), Some(s));
        for i in 0..SIZE {
            let mut x = b;
            x[i] ^= 0x10;
            assert_eq!(Snapshot::decode(&x), None, "byte {i}");
        }
        assert_eq!(Snapshot::decode(&[0; SIZE]), None);
        assert_eq!(Snapshot::decode(&[0xFF; SIZE]), None);
        assert_eq!(Snapshot::decode(&Snapshot { state: State::Landed, ..s }.encode()), None);
        assert_eq!(Snapshot::decode(&Snapshot { p0: f32::NAN, ..s }.encode()), None);
    }

    #[test]
    fn fica_com_a_copia_mais_nova_inteira() {
        let (a, b) = (snap(1000).encode(), snap(1010).encode());
        assert_eq!(newest(&a, &b).unwrap().t_ms, 1010);
        assert_eq!(newest(&b, &a).unwrap().t_ms, 1010);
        let mut torn = b;
        torn[20..].fill(0);
        assert_eq!(newest(&a, &torn).unwrap().t_ms, 1000);
        assert_eq!(newest(&[0; SIZE], &torn), None);
    }
}
