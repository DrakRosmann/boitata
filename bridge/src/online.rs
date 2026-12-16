//! O que vem da internet, sempre a pedido: vento previsto (Open-Meteo) e TLE (CelesTrak).

use boitata_bridge::physics::WindLayer;
use boitata_bridge::planner::Site;
use serde_json::Value;
use std::time::Duration;

/// Níveis de pressão (hPa) com vento e altura no Open-Meteo.
const LEVELS: [u32; 12] = [1000, 925, 850, 700, 600, 500, 400, 300, 200, 100, 50, 30];
/// Alturas fixas sobre o solo, m.
const HEIGHTS: [u32; 4] = [10, 80, 120, 180];

fn get(url: &str) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
    let mut r = agent.get(url).header("User-Agent", "boitata-bridge").call().map_err(|e| e.to_string())?;
    r.body_mut().read_to_string().map_err(|e| e.to_string())
}

/// Perfil de vento previsto para o local, na hora pedida (ms Unix). Devolve também a hora do dado.
pub fn fetch_wind(site: Site, at_ms: u64) -> Result<(Vec<WindLayer>, u64), String> {
    let mut vars: Vec<String> = HEIGHTS.iter().flat_map(|h| [format!("wind_speed_{h}m"), format!("wind_direction_{h}m")]).collect();
    vars.extend(LEVELS.iter().flat_map(|p| [format!("wind_speed_{p}hPa"), format!("wind_direction_{p}hPa"), format!("geopotential_height_{p}hPa")]));
    // Três casas (~100 m) bastam para a previsão e não expõem o ponto exato.
    let url = format!("https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&hourly={}&wind_speed_unit=ms&timeformat=unixtime&timezone=UTC&forecast_days=7", site.lat, site.lon, vars.join(","));
    let v: Value = serde_json::from_str(&get(&url).map_err(|e| format!("Open-Meteo: {e}"))?).map_err(|e| format!("Open-Meteo: {e}"))?;
    parse_wind(&v, site.elev, at_ms)
}

fn parse_wind(v: &Value, elev: f64, at_ms: u64) -> Result<(Vec<WindLayer>, u64), String> {
    let h = &v["hourly"];
    let times = h["time"].as_array().ok_or("Open-Meteo: resposta sem previsão")?;
    let at = at_ms as f64 / 1000.0;
    let (i, t) = times
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Some((i, t.as_f64()?)))
        .min_by(|a, b| (a.1 - at).abs().total_cmp(&(b.1 - at).abs()))
        .ok_or("Open-Meteo: resposta sem previsão")?;
    if (t - at).abs() > 3.0 * 3600.0 {
        return Err("a previsão só vai até 7 dias adiante".into());
    }
    let val = |k: String| h[k.as_str()][i].as_f64();
    let mut w: Vec<WindLayer> = HEIGHTS
        .iter()
        .filter_map(|z| Some(WindLayer { alt: *z as f64, speed: val(format!("wind_speed_{z}m"))?, from: val(format!("wind_direction_{z}m"))? }))
        .collect();
    for p in LEVELS {
        if let (Some(s), Some(d), Some(z)) = (val(format!("wind_speed_{p}hPa")), val(format!("wind_direction_{p}hPa")), val(format!("geopotential_height_{p}hPa"))) {
            // Níveis abaixo do chão ou misturados às alturas fixas não servem.
            if z - elev > 250.0 {
                w.push(WindLayer { alt: z - elev, speed: s, from: d });
            }
        }
    }
    if w.is_empty() {
        return Err("Open-Meteo: sem vento para este local".into());
    }
    w.sort_by(|a, b| a.alt.total_cmp(&b.alt));
    Ok((w, (t * 1000.0) as u64))
}

/// Busca um TLE pelo número NORAD ou pelo nome.
pub fn fetch_tle(query: &str) -> Result<(String, String, String), String> {
    let q = query.trim();
    if q.is_empty() || q.len() > 40 || !q.chars().all(|c| c.is_ascii_alphanumeric() || " -()./".contains(c)) {
        return Err("use o número NORAD ou o nome do satélite".into());
    }
    let key = if q.chars().all(|c| c.is_ascii_digit()) { "CATNR" } else { "NAME" };
    let text = get(&format!("https://celestrak.org/NORAD/elements/gp.php?{key}={}&FORMAT=TLE", q.replace(' ', "%20"))).map_err(|e| format!("CelesTrak: {e}"))?;
    parse_tle(&text).ok_or_else(|| format!("nenhum satélite encontrado para {q:?}"))
}

/// Primeiro TLE de um texto, com ou sem a linha do nome.
pub fn parse_tle(text: &str) -> Option<(String, String, String)> {
    let l: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let i = l.windows(2).position(|w| w[0].starts_with("1 ") && w[1].starts_with("2 "))?;
    let name = if i > 0 { l[i - 1].trim_start_matches("0 ").to_string() } else { format!("NORAD {}", l[i].get(2..7)?.trim()) };
    Some((name, l[i].into(), l[i + 1].into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn perfil_do_open_meteo() {
        let v = json!({"hourly": {
            "time": [3600, 7200],
            "wind_speed_10m": [3.0, 4.0], "wind_direction_10m": [90, 100],
            "wind_speed_1000hPa": [5, 5], "wind_direction_1000hPa": [90, 90], "geopotential_height_1000hPa": [110.0, 112.0],
            "wind_speed_850hPa": [8, 9], "wind_direction_850hPa": [120, 125], "geopotential_height_850hPa": [1500.0, 1510.0],
            "wind_speed_700hPa": [null, null], "wind_direction_700hPa": [1, 1], "geopotential_height_700hPa": [3100.0, 3100.0],
        }});
        let (w, t) = parse_wind(&v, 40.0, 7_000_000).unwrap();
        assert_eq!(t, 7_200_000);
        assert_eq!(w, [WindLayer { alt: 10.0, speed: 4.0, from: 100.0 }, WindLayer { alt: 1470.0, speed: 9.0, from: 125.0 }]);
        assert!(parse_wind(&v, 40.0, 99_000_000_000).is_err());
        assert!(parse_wind(&json!({"error": true}), 0.0, 0).is_err());
    }

    #[test]
    fn tle_com_e_sem_nome() {
        let (a, b) = ("1 25544U 98067A", "2 25544  51.6");
        assert_eq!(parse_tle(&format!("ISS (ZARYA)   \r\n{a}\r\n{b}\r\n")).unwrap().0, "ISS (ZARYA)");
        assert_eq!(parse_tle(&format!("{a}\n{b}")).unwrap().0, "NORAD 25544");
        assert_eq!(parse_tle("No GP data found"), None);
        assert!(fetch_tle("x&FORMAT=CSV").is_err());
    }
}
