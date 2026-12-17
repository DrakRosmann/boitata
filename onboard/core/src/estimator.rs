//! Estimador de atitude e de movimento vertical.
//!
//! * Atitude: o acelerômetro parado na rampa diz onde é "para cima"; em voo, integra o giro.
//! * Vertical: filtro de Kalman de altitude e velocidade. Prevê com o acelerômetro girado
//!   para a vertical e corrige com o barômetro (ou o GPS, onde não há mais ar).

use crate::G0;
use libm::{atan2f, cosf, fabsf, powf, sinf, sqrtf};

type V3 = [f32; 3];

/// Quatérnio corpo → referencial local (x norte, y oeste, z para cima: mão direita, como a placa).
/// Sem bússola, o norte é por convenção: o eixo z da placa aponta para o sul na rampa.
#[derive(Clone, Copy, Debug)]
pub struct Quat([f32; 4]);

impl Quat {
    const ID: Quat = Quat([1.0, 0.0, 0.0, 0.0]);

    fn mul(self, b: Quat) -> Quat {
        let [w, x, y, z] = self.0;
        let [bw, bx, by, bz] = b.0;
        Quat([
            w * bw - x * bx - y * by - z * bz,
            w * bx + x * bw + y * bz - z * by,
            w * by - x * bz + y * bw + z * bx,
            w * bz + x * by - y * bx + z * bw,
        ])
    }
    fn norm(self) -> Quat {
        let n = sqrtf(self.0.iter().map(|v| v * v).sum());
        if n > 1e-6 { Quat(self.0.map(|v| v / n)) } else { Quat::ID }
    }
    pub fn rotate(self, v: V3) -> V3 {
        let [w, x, y, z] = self.0;
        let p = Quat([0.0, v[0], v[1], v[2]]);
        let r = self.mul(p).mul(Quat([w, -x, -y, -z]));
        [r.0[1], r.0[2], r.0[3]]
    }
    /// Menor rotação que leva `from` (corpo) a "para cima".
    fn from_up(from: V3) -> Quat {
        let n = sqrtf(from.iter().map(|v| v * v).sum());
        if n < 1e-3 {
            return Quat::ID;
        }
        let u = from.map(|v| v / n);
        if u[2] < -0.9999 {
            return Quat([0.0, 1.0, 0.0, 0.0]);
        }
        // q = (1 + u·z, u × z)
        Quat([1.0 + u[2], u[1], -u[0], 0.0]).norm()
    }
    fn integrate(self, w: V3, dt: f32) -> Quat {
        let a = sqrtf(w.iter().map(|v| v * v).sum()) * dt;
        if a < 1e-9 {
            return self;
        }
        let k = sinf(a / 2.0) / a * dt;
        self.mul(Quat([cosf(a / 2.0), w[0] * k, w[1] * k, w[2] * k])).norm()
    }
}

/// Altitude pela pressão (atmosfera padrão, troposfera e baixa estratosfera), m acima do nível de p0.
pub fn pressure_altitude(p: f32, p0: f32) -> f32 {
    let h = 44330.77 * (1.0 - powf(p / p0, 0.190_263));
    if h <= 11_000.0 {
        return h;
    }
    // Acima da tropopausa a temperatura é constante: queda exponencial.
    let p11 = p0 * 0.223_361;
    11_000.0 + 6341.62 * libm::logf(p11 / p)
}

/// Abaixo desta pressão (~26 km) o barômetro já não mede direito: vale o GPS.
pub const BARO_MIN_PA: f32 = 2000.0;

#[derive(Clone)]
pub struct Estimator {
    att: Quat,
    up: V3,
    /// Referência da rampa.
    p0: f32,
    gps_alt0: f32,
    have_ref: bool,
    pub h: f32,
    pub v: f32,
    p: [f32; 3], // phh, phv, pvv
}

/// O que o estimador recebe a cada passo.
pub struct Meas {
    pub acc: V3,
    pub gyro: V3,
    pub pressure: Option<f32>,
    /// Altitude MSL e velocidade vertical do GPS.
    pub gps: Option<(f32, f32)>,
    /// Parado na rampa: alinha e refaz a referência de altitude.
    pub on_pad: bool,
    /// Com que rapidez a referência de altitude segue a pressão na rampa, s. Curta demais, ela
    /// acompanha um balão que sobe devagar, e a decolagem nunca aparece.
    pub ref_tau: f32,
    /// Ignora o barômetro (transônico).
    pub lockout: bool,
    /// Depois do apogeu a atitude não vale mais: não usa o acelerômetro.
    pub use_acc: bool,
}

impl Default for Estimator {
    fn default() -> Self {
        Self::new()
    }
}

impl Estimator {
    pub const fn new() -> Self {
        Estimator { att: Quat::ID, up: [G0, 0.0, 0.0], p0: 101_325.0, gps_alt0: 0.0, have_ref: false, h: 0.0, v: 0.0, p: [1.0, 0.0, 1.0] }
    }

    /// Referência da rampa: pressão e altitude do GPS.
    pub fn reference(&self) -> (f32, f32) {
        (self.p0, self.gps_alt0)
    }

    /// Continua um voo interrompido por um reinício. A atitude se perdeu: supõe o nariz para cima,
    /// que erra pouco com o motor ligado e não faz diferença na subida livre.
    pub fn resume(&mut self, p0: f32, gps_alt0: f32, h: f32, v: f32) {
        *self = Estimator { att: Quat::from_up([G0, 0.0, 0.0]), p0, gps_alt0, have_ref: true, h, v, p: [25.0, 0.0, 25.0], ..Self::new() };
    }

    /// Esquece a referência da rampa.
    pub fn zero(&mut self) {
        *self = Self::new();
    }

    pub fn step(&mut self, m: &Meas, dt: f32) {
        if m.on_pad {
            let k = if self.have_ref { (dt / 2.0).min(1.0) } else { 1.0 };
            for i in 0..3 {
                self.up[i] += (m.acc[i] - self.up[i]) * k;
            }
            self.att = Quat::from_up(self.up);
            if let Some(p) = m.pressure {
                self.p0 += (p - self.p0) * if self.have_ref { (dt / m.ref_tau).min(1.0) } else { 1.0 };
            }
            if let Some((a, _)) = m.gps {
                self.gps_alt0 += (a - self.gps_alt0) * if self.gps_alt0 != 0.0 { (dt / m.ref_tau).min(1.0) } else { 1.0 };
            }
            self.have_ref |= m.pressure.is_some();
        } else {
            self.att = self.att.integrate(m.gyro, dt);
        }

        // Previsão.
        let a = if m.use_acc { self.att.rotate(m.acc)[2] - G0 } else { 0.0 };
        let q = if m.use_acc { 4.0 } else { 60.0 };
        self.h += self.v * dt + 0.5 * a * dt * dt;
        self.v += a * dt;
        let [hh, hv, vv] = self.p;
        self.p = [hh + 2.0 * dt * hv + dt * dt * vv, hv + dt * vv, vv + q * dt];

        // Correção.
        let baro = m.pressure.filter(|p| *p > BARO_MIN_PA);
        match (baro, m.gps) {
            (Some(p), _) if !m.lockout => self.correct_h(pressure_altitude(p, self.p0), 4.0),
            (None, Some((alt, vz))) => {
                self.correct_h(alt - self.gps_alt0, 400.0);
                self.correct_v(vz, 1.0);
            }
            _ => {}
        }
    }

    fn correct_h(&mut self, z: f32, r: f32) {
        let [hh, hv, vv] = self.p;
        let s = hh + r;
        let (kh, kv) = (hh / s, hv / s);
        let y = z - self.h;
        self.h += kh * y;
        self.v += kv * y;
        self.p = [hh * (1.0 - kh), hv * (1.0 - kh), vv - kv * hv];
    }

    fn correct_v(&mut self, z: f32, r: f32) {
        let [hh, hv, vv] = self.p;
        let s = vv + r;
        let (kh, kv) = (hv / s, vv / s);
        let y = z - self.v;
        self.h += kh * y;
        self.v += kv * y;
        self.p = [hh - kh * hv, hv * (1.0 - kv), vv * (1.0 - kv)];
    }

    /// Ângulo do nariz (eixo x do corpo) com a vertical e o azimute do tombo, em graus.
    pub fn tilt(&self) -> (f32, f32) {
        let n = self.att.rotate([1.0, 0.0, 0.0]);
        let h = sqrtf(n[0] * n[0] + n[1] * n[1]);
        let az = if h < 1e-3 { 0.0 } else { atan2f(-n[1], n[0]).to_degrees() };
        (atan2f(h, n[2]).to_degrees(), if az < 0.0 { az + 360.0 } else { az })
    }

    /// Parado e em pé: |a| perto de g.
    pub fn still(acc: V3) -> bool {
        fabsf(sqrtf(acc.iter().map(|v| v * v).sum()) - G0) < 1.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altitude_pela_pressao() {
        // Valores da atmosfera padrão de 1976.
        for (p, h) in [(101_325.0, 0.0), (89_874.6, 1000.0), (54_019.9, 5000.0), (22_632.1, 11_000.0), (5474.9, 20_000.0)] {
            let got = pressure_altitude(p, 101_325.0);
            assert!((got - h).abs() < 25.0, "{p} Pa: {got} em vez de {h}");
        }
    }

    #[test]
    fn inclinacao_na_rampa_e_em_voo() {
        let mut e = Estimator::new();
        let t = 5f32.to_radians();
        let m = Meas { acc: [G0 * t.cos(), G0 * t.sin(), 0.0], gyro: [0.0; 3], pressure: Some(1e5), gps: None, on_pad: true, ref_tau: 5.0, lockout: false, use_acc: true };
        e.step(&m, 0.01);
        assert!((e.tilt().0 - 5.0).abs() < 0.01);
        // Meio segundo a -20°/s em volta do z do corpo afasta o nariz da vertical: 5° + 10°.
        let g = Meas { gyro: [0.0, 0.0, -20f32.to_radians()], on_pad: false, ..m };
        for _ in 0..50 {
            e.step(&g, 0.01);
        }
        assert!((e.tilt().0 - 15.0).abs() < 0.1, "{}", e.tilt().0);
    }

    #[test]
    fn subida_lenta_nao_e_engolida_pela_referencia() {
        let mut e = Estimator::new();
        let mut m = Meas { acc: [G0, 0.0, 0.0], gyro: [0.0; 3], pressure: Some(101_325.0), gps: None, on_pad: true, ref_tau: 120.0, lockout: false, use_acc: false };
        for i in 0..1500 {
            // 5 m/s a partir de 5 s.
            let h = (i as f32 * 0.01 - 5.0).max(0.0) * 5.0;
            m.pressure = Some(101_325.0 - 12.0 * h);
            e.step(&m, 0.01);
        }
        assert!(e.h > 40.0 && e.v > 4.0, "{} m, {} m/s", e.h, e.v);
    }

    #[test]
    fn rolamento_nao_muda_a_inclinacao() {
        let mut e = Estimator::new();
        let m = Meas { acc: [G0, 0.0, 0.0], gyro: [0.0; 3], pressure: Some(1e5), gps: None, on_pad: true, ref_tau: 5.0, lockout: false, use_acc: true };
        e.step(&m, 0.01);
        let g = Meas { gyro: [12.0, 0.0, 0.0], on_pad: false, ..m };
        for _ in 0..500 {
            e.step(&g, 0.01);
        }
        assert!(e.tilt().0 < 0.2);
        assert!(e.v.abs() < 0.5, "{}", e.v);
    }
}
