//! Cenários de treino: lugar, veículo, vento e o que vai dar errado. O nome e a explicação de cada
//! um ficam na interface.

use crate::planner::Site;
use crate::profile::{presets, Profile};
use crate::simulator::{Fail, Start};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Scenario {
    pub id: &'static str,
    /// Grupo na lista: foguete, falha, balao ou espaco.
    pub group: &'static str,
    pub preset: &'static str,
    pub place: &'static str,
    pub site: Site,
    /// De onde sopra, graus, e m/s.
    pub wind: (f64, f64),
    /// Inclinação da rampa e para onde, graus.
    pub rail: (f64, f64),
    pub fails: Vec<Fail>,
    /// Sorteia a falha a cada vez, e a estação não conta qual é.
    pub surprise: bool,
    /// Velocidade do tempo; 0 = automática.
    pub speed: f64,
    /// De onde a nave começa.
    pub from: Start,
}

impl Scenario {
    pub fn profile(&self) -> Profile {
        presets().into_iter().find(|p| p.0 == self.preset).expect("perfil do cenário").1
    }
}

pub fn find(id: &str) -> Option<Scenario> {
    scenarios().into_iter().find(|s| s.id == id)
}

pub fn scenarios() -> Vec<Scenario> {
    let at = |lat, lon, elev| Site { lat, lon, elev };
    let cla = ("Alcântara, MA", at(-2.3733, -44.3964, 40.0));
    let clbi = ("Barreira do Inferno, RN", at(-5.9236, -35.1614, 45.0));
    let serrado = ("Campo aberto, GO", at(-15.8750, -49.2300, 780.0));
    let cape = ("Cabo Canaveral, EUA", at(28.5623, -80.5774, 3.0));
    let s = |id, group, preset, (place, site): (&'static str, Site), wind, rail, fails: &[Fail], speed| Scenario { id, group, preset, place, site, wind, rail, fails: fails.to_vec(), surprise: false, speed, from: Start::Normal };
    let iss = ("Órbita baixa, 420 km", cape.1);
    let calm = (90.0, 3.0);
    let up = (0.0, 0.0);
    vec![
        s("primeiro", "foguete", "iniciante", serrado, (70.0, 2.0), (3.0, 70.0), &[], 1.0),
        s("competicao", "foguete", "universitario", serrado, calm, (5.0, 90.0), &[], 1.0),
        s("vento", "foguete", "alta_potencia", serrado, (120.0, 8.0), (5.0, 120.0), &[], 1.0),
        s("dois_estagios", "foguete", "dois_estagios", serrado, calm, (4.0, 90.0), &[], 1.0),
        s("sondagem", "foguete", "sondagem", clbi, (110.0, 5.0), (5.0, 80.0), &[], 2.0),
        s("sem_piloto", "falha", "alta_potencia", serrado, calm, (4.0, 90.0), &[Fail::Drogue], 1.0),
        s("sem_radio", "falha", "alta_potencia", serrado, calm, (4.0, 90.0), &[Fail::Radio], 1.0),
        s("reinicio", "falha", "universitario", serrado, calm, (4.0, 90.0), &[Fail::Reset], 1.0),
        s("nao_acende", "falha", "alta_potencia", serrado, calm, (4.0, 90.0), &[Fail::Ignition], 1.0),
        Scenario { surprise: true, ..s("surpresa", "falha", "universitario", serrado, (100.0, 4.0), (4.0, 100.0), &[], 1.0) },
        s("balao", "balao", "balao", serrado, (90.0, 3.0), up, &[], 20.0),
        s("balao_jato", "balao", "balao", ("Campo aberto, RS", at(-29.7000, -53.7000, 110.0)), (280.0, 9.0), up, &[], 20.0),
        s("cubesat", "espaco", "nave", cla, calm, up, &[], 0.0),
        s("observacao", "espaco", "observacao", cla, calm, up, &[], 0.0),
        s("motor_a_menos", "espaco", "observacao", cla, calm, up, &[Fail::Engine], 0.0),
        s("tripulada", "espaco", "capsula", cape, calm, up, &[], 0.0),
        Scenario { from: Start::Near, ..s("acoplagem", "espaco", "capsula", iss, calm, up, &[], 1.0) },
        Scenario { from: Start::Near, surprise: true, ..s("acoplagem_falhas", "espaco", "capsula", iss, calm, up, &[], 1.0) },
        Scenario { from: Start::Docked, ..s("volta", "espaco", "capsula", iss, (90.0, 5.0), up, &[], 0.0) },
        Scenario { from: Start::Moon, ..s("pouso_lua", "espaco", "modulo_lunar", ("Lua, a 15 km do chão", cape.1), calm, up, &[], 0.0) },
        s("geo", "espaco", "geo", cla, calm, up, &[], 0.0),
        s("lua_passagem", "espaco", "lua_passagem", cape, calm, up, &[], 0.0),
        s("lua", "espaco", "lua", cla, calm, up, &[], 0.0),
        s("lua_falha", "espaco", "lua", cape, calm, up, &[Fail::Burn], 0.0),
        s("marte", "espaco", "marte", cape, calm, up, &[], 0.0),
        s("venus", "espaco", "venus", cape, calm, up, &[], 0.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cenarios_completos() {
        let all = scenarios();
        for s in &all {
            let p = s.profile();
            assert!(p.check().is_ok() && (s.group == "espaco" && s.from != Start::Moon) == p.space.launcher.is_some(), "{}", s.id);
            assert_eq!(all.iter().filter(|x| x.id == s.id).count(), 1);
        }
        // A tela Conectar mostra a lista antes de haver ponte, de um arquivo dela.
        let web: serde_json::Value = serde_json::from_str(include_str!("../../gcs-web/src/assets/scenarios.json")).unwrap();
        let want: Vec<_> = all.iter().map(|s| serde_json::json!({"id": s.id, "group": s.group, "preset": s.preset, "place": s.place})).collect();
        assert_eq!(web, serde_json::json!(want));
    }
}
