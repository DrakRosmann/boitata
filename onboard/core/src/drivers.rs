//! Contas dos sensores da placa, sem tocar em pino nenhum: assim dá para testá-las no computador.
//! Quem fala com o barramento é o `onboard/firmware`.

use crate::G0;
use heapless::Vec;

/// IMU ICM-42688-P por SPI: ±16 g, ±2000 °/s, 1 kHz.
pub mod icm42688 {
    use super::G0;

    pub const WHO_AM_I: u8 = 0x75;
    pub const ID: u8 = 0x47;
    /// Temperatura, acelerômetro e giroscópio, em sequência (14 bytes).
    pub const DATA: u8 = 0x1D;
    pub const RESET: (u8, u8) = (0x11, 0x01);
    /// Escritas depois do reset: escalas, 1 kHz e, por último, liga os sensores.
    pub const SETUP: [(u8, u8); 3] = [(0x4F, 0x06), (0x50, 0x06), (0x4E, 0x0F)];

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Sample {
        /// m/s²
        pub acc: [f32; 3],
        /// rad/s
        pub gyro: [f32; 3],
        pub temp_c: f32,
    }

    /// `None` enquanto o sensor ainda não mediu (ele devolve -32768).
    pub fn decode(b: &[u8; 14]) -> Option<Sample> {
        let w = |i: usize| i16::from_be_bytes([b[i], b[i + 1]]);
        if (1..7).all(|i| w(i * 2) == i16::MIN) || b.iter().all(|x| *x == 0) || b.iter().all(|x| *x == 0xFF) {
            return None;
        }
        let a = |i| w(i) as f32 / 2048.0 * G0;
        let g = |i| (w(i) as f32 / 16.4).to_radians();
        Some(Sample { acc: [a(2), a(4), a(6)], gyro: [g(8), g(10), g(12)], temp_c: w(0) as f32 / 132.48 + 25.0 })
    }
}

/// Barômetro DPS310 por I2C: pressão a 64 Hz (média de 4) e temperatura a 4 Hz.
pub mod dps310 {
    pub const ADDR: u8 = 0x76;
    pub const ID_REG: u8 = 0x0D;
    pub const ID: u8 = 0x10;
    pub const DATA: u8 = 0x00;
    pub const COEF: u8 = 0x10;
    pub const COEF_SRC: u8 = 0x28;
    pub const MEAS: u8 = 0x08;
    /// Em MEAS: sensor iniciado e coeficientes prontos.
    pub const READY: u8 = 0xC0;
    pub const RESET: (u8, u8) = (0x0C, 0x09);
    /// Sequência do fabricante para os chips que saem com a temperatura errada.
    pub const TEMP_FIX: [(u8, u8); 5] = [(0x0E, 0xA5), (0x0F, 0x96), (0x62, 0x02), (0x0E, 0x00), (0x0F, 0x00)];

    /// Configuração; `src` é o conteúdo de COEF_SRC (qual termômetro calibrou o sensor).
    pub fn setup(src: u8) -> [(u8, u8); 4] {
        [(0x06, 0x62), (0x07, 0x20 | (src & 0x80)), (0x09, 0x00), (MEAS, 0x07)]
    }

    const K_P: f32 = 3_670_016.0; // média de 4
    const K_T: f32 = 524_288.0; // uma leitura

    fn sext(v: u32, bits: u32) -> i32 {
        ((v << (32 - bits)) as i32) >> (32 - bits)
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Calib {
        pub c0: i32,
        pub c1: i32,
        pub c00: i32,
        pub c10: i32,
        pub c01: i32,
        pub c11: i32,
        pub c20: i32,
        pub c21: i32,
        pub c30: i32,
    }

    impl Calib {
        pub fn decode(b: &[u8; 18]) -> Calib {
            let u = |i: usize| b[i] as u32;
            let w = |i: usize| sext(u(i) << 8 | u(i + 1), 16);
            Calib {
                c0: sext(u(0) << 4 | u(1) >> 4, 12),
                c1: sext((u(1) & 15) << 8 | u(2), 12),
                c00: sext(u(3) << 12 | u(4) << 4 | u(5) >> 4, 20),
                c10: sext((u(5) & 15) << 16 | u(6) << 8 | u(7), 20),
                c01: w(8),
                c11: w(10),
                c20: w(12),
                c21: w(14),
                c30: w(16),
            }
        }

        /// (pressão em Pa, temperatura em °C), se a leitura fizer sentido.
        pub fn convert(&self, d: &[u8; 6]) -> Option<(f32, f32)> {
            let raw = |i: usize| sext((d[i] as u32) << 16 | (d[i + 1] as u32) << 8 | d[i + 2] as u32, 24) as f32;
            let (p, t) = (raw(0) / K_P, raw(3) / K_T);
            let f = |v: i32| v as f32;
            let pa = f(self.c00) + p * (f(self.c10) + p * (f(self.c20) + p * f(self.c30))) + t * f(self.c01) + t * p * (f(self.c11) + p * f(self.c21));
            let c = f(self.c0) * 0.5 + f(self.c1) * t;
            // O sensor só mede de 300 hPa para cima; abaixo disso extrapola, e o voo continua útil.
            ((100.0..125_000.0).contains(&pa) && (-60.0..100.0).contains(&c)).then_some((pa, c))
        }
    }
}

/// Monitor de energia INA238 por I2C.
pub mod ina238 {
    pub const ADDR: u8 = 0x40;
    pub const SHUNT: u8 = 0x04;
    pub const BUS: u8 = 0x05;

    pub fn volts(b: [u8; 2]) -> f32 {
        i16::from_be_bytes(b).max(0) as f32 * 0.003_125
    }
    pub fn amps(b: [u8; 2], shunt_ohm: f32) -> f32 {
        i16::from_be_bytes(b) as f32 * 5e-6 / shunt_ohm
    }
}

/// GPS u-blox (M9, M10, F9): pede e lê a mensagem NAV-PVT.
pub mod ubx {
    use super::Vec;
    use crate::fc::Gps;

    const PVT_LEN: usize = 92;

    fn checksum(b: &[u8]) -> (u8, u8) {
        b.iter().fold((0u8, 0u8), |(a, c), x| {
            let a = a.wrapping_add(*x);
            (a, c.wrapping_add(a))
        })
    }

    pub fn message<const N: usize>(class: u8, id: u8, payload: &[u8]) -> Option<Vec<u8, N>> {
        let mut v = Vec::new();
        v.extend_from_slice(&[0xB5, 0x62, class, id]).ok()?;
        v.extend_from_slice(&(payload.len() as u16).to_le_bytes()).ok()?;
        v.extend_from_slice(payload).ok()?;
        let (a, b) = checksum(&v[2..]);
        v.extend_from_slice(&[a, b]).ok()?;
        Some(v)
    }

    /// Configuração na RAM do módulo: NAV-PVT na UART1 a 5 Hz, sem NMEA e com o modelo dinâmico
    /// "airborne <4g". No modelo de fábrica o módulo para de dar posição acima de 12 km.
    pub fn setup() -> Vec<u8, 64> {
        let mut p: Vec<u8, 48> = Vec::new();
        let mut add = |key: u32, val: &[u8]| {
            let _ = p.extend_from_slice(&key.to_le_bytes());
            let _ = p.extend_from_slice(val);
        };
        add(0x0100, &[]); // versão 0, camada RAM, reservado
        add(0x2091_0007, &[1]); // CFG-MSGOUT-UBX_NAV_PVT_UART1
        add(0x3021_0001, &200u16.to_le_bytes()); // CFG-RATE-MEAS, ms
        add(0x2011_0021, &[8]); // CFG-NAVSPG-DYNMODEL
        add(0x1074_0002, &[0]); // CFG-UART1OUTPROT-NMEA
        message(0x06, 0x8A, &p).unwrap_or_default()
    }

    /// Junta os bytes da serial e devolve cada posição conferida.
    pub struct Parser {
        buf: Vec<u8, { PVT_LEN + 8 }>,
    }

    impl Default for Parser {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Parser {
        pub const fn new() -> Self {
            Parser { buf: Vec::new() }
        }

        pub fn push(&mut self, b: u8) -> Option<Gps> {
            match (self.buf.len(), b) {
                (0, 0xB5) | (2.., _) => {}
                (1, 0x62) => {}
                // Um 0xB5 repetido pode ser o começo de verdade.
                (1, 0xB5) => return None,
                _ => {
                    self.buf.clear();
                    return None;
                }
            }
            let _ = self.buf.push(b);
            let n = self.buf.len();
            if n < 6 {
                return None;
            }
            let len = u16::from_le_bytes([self.buf[4], self.buf[5]]) as usize;
            // Só interessa NAV-PVT; o resto é descartado até a próxima sincronia.
            if self.buf[2..4] != [0x01, 0x07] || len != PVT_LEN {
                self.buf.clear();
                return None;
            }
            if n < len + 8 {
                return None;
            }
            let (a, c) = checksum(&self.buf[2..n - 2]);
            let got = (self.buf[n - 2..] == [a, c]).then(|| decode(&self.buf[6..n - 2]));
            self.buf.clear();
            got
        }
    }

    fn decode(p: &[u8]) -> Gps {
        let i = |o: usize| i32::from_le_bytes([p[o], p[o + 1], p[o + 2], p[o + 3]]);
        Gps {
            lat: i(28) as f64 * 1e-7,
            lon: i(24) as f64 * 1e-7,
            alt_msl: i(36) as f32 / 1000.0,
            vn: i(48) as f32 / 1000.0,
            ve: i(52) as f32 / 1000.0,
            vu: -i(56) as f32 / 1000.0,
            sats: p[23],
            // O tipo só vale com o bit "gnssFixOK".
            fix: if p[21] & 1 != 0 && matches!(p[20], 2 | 3) { p[20] } else { 0 },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imu() {
        // Em pé: +1 g no eixo do nariz; giro de 100 °/s no mesmo eixo.
        let mut b = [0u8; 14];
        b[2..4].copy_from_slice(&2048i16.to_be_bytes());
        b[8..10].copy_from_slice(&1640i16.to_be_bytes());
        let s = icm42688::decode(&b).unwrap();
        assert!((s.acc[0] - G0).abs() < 1e-4 && s.acc[1] == 0.0);
        assert!((s.gyro[0].to_degrees() - 100.0).abs() < 1e-3 && s.temp_c == 25.0);
        // Barramento solto ou sensor ainda parado não viram medida.
        assert_eq!(icm42688::decode(&[0xFF; 14]), None);
        assert_eq!(icm42688::decode(&[0; 14]), None);
    }

    #[test]
    fn barometro() {
        // Coeficientes negativos em campos de 12 e 20 bits que dividem bytes.
        let b = [0xFF, 0xE0, 0x02, 0x14, 0x00, 0x0F, 0x00, 0x00, 0xFF, 0xFE, 0, 0, 0, 0, 0, 0, 0, 0];
        let c = dps310::Calib::decode(&b);
        assert_eq!((c.c0, c.c1, c.c00, c.c10, c.c01), (-2, 2, 0x14000, -65536, -2));
        // c00 = 81920 Pa; com a pressão bruta em -K_P/4, soma 65536/4.
        let raw = (-3_670_016i32 / 4).to_be_bytes();
        let (p, t) = c.convert(&[raw[1], raw[2], raw[3], 0, 0, 0]).unwrap();
        assert!((p - (81_920.0 + 16_384.0)).abs() < 0.1, "{p}");
        assert_eq!(t, -1.0);
        assert_eq!(dps310::Calib::default().convert(&[0; 6]), None);
        assert_eq!(dps310::setup(0x80)[1], (0x07, 0xA0));
    }

    #[test]
    fn energia() {
        assert!((ina238::volts(2560u16.to_be_bytes()) - 8.0).abs() < 1e-4);
        assert!((ina238::amps(50i16.to_be_bytes(), 0.00025) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn gps_ublox() {
        // Exemplo conhecido: UBX-CFG-RATE a 10 Hz termina em 7A 12.
        let m: Vec<u8, 16> = ubx::message(0x06, 0x08, &[0x64, 0, 1, 0, 1, 0]).unwrap();
        assert_eq!(m[m.len() - 2..], [0x7A, 0x12]);
        let s = ubx::setup();
        assert_eq!(s[..10], [0xB5, 0x62, 0x06, 0x8A, (s.len() - 8) as u8, 0, 0, 1, 0, 0]);

        let mut p = [0u8; 92];
        (p[20], p[21], p[23]) = (3, 1, 11);
        p[24..28].copy_from_slice(&(-443_964_000i32).to_le_bytes());
        p[28..32].copy_from_slice(&(-23_733_000i32).to_le_bytes());
        p[36..40].copy_from_slice(&41_500i32.to_le_bytes());
        p[56..60].copy_from_slice(&(-120_000i32).to_le_bytes());
        let msg: Vec<u8, 100> = ubx::message(0x01, 0x07, &p).unwrap();
        let mut g = ubx::Parser::new();
        let mut feed = |b: &[u8]| b.iter().filter_map(|b| g.push(*b)).last();
        // Lixo, outra mensagem e um 0xB5 solto antes não atrapalham.
        assert_eq!(feed(b"$GNGGA,,\r\n"), None);
        assert_eq!(feed(&m), None);
        assert_eq!(feed(&[0xB5]), None);
        let fix = feed(&msg).unwrap();
        assert!((fix.lat + 2.3733).abs() < 1e-9 && (fix.lon + 44.3964).abs() < 1e-9);
        assert_eq!((fix.alt_msl, fix.vu, fix.sats, fix.fix), (41.5, 120.0, 11, 3));
        // Um byte trocado derruba a mensagem inteira, e a seguinte volta a valer.
        let mut bad = msg.clone();
        bad[40] ^= 1;
        assert_eq!(feed(&bad), None);
        assert!(feed(&msg).is_some());
    }
}
