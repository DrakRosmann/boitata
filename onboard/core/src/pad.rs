//! Lógica da caixa de ignição, ao lado da rampa.
//!
//! Quem decide se o ignitor pode receber corrente é a caixa, não a estação: precisa da
//! chave física virada por alguém na rampa, de um comando de armar, de um de ignição pouco
//! depois, e de ouvir a estação o tempo todo. Faltou qualquer um, o relé fica aberto.

use crate::auth::{Guard, Key, Verdict};
use crate::frame::Packet;
use crate::msg::{self, flag, Ack, AckResult, Cmd, Command, PadStatus, Reason};
use heapless::Vec;

/// Sem ouvir a estação por este tempo, desarma.
pub const LINK_TIMEOUT_MS: u32 = 3000;
/// Armada sem ignição por este tempo, desarma.
pub const ARM_TIMEOUT_MS: u32 = 120_000;
/// Corrente no ignitor.
pub const FIRE_MS: u32 = 2000;

#[derive(Clone, Copy, Default)]
pub struct PadInputs {
    pub t_ms: u32,
    /// Chave física na posição "armar".
    pub key: bool,
    pub continuity: bool,
    pub batt_v: f32,
    pub wind: f32,
    pub wind_dir: f32,
    pub gust: f32,
    pub temp_c: f32,
    pub humidity: f32,
    pub pressure: f32,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct PadOutputs {
    /// Relé do ignitor.
    pub fire: bool,
    pub siren: bool,
}

pub struct PadBox {
    guard: Guard,
    armed_at: Option<u32>,
    fire_at: Option<u32>,
    fired_ms: u32,
    siren: bool,
    heard: u32,
    last_ack: Option<Ack>,
    seq: u16,
    next_tm: u32,
    key: bool,
    continuity: bool,
    now: u32,
}

impl PadBox {
    pub const fn new(key: Key, session: u32) -> Self {
        PadBox { guard: Guard::new(key, session), armed_at: None, fire_at: None, fired_ms: 0, siren: false, heard: 0, last_ack: None, seq: 0, next_tm: 0, key: false, continuity: false, now: 0 }
    }

    fn packet(&mut self, id: u16, payload: &[u8]) -> Option<Packet> {
        self.seq = self.seq.wrapping_add(1) & 0x3FFF;
        Packet::new(false, msg::TM_PAD | id, self.seq, payload)
    }

    pub fn command(&mut self, p: &Packet) -> Option<Packet> {
        if !p.tc || p.apid != msg::TC_PAD {
            return None;
        }
        let (c, signed, mac) = Command::decode(&p.payload)?;
        let ack = match self.guard.check(p.apid, c.counter, signed, mac) {
            Verdict::Rejected => return None,
            Verdict::Repeat => {
                self.heard = self.now;
                self.last_ack?
            }
            Verdict::Fresh => {
                self.heard = self.now;
                let (result, reason) = self.run(&c);
                let a = Ack { counter: c.counter, cmd: c.cmd, result: result as u8, reason: reason as u8 };
                self.last_ack = Some(a);
                a
            }
        };
        self.packet(msg::id::ACK, &ack.encode())
    }

    fn run(&mut self, c: &Command) -> (AckResult, Reason) {
        use AckResult::*;
        match Cmd::from_u8(c.cmd) {
            Some(Cmd::Ping) => (Ok, Reason::None),
            Some(Cmd::PadArm) => {
                if !self.key {
                    (Denied, Reason::KeyOff)
                } else if !self.continuity {
                    (Denied, Reason::Continuity)
                } else {
                    self.armed_at = Some(self.now);
                    self.siren = true;
                    (Ok, Reason::None)
                }
            }
            Some(Cmd::PadDisarm) => {
                self.disarm();
                (Ok, Reason::None)
            }
            Some(Cmd::PadFire) => {
                if self.armed_at.is_none() {
                    (Denied, Reason::NotArmed)
                } else if !self.continuity {
                    (Denied, Reason::Continuity)
                } else {
                    self.fire_at = Some(self.now);
                    self.fired_ms = self.now.max(1);
                    (Ok, Reason::None)
                }
            }
            Some(Cmd::PadSiren) => {
                self.siren = c.arg_u8() == Some(1);
                (Ok, Reason::None)
            }
            _ => (Unknown, Reason::None),
        }
    }

    fn disarm(&mut self) {
        self.armed_at = None;
        self.fire_at = None;
        self.siren = false;
    }

    /// Chamar a pelo menos 20 Hz.
    pub fn step(&mut self, i: &PadInputs, tx: &mut Vec<Packet, 4>) -> PadOutputs {
        self.now = i.t_ms;
        self.key = i.key;
        self.continuity = i.continuity;
        if let Some(t) = self.armed_at {
            let silent = i.t_ms.wrapping_sub(self.heard) > LINK_TIMEOUT_MS;
            let old = self.fire_at.is_none() && i.t_ms.wrapping_sub(t) > ARM_TIMEOUT_MS;
            if !i.key || silent || old {
                self.disarm();
            }
        }
        if let Some(t) = self.fire_at
            && i.t_ms.wrapping_sub(t) >= FIRE_MS
        {
            self.disarm();
        }
        let out = PadOutputs { fire: self.fire_at.is_some() && self.armed_at.is_some() && i.key, siren: self.siren };
        if i.t_ms >= self.next_tm {
            self.next_tm = i.t_ms + 500;
            let f = |on: bool, b: u16| if on { b } else { 0 };
            let s = PadStatus {
                t_ms: i.t_ms,
                flags: f(i.key, flag::PAD_KEY) | f(self.armed_at.is_some(), flag::PAD_ARMED) | f(i.continuity, flag::PAD_CONT) | f(self.siren, flag::PAD_SIREN) | f(out.fire, flag::PAD_FIRING) | f(self.fired_ms != 0, flag::PAD_FIRED),
                batt_mv: (i.batt_v * 1000.0) as u16,
                wind: i.wind,
                wind_dir: i.wind_dir as u16,
                gust: i.gust,
                temp_c: i.temp_c,
                humidity: i.humidity as u8,
                pressure: i.pressure,
                fired_ms: self.fired_ms,
                session: self.guard.session,
            };
            if let Some(p) = self.packet(msg::id::PAD, &s.encode()) {
                let _ = tx.push(p);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::DEFAULT_KEY;

    struct Bench {
        b: PadBox,
        i: PadInputs,
        n: u32,
    }
    impl Bench {
        fn new() -> Self {
            let mut s = Bench { b: PadBox::new(DEFAULT_KEY, 1), i: PadInputs { key: true, continuity: true, ..Default::default() }, n: 0 };
            s.run(100);
            s
        }
        fn run(&mut self, ms: u32) -> PadOutputs {
            let mut out = PadOutputs::default();
            for _ in 0..ms / 50 {
                self.i.t_ms += 50;
                out = self.b.step(&self.i, &mut Vec::new());
            }
            out
        }
        fn cmd(&mut self, c: Cmd) -> (u8, u8) {
            self.n += 1;
            let payload = Command { cmd: c as u8, counter: self.n, args: Vec::new() }.encode(&DEFAULT_KEY, msg::TC_PAD, 1);
            let p = self.b.command(&Packet::new(true, msg::TC_PAD, 0, &payload).unwrap()).unwrap();
            let a = Ack::decode(&p.payload).unwrap();
            (a.result, a.reason)
        }
        /// Espera com a estação mandando sinal de vida.
        fn wait(&mut self, ms: u32) -> PadOutputs {
            let mut o = PadOutputs::default();
            for _ in 0..ms / 1000 {
                self.cmd(Cmd::Ping);
                o = self.run(1000);
            }
            o
        }
    }
    const OK: (u8, u8) = (0, 0);

    #[test]
    fn sequencia_normal() {
        let mut s = Bench::new();
        assert_eq!(s.cmd(Cmd::PadArm), OK);
        assert_eq!(s.wait(10_000), PadOutputs { fire: false, siren: true });
        assert_eq!(s.cmd(Cmd::PadFire), OK);
        assert!(s.run(1000).fire);
        assert_eq!(s.run(1500), PadOutputs::default());
        // Depois do pulso está desarmada.
        assert_eq!(s.cmd(Cmd::PadFire), (AckResult::Denied as u8, Reason::NotArmed as u8));
    }

    #[test]
    fn nunca_acende_sem_chave_ou_armar() {
        let mut s = Bench::new();
        assert_eq!(s.cmd(Cmd::PadFire), (1, Reason::NotArmed as u8));
        s.i.key = false;
        s.run(50);
        assert_eq!(s.cmd(Cmd::PadArm), (1, Reason::KeyOff as u8));
        s.i.key = true;
        s.i.continuity = false;
        s.run(50);
        assert_eq!(s.cmd(Cmd::PadArm), (1, Reason::Continuity as u8));
        assert!(!s.run(5000).fire);
    }

    #[test]
    fn tirar_a_chave_corta_na_hora() {
        let mut s = Bench::new();
        s.cmd(Cmd::PadArm);
        s.cmd(Cmd::PadFire);
        assert!(s.run(100).fire);
        s.i.key = false;
        assert!(!s.run(50).fire);
        s.i.key = true;
        assert!(!s.run(100).fire, "voltar a chave não pode reacender");
    }

    #[test]
    fn desarma_sem_estacao_ou_parada() {
        let mut s = Bench::new();
        s.cmd(Cmd::PadArm);
        s.run(LINK_TIMEOUT_MS + 200);
        assert_eq!(s.cmd(Cmd::PadFire), (1, Reason::NotArmed as u8));
        s.cmd(Cmd::PadArm);
        s.wait(ARM_TIMEOUT_MS + 2000);
        assert_eq!(s.cmd(Cmd::PadFire), (1, Reason::NotArmed as u8));
    }

    #[test]
    fn repetir_o_comando_nao_acende_de_novo() {
        let mut s = Bench::new();
        s.cmd(Cmd::PadArm);
        s.cmd(Cmd::PadFire);
        s.run(3000);
        s.n -= 1; // a estação não ouviu a confirmação e repete com o mesmo contador
        assert_eq!(s.cmd(Cmd::PadFire), OK);
        assert!(!s.run(100).fire);
    }
}
