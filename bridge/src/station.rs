//! Configuração da estação e diário de voos, guardados em JSON ao lado da ponte.

use crate::launch;
use boitata_bridge::motor::Motor;
use boitata_bridge::physics::{Rail, WindLayer};
use boitata_bridge::planner::Site;
use boitata_bridge::profile::Profile;
use boitata_bridge::scenario::Scenario;
use boitata_bridge::simulator::layers;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Rotator {
    pub on: bool,
    /// rotctld do Hamlib, por exemplo 127.0.0.1:4533.
    pub addr: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Station {
    pub site: Option<Site>,
    pub rail: Rail,
    pub profile: Profile,
    pub launch: launch::Config,
    pub wind: Vec<WindLayer>,
    /// De onde veio o vento: "manual" ou "open-meteo", e a hora da previsão (ms Unix).
    pub wind_source: String,
    pub wind_time: u64,
    /// Frase da chave de comando. Nunca vai para a interface.
    pub key: String,
    /// Motores importados.
    pub motors: Vec<Motor>,
    pub rotator: Rotator,
}

impl Default for Station {
    fn default() -> Self {
        Station {
            site: None,
            rail: Rail { length_m: 3.0, tilt: 3.0, azimuth: 0.0 },
            profile: Profile::default(),
            launch: launch::Config::default(),
            wind: vec![],
            wind_source: String::new(),
            wind_time: 0,
            key: String::new(),
            motors: vec![],
            rotator: Rotator::default(),
        }
    }
}

/// Pedaço da configuração que a interface manda mudar.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Patch {
    pub site: Option<Site>,
    pub rail: Option<Rail>,
    pub profile: Option<Profile>,
    pub launch: Option<launch::Config>,
    pub wind: Option<Vec<WindLayer>>,
    pub key: Option<String>,
    pub rotator: Option<Rotator>,
}

impl Station {
    pub fn view(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.remove("key");
        }
        v["has_key"] = json!(!self.key.is_empty());
        v["type"] = json!("station");
        v
    }

    /// Configuração de um cenário de treino, com uma contagem curta.
    pub fn train(&mut self, s: &Scenario) {
        self.site = Some(s.site);
        self.profile = s.profile();
        self.rail = Rail { tilt: s.rail.0, azimuth: s.rail.1, ..self.rail };
        self.wind = layers(s.wind);
        self.wind_source = "manual".into();
        self.wind_time = 0;
        self.launch = launch::Config {
            count_s: 60,
            holds: vec![],
            checklist: vec!["Área de segurança livre de pessoas".into(), "Veículo e rampa conferidos".into()],
            polls: vec!["Segurança".into(), "Lançamento".into()],
            ..launch::Config::default()
        };
    }

    /// Confere tudo antes de mudar qualquer coisa.
    pub fn apply(&mut self, p: Patch) -> Result<(), String> {
        let mut s = self.clone();
        if let Some(x) = p.site {
            if !((-90.0..=90.0).contains(&x.lat) && (-180.0..=180.0).contains(&x.lon) && (-500.0..=9000.0).contains(&x.elev)) {
                return Err("local de lançamento inválido".into());
            }
            s.site = Some(x);
        }
        if let Some(x) = p.rail {
            if !((0.1..=100.0).contains(&x.length_m) && (0.0..=45.0).contains(&x.tilt) && x.azimuth.is_finite()) {
                return Err("rampa inválida: comprimento de 0,1 a 100 m e inclinação de 0 a 45°".into());
            }
            s.rail = Rail { azimuth: x.azimuth.rem_euclid(360.0), ..x };
        }
        if let Some(mut x) = p.profile {
            x.check()?;
            if x.space.parking.perigee_km > 0.0 && x.space.parking.epoch_ms == 0 {
                x.space.parking.epoch_ms = boitata_bridge::now_ms();
            }
            s.profile = x;
        }
        if let Some(x) = p.launch {
            x.check()?;
            s.launch = x;
        }
        if let Some(mut x) = p.wind {
            if x.len() > 60 || x.iter().any(|l| !(0.0..=60_000.0).contains(&l.alt) || !(0.0..=150.0).contains(&l.speed) || !l.from.is_finite()) {
                return Err("perfil de vento inválido".into());
            }
            x.sort_by(|a, b| a.alt.total_cmp(&b.alt));
            x.dedup_by(|a, b| a.alt == b.alt);
            s.wind = x;
            s.wind_source = "manual".into();
            s.wind_time = 0;
        }
        if let Some(x) = p.key {
            s.key = x.trim().into();
        }
        if let Some(x) = p.rotator {
            if x.on && x.addr.rsplit_once(':').is_none_or(|(_, p)| p.parse::<u16>().is_err()) {
                return Err("rotor: use IP:porta do rotctld, como 127.0.0.1:4533".into());
            }
            s.rotator = x;
        }
        *self = s;
        Ok(())
    }
}

/// Um voo no diário.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Flight {
    pub n: u32,
    /// Decolagem, ms Unix.
    pub at: u64,
    pub vehicle: String,
    pub kind: String,
    pub max_alt: f32,
    pub max_v: f32,
    pub max_g: f32,
    pub duration_s: f64,
    pub predicted_apogee: Option<f64>,
    pub landing: Option<(f64, f64)>,
    pub landing_dist: Option<f64>,
    /// "landed", "orbit" (a nave ficou em órbita), "arrived" (chegou ao destino) ou "lost".
    pub outcome: String,
    pub log_file: Option<String>,
    /// Gravação baixada da memória do veículo.
    pub onboard_file: Option<String>,
    /// Decolagem no relógio de bordo, ms: reconhece este voo na memória do veículo.
    pub liftoff_ms: u32,
    pub notes: String,
}

/// Lê um JSON; arquivo ausente vira o padrão e um estragado é guardado de lado, não apagado.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = std::fs::read_to_string(path) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|e| {
        let aside = path.with_extension("json.estragado");
        tracing::warn!("{} ilegível ({e}); guardado como {}", path.display(), aside.display());
        let _ = std::fs::rename(path, aside);
        T::default()
    })
}

/// Grava num arquivo temporário e troca: uma queda no meio não perde o que havia.
pub fn save<T: Serialize>(path: &Path, v: &T) {
    let tmp: PathBuf = path.with_extension("json.tmp");
    let r = serde_json::to_vec_pretty(v).map_err(std::io::Error::other).and_then(|b| {
        if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&tmp, b)?;
        std::fs::rename(&tmp, path)
    });
    if let Err(e) = r {
        tracing::warn!("não foi possível gravar {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remendo_tudo_ou_nada() {
        let mut s = Station::default();
        let site = Site { lat: -2.37, lon: -44.39, elev: 40.0 };
        let bad = Patch { site: Some(site), rail: Some(Rail { length_m: -1.0, tilt: 0.0, azimuth: 0.0 }), ..Default::default() };
        assert!(s.apply(bad).is_err());
        assert_eq!(s.site, None);
        let p: Patch = serde_json::from_value(json!({"site": {"lat": -2.37, "lon": -44.39, "elev": 40}, "key": " segredo ", "wind": [{"alt": 500, "speed": 5, "from": 90}, {"alt": 10, "speed": 3, "from": 80}]})).unwrap();
        s.apply(p).unwrap();
        assert_eq!((s.site, s.key.as_str(), s.wind[0].alt), (Some(site), "segredo", 10.0));
        let v = s.view();
        assert!(v.get("key").is_none() && v["has_key"] == json!(true));
        assert!(!v.to_string().contains("segredo"));
    }

    #[test]
    fn arquivo_estragado_nao_some() {
        let d = std::env::temp_dir().join(format!("boitata-estacao-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("estacao.json");
        save(&f, &Station { key: "x".into(), ..Default::default() });
        assert_eq!(load::<Station>(&f).key, "x");
        std::fs::write(&f, "{lixo").unwrap();
        assert_eq!(load::<Station>(&f), Station::default());
        assert!(d.join("estacao.json.estragado").exists());
        let _ = std::fs::remove_dir_all(d);
    }
}
