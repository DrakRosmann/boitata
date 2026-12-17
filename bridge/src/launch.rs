//! Contagem regressiva: critérios, votação, esperas e ignição.
//!
//! A contagem só manda na caixa de ignição, que tem as próprias travas (`boitata_core::pad`).
//! Aqui nada fala com o rádio: a entrada são as condições de agora e a saída, ações a fazer.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ignition {
    /// A estação arma e aciona a caixa de ignição da Boitatá.
    PadBox,
    /// Alguém aperta o botão de um controlador de lançamento à parte; a contagem só marca o tempo.
    Manual,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub ignition: Ignition,
    /// Duração da contagem, s.
    pub count_s: u32,
    /// Esperas programadas, em segundos antes do T-0.
    pub holds: Vec<u32>,
    pub max_wind: f64,
    pub max_gust: f64,
    pub min_sats: u8,
    /// Só conta com o computador de bordo gravando (desligue se o seu não grava).
    pub require_log: bool,
    /// Raio da área de segurança, m: 95% dos pousos previstos têm de caber (0 = não confere).
    pub safe_radius: f64,
    /// A queda sem paraquedas também tem de caber nela.
    pub safe_ballistic: bool,
    pub checklist: Vec<String>,
    pub polls: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect();
        Config {
            ignition: Ignition::PadBox,
            count_s: 600,
            holds: vec![60],
            max_wind: 9.0,
            max_gust: 12.0,
            min_sats: 6,
            require_log: true,
            safe_radius: 0.0,
            safe_ballistic: true,
            checklist: s(&[
                "Autorização do local e do espaço aéreo em dia",
                "Área de segurança livre de pessoas",
                "Paraquedas dobrados e proteção no lugar",
                "Motor instalado e retenção conferida",
                "Computador de bordo ligado e gravando",
                "Foguete na rampa, trilho destravado",
                "Ignitor instalado por último, só com quem é preciso na rampa",
                "Extintor e primeiros socorros à mão",
            ]),
            polls: s(&["Segurança", "Propulsão", "Recuperação", "Telemetria", "Lançamento"]),
        }
    }
}

impl Config {
    pub fn check(&self) -> Result<(), String> {
        if !(10..=86_400).contains(&self.count_s) {
            return Err("contagem: use de 10 s a 24 h".into());
        }
        if self.holds.len() > 10 || self.checklist.len() > 60 || self.polls.len() > 16 {
            return Err("contagem: itens demais".into());
        }
        if self.checklist.iter().chain(&self.polls).any(|s| s.trim().is_empty() || s.len() > 200) {
            return Err("contagem: item vazio ou longo demais".into());
        }
        if [self.max_wind, self.max_gust, self.safe_radius].iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err("contagem: limite inválido".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Counting,
    Hold,
    /// Passou do T-0, esperando a decolagem.
    Ignition,
    Flight,
    /// Não decolou: ninguém se aproxima até `safe_at`.
    Misfire,
}

/// O que a estação mede agora. `None` = não dá para saber (não segura a contagem).
#[derive(Clone, Debug, Default)]
pub struct Cond {
    /// Foguete com paraquedas: recuperação pronta e rampa quase em pé.
    pub rocket: bool,
    /// Acende pela caixa de ignição.
    pub pad: bool,
    pub connected: bool,
    pub sensors: bool,
    pub gps_sats: Option<u8>,
    pub batt_ok: bool,
    pub logging: bool,
    pub ready: bool,
    pub tilt: f64,
    pub armed: bool,
    pub lifted: bool,
    pub pad_link: bool,
    pub pad_key: bool,
    pub pad_cont: bool,
    pub pad_armed: bool,
    pub wind: Option<f64>,
    pub gust: Option<f64>,
    /// Raio que contém 95% dos pousos previstos, a partir da rampa.
    pub range: Option<f64>,
    pub ui: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Criterion {
    pub id: &'static str,
    pub ok: bool,
    pub value: Option<f64>,
    pub limit: Option<f64>,
    /// Passa a segurar a contagem a partir deste instante, em segundos antes do T-0.
    pub from: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    PadArm,
    PadFire,
    PadDisarm,
}

/// Contagem final: daqui em diante qualquer espera desarma a caixa.
const TERMINAL_S: f64 = 10.0;
/// Depois de uma espera na contagem final, recomeça daqui.
const RECYCLE_S: f64 = 30.0;
const MISFIRE_SAFE_MS: u64 = 60_000;

pub struct Launch {
    pub phase: Phase,
    /// Instante do T-0 (Unix, ms) enquanto conta.
    t0: Option<u64>,
    /// Quanto falta, parado numa espera.
    left: f64,
    reason: String,
    done: Vec<bool>,
    votes: BTreeMap<String, bool>,
    held: Vec<u32>,
    arm_sent: bool,
    safe_at: u64,
    no_ui_since: Option<u64>,
}

impl Default for Launch {
    fn default() -> Self {
        Launch { phase: Phase::Idle, t0: None, left: 0.0, reason: String::new(), done: vec![], votes: BTreeMap::new(), held: vec![], arm_sent: false, safe_at: 0, no_ui_since: None }
    }
}

impl Launch {
    pub fn criteria(&self, cfg: &Config, c: &Cond) -> Vec<Criterion> {
        let mut v = vec![];
        let mut add = |id, ok, value: Option<f64>, limit: Option<f64>, from| v.push(Criterion { id, ok, value, limit, from });
        let always = u32::MAX;
        add("link", c.connected, None, None, always);
        add("sensors", c.sensors, None, None, always);
        add("battery", c.batt_ok, None, None, always);
        let sats = c.gps_sats.unwrap_or(0);
        add("gps", sats >= cfg.min_sats, Some(sats as f64), Some(cfg.min_sats as f64), 120);
        if cfg.require_log {
            add("logging", c.logging, None, None, 120);
        }
        if let Some(w) = c.wind {
            add("wind", w <= cfg.max_wind, Some(w), Some(cfg.max_wind), 300);
        }
        if let Some(g) = c.gust {
            add("gust", g <= cfg.max_gust, Some(g), Some(cfg.max_gust), 300);
        }
        if cfg.safe_radius > 0.0 {
            add("area", c.range.is_some_and(|r| r <= cfg.safe_radius), c.range, Some(cfg.safe_radius), 300);
        }
        let n = cfg.checklist.len();
        let done = self.done.iter().take(n).filter(|d| **d).count();
        add("checklist", done == n, Some(done as f64), Some(n as f64), 60);
        let go = cfg.polls.iter().filter(|p| self.votes.get(*p) == Some(&true)).count();
        add("poll", go == cfg.polls.len(), Some(go as f64), Some(cfg.polls.len() as f64), 60);
        if c.rocket {
            add("recovery", c.ready, None, None, 120);
            add("tilt", c.tilt <= 20.0, Some(c.tilt), Some(20.0), 120);
        }
        add("armed", c.armed, None, None, 30);
        if c.pad && cfg.ignition == Ignition::PadBox {
            add("pad_link", c.pad_link, None, None, 120);
            add("pad_key", c.pad_key, None, None, 30);
            add("pad_continuity", c.pad_cont, None, None, 30);
            add("pad_armed", c.pad_armed, None, None, 5);
        }
        v
    }

    /// Segundos até o T-0 (negativo depois dele).
    pub fn left(&self, now: u64) -> f64 {
        match self.t0 {
            Some(t0) => (t0 as f64 - now as f64) / 1000.0,
            None => self.left,
        }
    }

    pub fn start(&mut self, cfg: &Config, c: &Cond, now: u64) -> Result<(), String> {
        if !c.connected {
            return Err("sem telemetria do veículo".into());
        }
        if matches!(self.phase, Phase::Counting | Phase::Ignition) {
            return Err("a contagem já está correndo".into());
        }
        if self.phase == Phase::Hold {
            return self.resume(cfg, c, now);
        }
        if self.phase == Phase::Misfire && now < self.safe_at {
            return Err("falha de ignição: espere o tempo de segurança".into());
        }
        if c.lifted {
            return Err("o veículo está em voo".into());
        }
        self.held.clear();
        self.arm_sent = false;
        self.t0 = Some(now + cfg.count_s as u64 * 1000);
        self.phase = Phase::Counting;
        self.reason.clear();
        Ok(())
    }

    /// Para o relógio. Na contagem final, desarma a caixa.
    pub fn hold(&mut self, why: &str, now: u64) -> Vec<Action> {
        if self.phase != Phase::Counting {
            return vec![];
        }
        self.left = self.left(now).max(0.0);
        let mut acts = vec![];
        if self.arm_sent || self.left < TERMINAL_S {
            acts.push(Action::PadDisarm);
            self.arm_sent = false;
            self.left = self.left.max(RECYCLE_S);
        }
        self.t0 = None;
        self.phase = Phase::Hold;
        self.reason = why.into();
        acts
    }

    pub fn resume(&mut self, cfg: &Config, c: &Cond, now: u64) -> Result<(), String> {
        if self.phase != Phase::Hold {
            return Err("a contagem não está em espera".into());
        }
        if let Some(bad) = self.blocking(cfg, c, self.left) {
            return Err(format!("critério não atendido: {}", bad.id));
        }
        self.t0 = Some(now + (self.left * 1000.0) as u64);
        self.phase = Phase::Counting;
        self.reason.clear();
        Ok(())
    }

    /// Cancela: volta ao começo e refaz a votação.
    pub fn scrub(&mut self) -> Vec<Action> {
        *self = Launch { done: std::mem::take(&mut self.done), safe_at: self.safe_at, ..Launch::default() };
        vec![Action::PadDisarm]
    }

    pub fn check(&mut self, cfg: &Config, i: usize, on: bool) {
        self.done.resize(cfg.checklist.len(), false);
        if let Some(d) = self.done.get_mut(i) {
            *d = on;
        }
    }

    /// `None` retira o voto. Um NO-GO durante a contagem a segura na hora.
    pub fn vote(&mut self, cfg: &Config, who: &str, go: Option<bool>, now: u64) -> Vec<Action> {
        if !cfg.polls.iter().any(|p| p == who) {
            return vec![];
        }
        match go {
            Some(g) => self.votes.insert(who.into(), g),
            None => self.votes.remove(who),
        };
        if go == Some(false) { self.hold("nogo", now) } else { vec![] }
    }

    fn blocking(&self, cfg: &Config, c: &Cond, left: f64) -> Option<Criterion> {
        self.criteria(cfg, c).into_iter().find(|k| !k.ok && left <= k.from as f64)
    }

    pub fn tick(&mut self, cfg: &Config, c: &Cond, now: u64) -> Vec<Action> {
        // Decolou, com ou sem contagem.
        if c.lifted && !matches!(self.phase, Phase::Flight) {
            self.phase = Phase::Flight;
            self.t0 = None;
            self.arm_sent = false;
            return vec![];
        }
        if self.phase == Phase::Flight && !c.lifted && c.connected {
            self.scrub();
            return vec![];
        }
        self.no_ui_since = if c.ui { None } else { self.no_ui_since.or(Some(now)) };
        let left = self.left(now);
        match self.phase {
            Phase::Counting => {
                if self.no_ui_since.is_some_and(|t| now - t > 3000) {
                    return self.hold("no_ui", now);
                }
                if let Some(h) = cfg.holds.iter().find(|h| left <= **h as f64 && left > **h as f64 - 2.0 && !self.held.contains(h)).copied() {
                    self.held.push(h);
                    let a = self.hold("planned", now);
                    self.left = h as f64;
                    return a;
                }
                if let Some(b) = self.blocking(cfg, c, left) {
                    return self.hold(b.id, now);
                }
                let pad = c.pad && cfg.ignition == Ignition::PadBox;
                if pad && left <= TERMINAL_S && !self.arm_sent {
                    self.arm_sent = true;
                    return vec![Action::PadArm];
                }
                if left <= 0.0 {
                    self.phase = Phase::Ignition;
                    return if pad { vec![Action::PadFire] } else { vec![] };
                }
                vec![]
            }
            Phase::Ignition => {
                let limit = if c.pad && cfg.ignition == Ignition::PadBox { 8.0 } else { 120.0 };
                if -left > limit {
                    self.phase = Phase::Misfire;
                    self.t0 = None;
                    self.left = 0.0;
                    self.arm_sent = false;
                    self.safe_at = now + MISFIRE_SAFE_MS;
                    return vec![Action::PadDisarm];
                }
                vec![]
            }
            _ => vec![],
        }
    }

    /// A caixa precisa ouvir a estação para continuar armada.
    pub fn wants_ping(&self, now: u64) -> bool {
        matches!(self.phase, Phase::Counting) && self.left(now) < 60.0
    }

    pub fn view(&self, cfg: &Config, c: &Cond, now: u64) -> Value {
        let mut done = self.done.clone();
        done.resize(cfg.checklist.len(), false);
        json!({
            "type": "launch", "phase": self.phase, "left": self.left(now), "reason": self.reason, "done": done, "votes": self.votes,
            "criteria": self.criteria(cfg, c), "safe_in": self.safe_at.saturating_sub(now) as f64 / 1000.0, "arming": self.arm_sent,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Cond {
        Cond {
            rocket: true, pad: true, connected: true, sensors: true, gps_sats: Some(10), batt_ok: true, logging: true, ready: true, tilt: 3.0, armed: true, lifted: false,
            pad_link: true, pad_key: true, pad_cont: true, pad_armed: false, wind: Some(4.0), gust: Some(6.0), range: None, ui: true,
        }
    }
    fn ready(cfg: &Config) -> Launch {
        let mut l = Launch::default();
        for i in 0..cfg.checklist.len() {
            l.check(cfg, i, true);
        }
        for p in &cfg.polls {
            l.vote(cfg, p, Some(true), 0);
        }
        l
    }
    /// Roda a 10 Hz; a caixa obedece ao comando de armar.
    fn run(l: &mut Launch, cfg: &Config, c: &mut Cond, from: u64, secs: u64) -> Vec<(u64, Action)> {
        let mut out = vec![];
        for i in 0..secs * 10 {
            let now = from + i * 100;
            for a in l.tick(cfg, c, now) {
                c.pad_armed = a == Action::PadArm;
                out.push((now, a));
            }
        }
        out
    }

    #[test]
    fn contagem_completa() {
        let cfg = Config { count_s: 120, ..Config::default() };
        let (mut l, mut c) = (ready(&cfg), good());
        l.start(&cfg, &c, 0).unwrap();
        assert!(run(&mut l, &cfg, &mut c, 0, 100).is_empty());
        assert_eq!((l.phase, l.left, l.reason.as_str()), (Phase::Hold, 60.0, "planned"));
        l.resume(&cfg, &c, 100_000).unwrap();
        let acts = run(&mut l, &cfg, &mut c, 100_000, 61);
        assert_eq!(acts, [(150_000, Action::PadArm), (160_000, Action::PadFire)]);
        assert_eq!(l.phase, Phase::Ignition);
        c.lifted = true;
        l.tick(&cfg, &c, 161_000);
        assert_eq!(l.phase, Phase::Flight);
    }

    #[test]
    fn falha_de_ignicao() {
        let cfg = Config { count_s: 20, holds: vec![], ..Config::default() };
        let (mut l, mut c) = (ready(&cfg), good());
        l.start(&cfg, &c, 0).unwrap();
        let acts = run(&mut l, &cfg, &mut c, 0, 40);
        assert_eq!(acts.last().unwrap().1, Action::PadDisarm);
        assert_eq!(l.phase, Phase::Misfire);
        assert!(l.start(&cfg, &c, 40_000).unwrap_err().contains("segurança"));
        assert!(l.start(&cfg, &c, 100_000).is_ok());
    }

    #[test]
    fn criterio_segura_e_desarma_na_contagem_final() {
        let cfg = Config { count_s: 40, holds: vec![], ..Config::default() };
        let (mut l, mut c) = (ready(&cfg), good());
        l.start(&cfg, &c, 0).unwrap();
        run(&mut l, &cfg, &mut c, 0, 35);
        assert!(l.arm_sent);
        c.gust = Some(20.0);
        assert_eq!(l.tick(&cfg, &c, 35_100), [Action::PadDisarm]);
        assert_eq!((l.phase, l.reason.as_str(), l.left), (Phase::Hold, "gust", RECYCLE_S));
        assert!(l.resume(&cfg, &c, 36_000).is_err());
        c.gust = Some(5.0);
        assert!(l.resume(&cfg, &c, 36_000).is_ok());
    }

    #[test]
    fn nogo_sem_tela_e_itens_por_fazer() {
        let cfg = Config { count_s: 100, holds: vec![], ..Config::default() };
        let mut c = good();
        let mut l = ready(&cfg);
        l.start(&cfg, &c, 0).unwrap();
        l.vote(&cfg, "Segurança", Some(false), 1000);
        assert_eq!((l.phase, l.reason.as_str()), (Phase::Hold, "nogo"));

        let mut l = ready(&cfg);
        l.start(&cfg, &c, 0).unwrap();
        c.ui = false;
        run(&mut l, &cfg, &mut c, 0, 10);
        assert_eq!(l.reason, "no_ui");
        c.ui = true;

        let mut l = ready(&cfg);
        l.check(&cfg, 0, false);
        l.start(&cfg, &c, 0).unwrap();
        run(&mut l, &cfg, &mut c, 0, 60);
        assert_eq!((l.phase, l.reason.as_str()), (Phase::Hold, "checklist"));
        assert!((l.left - 60.0).abs() < 0.2);
    }

    #[test]
    fn ignicao_manual_e_balao_nao_tocam_na_caixa() {
        let cfg = Config { count_s: 15, holds: vec![], ignition: Ignition::Manual, ..Config::default() };
        let (mut l, mut c) = (ready(&cfg), Cond { pad_link: false, pad_key: false, pad_cont: false, ..good() });
        l.start(&cfg, &c, 0).unwrap();
        assert!(run(&mut l, &cfg, &mut c, 0, 60).is_empty());
        assert_eq!(l.phase, Phase::Ignition);

        let cfg = Config { ignition: Ignition::PadBox, ..cfg };
        let (mut l, mut c) = (ready(&cfg), Cond { rocket: false, pad: false, ready: false, tilt: 80.0, pad_link: false, ..good() });
        l.start(&cfg, &c, 0).unwrap();
        assert!(run(&mut l, &cfg, &mut c, 0, 60).is_empty());
        assert_eq!(l.phase, Phase::Ignition);
    }
}
