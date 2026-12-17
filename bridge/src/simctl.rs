//! Controles do simulador: o relógio, a velocidade, as falhas e o piloto automático.
//!
//! Vão pelo mesmo caminho do rádio, em pacotes só deles, e a ponte só os aceita desta máquina ou de
//! uma gravação: um rádio de verdade não mexe no relógio da estação. O conteúdo é JSON em pedaços.

use crate::profile::{Burn, FlightPlan};
use crate::score::Score;
use crate::simulator::Fail;
use boitata_core::frame::Packet;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub const TM_SIM: u16 = 0x300;
pub const TC_SIM: u16 = 0x030;
const PART: usize = 120;

/// O que o simulador conta de si, algumas vezes por segundo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SimState {
    /// Muda a cada recomeço: a estação esquece o voo anterior.
    pub run: u32,
    pub scenario: Option<String>,
    /// Hora no mundo simulado, ms Unix.
    pub epoch: f64,
    /// Segundos simulados por segundo, agora.
    pub rate: f64,
    /// A pedida; 0 = automática.
    pub speed: f64,
    pub paused: bool,
    pub fails: Vec<Fail>,
    /// De onde sopra, graus, e m/s.
    pub wind: (f64, f64),
    /// Missão espacial: em que pé está (`None` = foguete ou balão).
    pub mission: Option<MissionState>,
}

/// Como a câmera do porto vê a estação de verdade, mesmo com o sensor medindo torto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub on: bool,
    /// Do anel da nave ao porto, m, nos eixos do porto.
    pub pos: [f64; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MissionState {
    /// pad, climb, cruise, done ou failed.
    pub status: String,
    pub autopilot: bool,
    /// Rede de estações em volta da Terra: contato sempre, menos atrás do destino.
    pub network: bool,
    pub contact: bool,
    pub burning: bool,
    /// Hora de lançar, e a partir de quando ela foi procurada.
    pub window: f64,
    pub from: f64,
    /// Próxima queima ou conferência da rota.
    pub next: Option<f64>,
    /// m/s que ainda dá.
    pub dv: f64,
    /// Muda quando o plano muda.
    pub rev: u32,
    pub plan: Option<FlightPlan>,
    /// Parte do voo: climb, cruise, chase, approach, docked, home, entry ou landing.
    pub phase: String,
    /// Onde está a estação a alcançar, km e km/s, na hora `epoch`.
    pub station: Option<crate::astro::State>,
    pub camera: Option<Camera>,
    /// Grupo de propulsores fechado (0, nenhum) e sensor reserva em uso.
    pub closed: u8,
    pub reserve: bool,
    /// Área de pouso escolhida, e a queima que leva até ela: hora do meio e m/s.
    pub zone: Option<String>,
    pub brake: Option<(f64, f64)>,
    pub score: Option<Score>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimCommand {
    Speed(f64),
    Pause(bool),
    Fails(Vec<Fail>),
    Wind(f64, f64),
    /// Recomeça do zero; com um nome, noutro cenário.
    Restart(Option<String>),
    /// Vai até pouco antes do próximo acontecimento.
    Skip,
    Autopilot(bool),
    Network(bool),
    /// Queimas pedidas pela estação: o piloto automático sai.
    Plan(Vec<Burn>),
}

/// Corta a mensagem em pacotes: número dela, pedaço, total e texto.
pub fn pack(m: &impl Serialize, tc: bool, n: &mut u8) -> Vec<Packet> {
    let text = serde_json::to_vec(m).unwrap_or_default();
    let parts: Vec<_> = text.chunks(PART).collect();
    if parts.len() > 255 {
        return vec![];
    }
    *n = n.wrapping_add(1);
    let apid = if tc { TC_SIM } else { TM_SIM };
    parts.iter().enumerate().filter_map(|(i, p)| Packet::new(tc, apid, i as u16, &[&[*n, i as u8, parts.len() as u8], *p].concat())).collect()
}

/// Junta os pedaços de volta. Faltando um, a mensagem inteira se perde: a próxima já vem.
#[derive(Default)]
pub struct Joiner {
    n: u8,
    next: usize,
    text: Vec<u8>,
}

impl Joiner {
    pub fn push<T: DeserializeOwned>(&mut self, p: &Packet) -> Option<T> {
        let [n, i, total, text @ ..] = p.payload.as_slice() else { return None };
        if *i == 0 {
            (self.n, self.next) = (*n, 0);
            self.text.clear();
        }
        if *n != self.n || *i as usize != self.next {
            self.next = usize::MAX;
            return None;
        }
        self.text.extend_from_slice(text);
        self.next += 1;
        (self.next == *total as usize).then(|| serde_json::from_slice(&self.text).ok()).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vai_e_volta_em_pedacos() {
        let plan = FlightPlan { t0: 1.5, r: [7000.0, 1.0, 2.0], v: [0.0; 3], nodes: vec![Burn { t: 1e12, dv: [1.25, -2.0, 0.0] }; 12] };
        let s = SimState { scenario: Some("lua".into()), fails: vec![Fail::Radio], mission: Some(MissionState { plan: Some(plan), ..Default::default() }), ..Default::default() };
        let (mut n, mut j) = (0, Joiner::default());
        let a = pack(&s, false, &mut n);
        assert!(a.len() > 3 && a.iter().all(|p| p.apid == TM_SIM));
        let got: Vec<SimState> = a.iter().filter_map(|p| j.push(p)).collect();
        assert_eq!(got, [s.clone()]);
        // Um pedaço perdido estraga só a mensagem dele.
        let b = pack(&s, false, &mut n);
        assert!(b.iter().enumerate().filter(|(i, _)| *i != 1).all(|(_, p)| j.push::<SimState>(p).is_none()));
        assert!(pack(&s, false, &mut n).iter().any(|p| j.push::<SimState>(p).is_some()));
        let c = pack(&SimCommand::Restart(None), true, &mut n);
        assert_eq!(j.push::<SimCommand>(&c[0]), Some(SimCommand::Restart(None)));
    }
}
