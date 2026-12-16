//! Geometria no solo: plano local (leste, norte) e distâncias na esfera.

pub const R_EARTH: f64 = 6_371_008.8;

/// Ponto a `e`, `n` metros da origem. Segue o grande círculo, então vale também para os
/// cem quilômetros de um foguete de sondagem.
pub fn offset(lat: f64, lon: f64, e: f64, n: f64) -> (f64, f64) {
    let d = e.hypot(n) / R_EARTH;
    let b = e.atan2(n);
    let la = lat.to_radians();
    let s = (la.sin() * d.cos() + la.cos() * d.sin() * b.cos()).clamp(-1.0, 1.0);
    let lo = lon.to_radians() + (b.sin() * d.sin() * la.cos()).atan2(d.cos() - la.sin() * s);
    (s.asin().to_degrees(), (lo.to_degrees() + 540.0).rem_euclid(360.0) - 180.0)
}

/// Distância (m) e rumo verdadeiro (graus) de `a` até `b`.
pub fn dist_bearing(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (la, lb) = (a.0.to_radians(), b.0.to_radians());
    let dl = (b.1 - a.1).to_radians();
    let h = ((lb - la) / 2.0).sin().powi(2) + la.cos() * lb.cos() * (dl / 2.0).sin().powi(2);
    let y = dl.sin() * lb.cos();
    let x = la.cos() * lb.sin() - la.sin() * lb.cos() * dl.cos();
    (2.0 * R_EARTH * h.sqrt().min(1.0).asin(), y.atan2(x).to_degrees().rem_euclid(360.0))
}

/// Azimute, elevação (graus) e distância (m) de uma antena no solo até um ponto no ar.
pub fn look(site: (f64, f64, f64), target: (f64, f64, f64)) -> (f64, f64, f64) {
    let ecef = |(lat, lon, h): (f64, f64, f64)| {
        let (a, f) = (6_378_137.0, 1.0 / 298.257_223_563);
        let e2 = f * (2.0 - f);
        let (la, lo) = (f64::to_radians(lat), f64::to_radians(lon));
        let n = a / (1.0 - e2 * la.sin().powi(2)).sqrt();
        [(n + h) * la.cos() * lo.cos(), (n + h) * la.cos() * lo.sin(), (n * (1.0 - e2) + h) * la.sin()]
    };
    let (s, t) = (ecef(site), ecef(target));
    let d = [t[0] - s[0], t[1] - s[1], t[2] - s[2]];
    enu_look(site.0, site.1, d)
}

/// O mesmo, a partir da diferença em ECEF.
pub fn enu_look(lat: f64, lon: f64, d: [f64; 3]) -> (f64, f64, f64) {
    let (la, lo) = (lat.to_radians(), lon.to_radians());
    let e = -lo.sin() * d[0] + lo.cos() * d[1];
    let n = -la.sin() * lo.cos() * d[0] - la.sin() * lo.sin() * d[1] + la.cos() * d[2];
    let u = la.cos() * lo.cos() * d[0] + la.cos() * lo.sin() * d[1] + la.sin() * d[2];
    let r = (e * e + n * n + u * u).sqrt();
    (e.atan2(n).to_degrees().rem_euclid(360.0), if r > 0.0 { (u / r).asin().to_degrees() } else { 90.0 }, r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_e_volta() {
        for (e, n) in [(100.0, 0.0), (-3000.0, 4000.0), (80_000.0, -60_000.0)] {
            let p = offset(-2.3733, -44.3964, e, n);
            let (d, b) = dist_bearing((-2.3733, -44.3964), p);
            assert!((d - f64::hypot(e, n)).abs() < 0.01, "{d}");
            assert!((b - e.atan2(n).to_degrees().rem_euclid(360.0)).abs() < 1e-3, "{b}");
        }
    }

    #[test]
    fn antena() {
        let site = (-2.3733, -44.3964, 40.0);
        let (_, el, r) = look(site, (site.0, site.1, 1040.0));
        assert!(el > 89.99 && (r - 1000.0).abs() < 0.01);
        let p = offset(site.0, site.1, 1000.0, 0.0);
        let (az, el, _) = look(site, (p.0, p.1, 1040.0));
        assert!((az - 90.0).abs() < 0.1 && (el - 45.0).abs() < 0.3, "{az} {el}");
    }
}
