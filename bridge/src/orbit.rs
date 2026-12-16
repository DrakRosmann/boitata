//! Órbita das naves: SGP4, passagens sobre a estação, Doppler e traço no solo.

use crate::astro::{self, Point};
use crate::geo::enu_look;
use crate::profile::Parking;
use boitata_core::msg::Orbit;
use serde::Serialize;

const C_KM_S: f64 = 299_792.458;
pub const OMEGA: f64 = 7.292_115_146_7e-5;

pub struct Sat {
    pub name: String,
    /// Só de quem tem TLE.
    pub tle: Option<(String, String)>,
    source: Source,
}

enum Source {
    Sgp4 { epoch_ms: f64, k: Box<sgp4::Constants> },
    /// Trajetória calculada passo a passo, de quem sai da Terra ou acabou de queimar.
    Path(Vec<Point>),
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Look {
    pub az: f64,
    pub el: f64,
    pub range_km: f64,
    /// Positivo afastando, km/s.
    pub range_rate: f64,
}

impl Look {
    /// Desvio Doppler na descida, Hz.
    pub fn doppler(&self, freq_mhz: f64) -> f64 {
        -self.range_rate / C_KM_S * freq_mhz * 1e6
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Pass {
    pub aos: u64,
    pub los: u64,
    pub tca: u64,
    pub max_el: f64,
    pub az_aos: f64,
    pub az_los: f64,
    /// A nave está ao sol no ponto mais alto.
    pub sunlit: bool,
    /// (ms, azimute, elevação) para o gráfico polar.
    pub track: Vec<(u64, f64, f64)>,
}

/// Tempo sideral médio de Greenwich, rad.
pub fn gmst(ms: f64) -> f64 {
    let d = ms / 86_400_000.0 + 2_440_587.5 - 2_451_545.0;
    let t = d / 36_525.0;
    (280.460_618_37 + 360.985_647_366_29 * d + 0.000_387_933 * t * t).to_radians().rem_euclid(std::f64::consts::TAU)
}

/// Direção do Sol (unitário, equatorial da data); erro de uns 0,01°, de sobra para eclipses.
pub fn sun(ms: f64) -> [f64; 3] {
    let n = ms / 86_400_000.0 + 2_440_587.5 - 2_451_545.0;
    let g = (357.528 + 0.985_600_3 * n).to_radians();
    let l = (280.460 + 0.985_647_4 * n + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let e = (23.439 - 4e-7 * n).to_radians();
    [l.cos(), e.cos() * l.sin(), e.sin() * l.sin()]
}

/// ECEF (km) → latitude, longitude geodésicas e altitude (km).
pub fn geodetic(r: [f64; 3]) -> (f64, f64, f64) {
    let (a, f) = (6378.137, 1.0 / 298.257_223_563);
    let e2 = f * (2.0 - f);
    let p = r[0].hypot(r[1]);
    let mut lat = r[2].atan2(p * (1.0 - e2));
    let mut n = a;
    for _ in 0..6 {
        n = a / (1.0 - e2 * lat.sin().powi(2)).sqrt();
        lat = (r[2] + n * e2 * lat.sin()).atan2(p);
    }
    let h = if lat.cos().abs() > 0.01 { p / lat.cos() - n } else { r[2] / lat.sin() - n * (1.0 - e2) };
    (lat.to_degrees(), r[1].atan2(r[0]).to_degrees(), h)
}

/// Referencial que gira com a Terra.
pub fn ecef(r: [f64; 3], v: [f64; 3], ms: f64) -> ([f64; 3], [f64; 3]) {
    let (s, c) = gmst(ms).sin_cos();
    let rot = |a: [f64; 3]| [c * a[0] + s * a[1], -s * a[0] + c * a[1], a[2]];
    let (r, v) = (rot(r), rot(v));
    (r, [v[0] + OMEGA * r[1], v[1] - OMEGA * r[0], v[2]])
}

/// Fora da sombra da Terra?
pub fn sunlit(r: [f64; 3], ms: f64) -> bool {
    let s = sun(ms);
    let along = r[0] * s[0] + r[1] * s[1] + r[2] * s[2];
    let d2 = r.iter().map(|x| x * x).sum::<f64>() - along * along;
    along > 0.0 || d2.sqrt() > 6378.137
}

/// Para onde aponta a antena de `site` (graus, graus, m) para ver o que está em `r` (TEME).
pub fn look_from(site: (f64, f64, f64), r: [f64; 3], v: [f64; 3], ms: f64) -> Look {
    let (r, v) = ecef(r, v, ms);
    let (la, lo) = (site.0.to_radians(), site.1.to_radians());
    let (a, f) = (6378.137, 1.0 / 298.257_223_563);
    let e2 = f * (2.0 - f);
    let n = a / (1.0 - e2 * la.sin().powi(2)).sqrt();
    let h = site.2 / 1000.0;
    let s = [(n + h) * la.cos() * lo.cos(), (n + h) * la.cos() * lo.sin(), (n * (1.0 - e2) + h) * la.sin()];
    let d = [r[0] - s[0], r[1] - s[1], r[2] - s[2]];
    let (az, el, range_km) = enu_look(site.0, site.1, d);
    Look { az, el, range_km, range_rate: (d[0] * v[0] + d[1] * v[1] + d[2] * v[2]) / range_km }
}

impl Sat {
    pub fn from_tle(name: &str, l1: &str, l2: &str) -> Result<Sat, String> {
        let el = sgp4::Elements::from_tle(Some(name.to_string()), l1.trim().as_bytes(), l2.trim().as_bytes()).map_err(|e| format!("TLE inválido: {e}"))?;
        let k = sgp4::Constants::from_elements(&el).map_err(|e| format!("TLE sem órbita possível: {e}"))?;
        let epoch_ms = el.datetime.and_utc().timestamp_micros() as f64 / 1000.0;
        Ok(Sat { name: name.to_string(), tle: Some((l1.trim().into(), l2.trim().into())), source: Source::Sgp4 { epoch_ms, k: Box::new(k) } })
    }

    /// Segue as `hours` horas seguintes ao estado dado.
    pub fn from_state(name: &str, s: &astro::State, ms: f64, hours: f64) -> Sat {
        let path = astro::propagate(s, ms, ms + hours * 3_600_000.0, None, |p| p.r.iter().map(|x| x * x).sum::<f64>().sqrt() < 6400.0);
        Sat { name: name.to_string(), tle: None, source: Source::Path(path) }
    }

    /// Até quando dá para dizer onde ela está (`None`: sem fim).
    pub fn until(&self) -> Option<f64> {
        match &self.source {
            Source::Path(p) => p.last().map(|p| p.t),
            Source::Sgp4 { .. } => None,
        }
    }

    /// Posição e velocidade no referencial TEME, km e km/s.
    pub fn teme(&self, ms: f64) -> Option<([f64; 3], [f64; 3])> {
        match &self.source {
            Source::Sgp4 { epoch_ms, k } => {
                let p = k.propagate(sgp4::MinutesSinceEpoch((ms - epoch_ms) / 60_000.0)).ok()?;
                Some((p.position, p.velocity))
            }
            Source::Path(p) => {
                let (a, b) = (p.first()?.t, p.last()?.t);
                (ms >= a - 1000.0 && ms <= b).then(|| astro::at(p, ms)).map(|p| (p.r, p.v))
            }
        }
    }

    /// Latitude, longitude e altitude (km).
    pub fn subpoint(&self, ms: u64) -> Option<(f64, f64, f64)> {
        let (r, v) = self.teme(ms as f64)?;
        Some(geodetic(ecef(r, v, ms as f64).0))
    }

    pub fn speed(&self, ms: u64) -> Option<f64> {
        self.teme(ms as f64).map(|(_, v)| v.iter().map(|x| x * x).sum::<f64>().sqrt())
    }

    pub fn sunlit(&self, ms: u64) -> Option<bool> {
        Some(sunlit(self.teme(ms as f64)?.0, ms as f64))
    }

    /// Para onde a antena aponta. `site`: latitude, longitude (graus) e altitude (m).
    pub fn look(&self, site: (f64, f64, f64), ms: f64) -> Option<Look> {
        let (r, v) = self.teme(ms)?;
        Some(look_from(site, r, v, ms))
    }

    /// Passagens acima de `min_el` graus nas próximas `hours` horas (inclui a de agora).
    pub fn passes(&self, site: (f64, f64, f64), from_ms: u64, hours: f64, min_el: f64) -> Vec<Pass> {
        let el = |ms: f64| self.look(site, ms).map_or(-90.0, |l| l.el);
        let step = 20_000.0;
        let (t0, end) = (from_ms as f64, from_ms as f64 + hours * 3_600_000.0);
        // Procura o cruzamento de `min_el` por bisseção, com precisão de ~10 ms.
        let cross = |mut a: f64, mut b: f64| {
            let up = el(b) > min_el;
            while b - a > 10.0 {
                let m = (a + b) / 2.0;
                if (el(m) > min_el) == up { b = m } else { a = m }
            }
            (a + b) / 2.0
        };
        let mut out = vec![];
        let mut aos = (el(t0) > min_el).then(|| {
            // Já em visada: volta até o começo.
            let mut t = t0;
            while el(t) > min_el && t0 - t < 2.0 * 3_600_000.0 {
                t -= step;
            }
            if el(t) > min_el { t } else { cross(t, t + step) }
        });
        let mut t = t0;
        while t < end || aos.is_some() {
            let n = t + step;
            let above = el(n) > min_el;
            match aos {
                None if above => aos = Some(cross(t, n)),
                Some(a) if !above || n > end + 6.0 * 3_600_000.0 => {
                    out.push(self.pass(site, a, if above { n } else { cross(t, n) }));
                    aos = None;
                }
                _ => {}
            }
            t = n;
            if out.len() >= 60 {
                break;
            }
        }
        out
    }

    fn pass(&self, site: (f64, f64, f64), aos: f64, los: f64) -> Pass {
        let look = |ms: f64| self.look(site, ms).unwrap_or(Look { az: 0.0, el: 0.0, range_km: 0.0, range_rate: 0.0 });
        // Ponto mais alto: busca ternária (a elevação tem um máximo só numa passagem).
        let (mut a, mut b) = (aos, los);
        while b - a > 50.0 {
            let (x, y) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
            if look(x).el < look(y).el { a = x } else { b = y }
        }
        let tca = (a + b) / 2.0;
        let track = (0..=40)
            .map(|i| {
                let t = aos + (los - aos) * i as f64 / 40.0;
                let l = look(t);
                (t as u64, l.az, l.el)
            })
            .collect();
        Pass { aos: aos as u64, los: los as u64, tca: tca as u64, max_el: look(tca).el, az_aos: look(aos).az, az_los: look(los).az, sunlit: self.sunlit(tca as u64).unwrap_or(false), track }
    }

    /// Traço no solo de agora até uma volta adiante: (ms, lat, lon).
    pub fn ground_track(&self, ms: u64, minutes: u64) -> Vec<(u64, f64, f64)> {
        (0..=minutes * 2).filter_map(|i| {
            let t = ms + i * 30_000;
            self.subpoint(t).map(|(la, lo, _)| (t, la, lo))
        }).collect()
    }
}

/// Monta um TLE a partir dos elementos que a nave manda no rádio.
pub fn tle_from_orbit(o: &Orbit) -> (String, String) {
    let days = o.epoch_ms as f64 / 86_400_000.0;
    // Ano e dia do ano da época.
    let stamp = crate::file_stamp(o.epoch_ms);
    let year: i64 = stamp[..4].parse().unwrap_or(2026);
    let jan1 = {
        let y = year - 1;
        (y * 365 + y / 4 - y / 100 + y / 400 - 719_162) as f64
    };
    let doy = days - jan1 + 1.0;
    let b = o.bstar as f64;
    let bstar = if b == 0.0 {
        " 00000-0".to_string()
    } else {
        // Notação do TLE: mantissa de 5 dígitos com o ponto implícito antes dela.
        let mut e = b.abs().log10().floor() as i32 + 1;
        let mut m = (b.abs() / 10f64.powi(e) * 1e5).round();
        if m >= 1e5 {
            (m, e) = (m / 10.0, e + 1);
        }
        format!("{}{m:05.0}{e:+}", if b < 0.0 { '-' } else { ' ' })
    };
    let l1 = format!("1 99999U 26001A   {:02}{:012.8}  .00000000  00000-0 {bstar} 0  999", year % 100, doy);
    let deg = |v: f32| (v as f64).rem_euclid(360.0);
    let l2 = format!("2 99999 {:8.4} {:8.4} {:07.0} {:8.4} {:8.4} {:11.8}    1", o.inc, deg(o.raan), o.ecc as f64 * 1e7, deg(o.argp), deg(o.mean_anomaly), o.mean_motion);
    (checksum(l1), checksum(l2))
}

fn checksum(l: String) -> String {
    let s: u32 = l.chars().map(|c| if c == '-' { 1 } else { c.to_digit(10).unwrap_or(0) }).sum();
    format!("{l}{}", s % 10)
}

/// Elementos da órbita planejada no perfil, com a nave no perigeu na época dela.
pub fn parking_orbit(p: &Parking) -> Orbit {
    let (rp, ra) = (6378.137 + p.perigee_km, 6378.137 + p.apogee_km);
    let n = (398_600.4418 / ((rp + ra) / 2.0).powi(3)).sqrt();
    let deg = |v: f64| v.rem_euclid(360.0) as f32;
    Orbit { epoch_ms: p.epoch_ms, mean_motion: n * 86_400.0 / std::f64::consts::TAU, ecc: ((ra - rp) / (ra + rp)) as f32, inc: p.inc as f32, raan: deg(p.raan), argp: deg(p.argp), mean_anomaly: 0.0, bstar: 0.0 }
}

/// A mesma órbita, girada para a nave estar agora em visada: no apogeu, se ela for alongada.
pub fn parking_over(p: &Parking, site: (f64, f64), now: u64) -> Orbit {
    if p.perigee_km == 0.0 {
        return orbit_over((site.0, site.1 + 2.5), now + 240_000, now, 500.0, 97.4);
    }
    if p.apogee_km - p.perigee_km < 100.0 {
        // Daqui a uns 4 min ela passa quase em cima.
        return orbit_over((site.0, site.1 + 2.5), now + 240_000, now, (p.apogee_km + p.perigee_km) / 2.0, p.inc.max(0.1));
    }
    // Apogeu perto do equador, na longitude da estação.
    let raan = (site.1.to_radians() + gmst(now as f64)).to_degrees();
    Orbit { mean_anomaly: 180.0, raan: raan.rem_euclid(360.0) as f32, argp: 180.0, epoch_ms: now, ..parking_orbit(p) }
}

/// Órbita circular que passa quase em cima de `site` no instante `at_ms`.
pub fn orbit_over(site: (f64, f64), at_ms: u64, epoch_ms: u64, alt_km: f64, inc: f64) -> Orbit {
    let n = (398_600.4418 / (6378.137 + alt_km).powi(3)).sqrt(); // rad/s
    let i = inc.to_radians();
    let u = (site.0.to_radians().sin() / i.sin()).clamp(-1.0, 1.0).asin();
    let lon_i = site.1.to_radians() + gmst(at_ms as f64);
    let raan = lon_i - (i.cos() * u.sin()).atan2(u.cos());
    let m = u - n * (at_ms as f64 - epoch_ms as f64) / 1000.0;
    let deg = |v: f64| v.to_degrees().rem_euclid(360.0) as f32;
    Orbit { epoch_ms, mean_motion: n * 86_400.0 / std::f64::consts::TAU, ecc: 0.0005, inc: inc as f32, raan: deg(raan), argp: 0.0, mean_anomaly: deg(m), bstar: 1e-5 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_797_422_400_000; // 2026-12-16 12:00 UTC
    const SITE: (f64, f64, f64) = (-2.3733, -44.3964, 40.0);

    fn sat() -> Sat {
        let (a, b) = tle_from_orbit(&orbit_over((SITE.0, SITE.1 + 2.0), T + 300_000, T, 500.0, 97.4));
        Sat::from_tle("Teste", &a, &b).unwrap()
    }

    #[test]
    fn tempo_sideral() {
        // J2000: 280,4606°. Um dia sideral depois volta ao mesmo valor.
        let j2000 = 946_728_000_000.0;
        assert!((gmst(j2000).to_degrees() - 280.4606).abs() < 1e-3);
        assert!((gmst(j2000 + 86_164_090.5) - gmst(j2000)).abs() < 1e-6);
    }

    #[test]
    fn epoca_do_tle() {
        let s = sat();
        let Source::Sgp4 { epoch_ms, .. } = s.source else { panic!() };
        assert!((epoch_ms - T as f64).abs() < 5.0, "{}", epoch_ms - T as f64);
        assert_eq!(s.tle.map(|t| (t.0.len(), t.1.len())), Some((69, 69)));
    }

    #[test]
    fn passa_onde_devia() {
        let s = sat();
        let (la, lo, h) = s.subpoint(T + 300_000).unwrap();
        assert!((la - SITE.0).abs() < 1.0 && (lo - SITE.1 - 2.0).abs() < 1.0, "{la} {lo}");
        assert!((480.0..520.0).contains(&h), "{h}");
        assert!((7.5..7.7).contains(&s.speed(T).unwrap()));
    }

    #[test]
    fn passagens_e_doppler() {
        let s = sat();
        let p = s.passes(SITE, T, 24.0, 0.0);
        assert!((4..=8).contains(&p.len()), "{} passagens", p.len());
        let a = &p[0];
        assert!(a.max_el > 50.0, "{}", a.max_el);
        assert!((8.0..13.0).contains(&((a.los - a.aos) as f64 / 60_000.0)));
        assert!(a.tca > a.aos && a.tca < a.los && p.windows(2).all(|w| w[0].los < w[1].aos));
        for t in [a.aos, a.los] {
            assert!(s.look(SITE, t as f64).unwrap().el.abs() < 0.01);
        }
        // Chega mais agudo, sai mais grave, e cruza zero no ponto mais próximo.
        let d = |t: u64| s.look(SITE, t as f64).unwrap().doppler(437.5);
        assert!(d(a.aos) > 8000.0 && d(a.los) < -8000.0 && d(a.tca).abs() < 600.0, "{} {} {}", d(a.aos), d(a.tca), d(a.los));
        // A velocidade radial bate com a diferença das distâncias.
        let (x, y) = (s.look(SITE, a.aos as f64 + 60_000.0).unwrap(), s.look(SITE, a.aos as f64 + 61_000.0).unwrap());
        assert!((y.range_km - x.range_km - (x.range_rate + y.range_rate) / 2.0).abs() < 1e-3);
        // Começar no meio da passagem dá a mesma passagem.
        let m = &s.passes(SITE, a.tca, 1.0, 0.0)[0];
        assert!((m.aos as i64 - a.aos as i64).abs() < 50);
    }

    #[test]
    fn orbita_planejada() {
        let p = Parking { perigee_km: 250.0, apogee_km: 35_786.0, inc: 6.0, raan: 40.0, argp: 178.0, epoch_ms: T };
        let sat = |o: &Orbit| { let (a, b) = tle_from_orbit(o); Sat::from_tle("x", &a, &b).unwrap() };
        let h = |s: &Sat, ms| s.subpoint(ms).unwrap().2;
        let s = sat(&parking_orbit(&p));
        assert!((h(&s, T) - 250.0).abs() < 30.0, "{}", h(&s, T));
        let s = sat(&parking_over(&p, (SITE.0, SITE.1), T));
        assert!((h(&s, T) - 35_786.0).abs() < 100.0 && s.look(SITE, T as f64).unwrap().el > 70.0);
        let leo = Parking { perigee_km: 200.0, apogee_km: 200.0, inc: 28.5, ..p };
        assert!(sat(&parking_over(&leo, (SITE.0, SITE.1), T)).look(SITE, T as f64 + 240_000.0).unwrap().el > 20.0);
    }

    #[test]
    fn trajetoria_calculada_passa_nas_mesmas_horas() {
        let s = sat();
        let (r, v) = s.teme(T as f64).unwrap();
        let p = Sat::from_state("x", &astro::State { r, v }, T as f64, 30.0);
        let (a, b) = (s.passes(SITE, T, 12.0, 0.0), p.passes(SITE, T, 12.0, 0.0));
        assert_eq!(a.len(), b.len());
        assert!(a.iter().zip(&b).all(|(a, b)| a.tca.abs_diff(b.tca) < 15_000 && (a.max_el - b.max_el).abs() < 2.0));
        assert!(p.until().is_some() && p.teme(T as f64 + 31.0 * 3.6e6).is_none() && p.tle.is_none());
    }

    #[test]
    fn eclipse() {
        let s = sat();
        let lit = (0..190).filter(|i| s.sunlit(T + i * 30_000).unwrap()).count();
        assert!((110..=190).contains(&lit), "{lit} de 190 ao sol");
        assert!(Sat::from_tle("x", "1 lixo", "2 lixo").is_err());
    }
}
