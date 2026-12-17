//! Partes comuns da ponte e do veículo simulado.

pub mod adcs;
pub mod ascent;
pub mod astro;
pub mod dock;
pub mod entry;
pub mod geo;
pub mod lander;
pub mod mission;
pub mod motor;
pub mod onboard;
pub mod orbit;
pub mod physics;
pub mod planner;
pub mod profile;
pub mod propulsion;
pub mod scenario;
pub mod score;
pub mod simctl;
pub mod simulator;
pub mod transport;

use std::time::{SystemTime, UNIX_EPOCH};

/// Cabeçalho do arquivo de voo; depois, registros `µs u64, sentido u8, tamanho u16, bytes`.
pub const BVOO_MAGIC: &[u8; 9] = b"BOITATA1\n";

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// Sai quando a entrada padrão fechar: o app desktop segura a outra ponta, então a ponte e
/// o simulador terminam junto com ele mesmo se ele morrer à força.
pub fn exit_when_stdin_closes() {
    std::thread::spawn(|| {
        let mut buf = [0u8; 64];
        while matches!(std::io::Read::read(&mut std::io::stdin(), &mut buf), Ok(n) if n > 0) {}
        std::process::exit(0);
    });
}

/// "2026-10-16_14-03-27" (UTC) a partir de milissegundos Unix.
pub fn file_stamp(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Data civil a partir dos dias desde 1970 (algoritmo de Howard Hinnant).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}_{:02}-{:02}-{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Gerador pseudoaleatório pequeno (xorshift64*): as simulações têm de ser repetíveis.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// 0 ≤ x < 1
    pub fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Normal de média 0 e desvio 1 (Box-Muller).
    pub fn gauss(&mut self) -> f64 {
        let u = 1.0 - self.uniform();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * self.uniform()).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nome_do_arquivo() {
        assert_eq!(file_stamp(0), "1970-01-01_00-00-00");
        assert_eq!(file_stamp(1_792_159_407_000), "2026-10-16_14-03-27");
    }

    #[test]
    fn normal() {
        let mut r = Rng::new(3);
        let v: Vec<f64> = (0..20_000).map(|_| r.gauss()).collect();
        let m = v.iter().sum::<f64>() / v.len() as f64;
        let s = (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        assert!(m.abs() < 0.03 && (s - 1.0).abs() < 0.03, "{m} {s}");
    }
}
