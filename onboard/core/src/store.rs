//! Parâmetros guardados na flash do microcontrolador.
//!
//! Cada gravação acrescenta um registro ao setor, sem apagar: apagar leva segundos e gasta a
//! flash. Vale o último registro íntegro, então uma queda de energia no meio da escrita custa só
//! aquela gravação.

use crate::{
    frame::crc16,
    params::{self, Params},
};

/// Múltiplo dos 32 bytes que o STM32H7 grava por vez.
pub const RECORD: usize = 96;
const MAGIC: [u8; 4] = *b"BTP1";
const _: () = assert!(10 + params::COUNT * 4 <= RECORD);

pub fn encode(p: &Params) -> [u8; RECORD] {
    let mut b = [0u8; RECORD];
    b[..4].copy_from_slice(&MAGIC);
    // A quantidade entra no registro: uma versão com outros parâmetros não lê valores trocados.
    b[4..6].copy_from_slice(&(params::COUNT as u16).to_le_bytes());
    for (i, v) in p.0.iter().enumerate() {
        b[6 + i * 4..10 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    let c = crc16(&b[..RECORD - 2]);
    b[RECORD - 2..].copy_from_slice(&c.to_le_bytes());
    b
}

pub fn decode(b: &[u8; RECORD]) -> Option<Params> {
    if b[..4] != MAGIC || b[4..6] != (params::COUNT as u16).to_le_bytes() || crc16(&b[..RECORD - 2]).to_le_bytes() != b[RECORD - 2..] {
        return None;
    }
    let mut p = Params::default();
    for i in 0..params::COUNT {
        let o = 6 + i * 4;
        // Fora da faixa: fica o valor de fábrica.
        p.set(i, f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]));
    }
    Some(p)
}

/// Percorre o setor: (último conjunto válido, posição livre seguinte). Posição igual a `size`
/// (ou perto disso) quer dizer setor cheio.
pub fn scan(size: u32, mut read: impl FnMut(u32, &mut [u8; RECORD]) -> bool) -> (Option<Params>, u32) {
    let (mut last, mut at) = (None, 0);
    let mut b = [0u8; RECORD];
    while at + RECORD as u32 <= size {
        if read(at, &mut b) {
            if b.iter().all(|x| *x == 0xFF) {
                break;
            }
            if let Some(p) = decode(&b) {
                last = Some(p);
            }
        }
        at += RECORD as u32;
    }
    (last, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(flash: &[u8]) -> impl FnMut(u32, &mut [u8; RECORD]) -> bool + '_ {
        |at, b| {
            b.copy_from_slice(&flash[at as usize..at as usize + RECORD]);
            true
        }
    }

    #[test]
    fn vale_o_ultimo_integro() {
        let mut flash = [0xFFu8; RECORD * 4 + 32];
        assert_eq!(scan(flash.len() as u32, read(&flash)), (None, 0));
        let mut p = Params::default();
        for (n, alt) in [300.0, 400.0].into_iter().enumerate() {
            p.set(params::MAIN_ALT, alt);
            flash[n * RECORD..(n + 1) * RECORD].copy_from_slice(&encode(&p));
        }
        assert_eq!(scan(flash.len() as u32, read(&flash)), (Some(p.clone()), 2 * RECORD as u32));
        // A energia caiu no meio do terceiro: vale o segundo, e o próximo vai para depois dele.
        flash[2 * RECORD..2 * RECORD + 32].copy_from_slice(&encode(&Params::default())[..32]);
        assert_eq!(scan(flash.len() as u32, read(&flash)), (Some(p.clone()), 3 * RECORD as u32));
        flash[3 * RECORD..4 * RECORD].copy_from_slice(&encode(&p));
        assert_eq!(scan(flash.len() as u32, read(&flash)), (Some(p), 4 * RECORD as u32));
    }

    #[test]
    fn valor_corrompido_nao_passa() {
        let mut p = Params::default();
        p.0[params::MAIN_ALT] = f32::NAN;
        assert_eq!(decode(&encode(&p)).unwrap().get(params::MAIN_ALT), params::DEFS[params::MAIN_ALT].default);
        let mut b = encode(&p);
        b[20] ^= 4;
        assert_eq!(decode(&b), None);
    }
}
