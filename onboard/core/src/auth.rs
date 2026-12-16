//! Telecomandos assinados: HMAC-SHA256 truncado em 8 bytes e contador contra repetição.
//!
//! Rádio amador e banda ISM não permitem cifrar, mas permitem assinar: qualquer um ouve o
//! comando, só quem tem a chave consegue mandar um que o veículo aceite.

use hmac::{Hmac, Mac};
use sha2::Sha256;

pub const MAC_LEN: usize = 8;
pub type Key = [u8; 32];
/// Chave de fábrica: assina, mas é pública. A estação avisa enquanto ela estiver em uso.
pub const DEFAULT_KEY: Key = [0; 32];

/// Assina `apid || sessão || dados`: um comando da caixa de ignição não vale no veículo, e um
/// gravado antes de o computador reiniciar não vale depois (a sessão é sorteada no boot).
pub fn sign(key: &Key, apid: u16, session: u32, data: &[u8]) -> [u8; MAC_LEN] {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC aceita qualquer tamanho de chave");
    m.update(&apid.to_be_bytes());
    m.update(&session.to_be_bytes());
    m.update(data);
    let full = m.finalize().into_bytes();
    let mut out = [0; MAC_LEN];
    out.copy_from_slice(&full[..MAC_LEN]);
    out
}

/// Comparação em tempo constante.
pub fn verify(key: &Key, apid: u16, session: u32, data: &[u8], mac: &[u8]) -> bool {
    let want = sign(key, apid, session, data);
    mac.len() == MAC_LEN && want.iter().zip(mac).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
}

/// Deriva a chave de uma frase secreta (a mesma no veículo e na estação).
pub fn key_from_phrase(phrase: &str) -> Key {
    if phrase.is_empty() {
        return DEFAULT_KEY;
    }
    use sha2::Digest;
    let mut k = Sha256::digest(phrase.as_bytes());
    // Algumas rodadas encarecem adivinhar frases curtas sem pesar no microcontrolador.
    for _ in 0..1000 {
        k = Sha256::digest(k);
    }
    k.into()
}

/// Receptor de comandos: confere a assinatura e recusa repetição.
#[derive(Clone)]
pub struct Guard {
    pub key: Key,
    /// Sorteada a cada boot e anunciada na telemetria.
    pub session: u32,
    pub last: u32,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Verdict {
    /// Comando novo e autêntico.
    Fresh,
    /// O mesmo de antes (a confirmação se perdeu): confirmar de novo, sem executar.
    Repeat,
    Rejected,
}

impl Guard {
    pub const fn new(key: Key, session: u32) -> Self {
        Guard { key, session, last: 0 }
    }
    pub fn check(&mut self, apid: u16, counter: u32, signed: &[u8], mac: &[u8]) -> Verdict {
        if !verify(&self.key, apid, self.session, signed, mac) || counter < self.last {
            return Verdict::Rejected;
        }
        if counter == self.last {
            return Verdict::Repeat;
        }
        self.last = counter;
        Verdict::Fresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assinatura() {
        let k = key_from_phrase("alcântara");
        let mac = sign(&k, 0x10, 5, b"abc");
        assert!(verify(&k, 0x10, 5, b"abc", &mac));
        assert!(!verify(&k, 0x20, 5, b"abc", &mac));
        assert!(!verify(&k, 0x10, 5, b"abd", &mac));
        assert!(!verify(&DEFAULT_KEY, 0x10, 5, b"abc", &mac));
        assert!(!verify(&k, 0x10, 5, b"abc", &mac[..7]));
        assert!(!verify(&k, 0x10, 6, b"abc", &mac), "sessão de outro boot");
    }

    #[test]
    fn repeticao() {
        let k = key_from_phrase("x");
        let mut g = Guard::new(k, 9);
        let m = sign(&k, 1, 9, b"a");
        assert_eq!(g.check(1, 10, b"a", &m), Verdict::Fresh);
        assert_eq!(g.check(1, 10, b"a", &m), Verdict::Repeat);
        assert_eq!(g.check(1, 9, b"a", &m), Verdict::Rejected);
        assert_eq!(g.check(1, 11, b"b", &m), Verdict::Rejected);
        assert_eq!(g.last, 10);
    }
}
