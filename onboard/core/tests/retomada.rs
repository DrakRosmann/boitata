//! Reinício no meio do voo, de propósito e em cada fase, com a foto guardada como a placa guarda.
use boitata_core::{
    auth::DEFAULT_KEY,
    fc::{FlightComputer, Sensors, TxQueue},
    frame::Packet,
    msg::{self, Class, Cmd, Command, Event, EventCode, State},
    resume::{Snapshot, SIZE},
    G0,
};

fn pressure(h: f32) -> f32 {
    101_325.0 * (1.0 - h / 44_330.77).powf(5.255_88)
}

/// 3 s de motor, subida livre, piloto a 20 m/s e principal a 6 m/s abaixo de 200 m.
struct Voo {
    t: f32,
    h: f32,
    v: f32,
    aberto: [bool; 2],
    /// Chave do paraquedas que nunca confirma.
    sem_chave: bool,
    baro: bool,
}

impl Voo {
    fn sensores(&mut self, ms: u32) -> Sensors {
        let dt = 0.01;
        self.t += dt;
        let t = self.t - 5.0;
        let a = if t < 0.0 || (self.h <= 0.0 && t > 3.0) { self.v = 0.0; 0.0 } else if t < 3.0 { 60.0 } else if self.aberto[1] { (-6.0 - self.v) * 3.0 } else if self.aberto[0] { (-20.0 - self.v) * 2.0 } else { -G0 };
        self.v += a * dt;
        self.h = (self.h + self.v * dt).max(0.0);
        Sensors {
            t_ms: ms, acc: Some([a + G0, 0.0, 0.0]), gyro: Some([0.0; 3]), pressure: self.baro.then(|| pressure(self.h)), batt_v: 8.0,
            ready: self.aberto.map(|a| !a), opened: self.aberto.map(|a| a && !self.sem_chave), ..Default::default()
        }
    }
}

struct Fim {
    eventos: Vec<(EventCode, f32)>,
    pouso_v: f32,
    pulsos: [u32; 2],
    fc: FlightComputer,
}

/// Voa reiniciando nos instantes `quedas` (s depois de ligar), parado 0,4 s a cada vez.
fn voar(quedas: &[f32], mut voo: Voo) -> Fim {
    let mut fc = FlightComputer::new(Class::Rocket, DEFAULT_KEY, 1);
    let mut tx = TxQueue::new();
    let mut foto: Option<[u8; SIZE]> = None;
    let mut f = Fim { eventos: vec![], pouso_v: 0.0, pulsos: [0; 2], fc: FlightComputer::new(Class::Rocket, DEFAULT_KEY, 1) };
    let (mut boot, mut i, mut quedas, mut antes) = (0u32, 0u32, quedas.iter().peekable(), [false; 2]);
    while i < 60_000 && fc.state != State::Landed {
        i += 1;
        let s = voo.sensores((i - boot) * 10);
        if quedas.peek().is_some_and(|q| voo.t >= **q) {
            quedas.next();
            for _ in 0..40 {
                voo.sensores(0);
                i += 1;
            }
            boot = i;
            fc = FlightComputer::new(Class::Rocket, DEFAULT_KEY, 2);
            if let Some(s) = foto.as_ref().and_then(Snapshot::decode) {
                fc.wake(s, true);
            }
            antes = [false; 2];
            continue;
        }
        if i == 300 {
            let c = Command { cmd: Cmd::Arm as u8, counter: 1, args: Default::default() };
            fc.command(&Packet::new(true, msg::TC_VEHICLE, 1, &c.encode(&DEFAULT_KEY, msg::TC_VEHICLE, 1)).unwrap(), &mut tx);
            assert_eq!(fc.state, State::Armed);
        }
        let out = fc.step(&s, &mut tx);
        tx.clear();
        foto = fc.snapshot().map(|s| s.encode());
        for ch in 0..2 {
            voo.aberto[ch] |= out.deploy[ch];
            f.pulsos[ch] += (out.deploy[ch] && !antes[ch]) as u32;
            antes[ch] = out.deploy[ch];
        }
        while let Some(p) = fc.journal.pop_front() {
            if p.apid & 0xFF == msg::id::EVENT {
                let e = Event::decode(&p.payload).unwrap();
                f.eventos.push((EventCode::from_u8(e.code).unwrap(), voo.h));
            }
        }
        if voo.h > 0.5 {
            f.pouso_v = -voo.v;
        }
    }
    f.fc = fc;
    f
}

fn foguete() -> Voo {
    Voo { t: 0.0, h: 0.0, v: 0.0, aberto: [false; 2], sem_chave: false, baro: true }
}

fn tem(f: &Fim, c: EventCode) -> bool {
    f.eventos.iter().any(|e| e.0 == c)
}

#[test]
fn reinicio_em_qualquer_fase_ainda_abre_os_dois() {
    let normal = voar(&[], foguete());
    assert!(!tem(&normal, EventCode::Resumed) && normal.pouso_v < 7.0);
    // Da decolagem (5 s) ao principal: de meio em meio segundo.
    for k in 10..120 {
        let t = k as f32 / 2.0;
        let f = voar(&[t], foguete());
        assert_eq!(f.fc.state, State::Landed, "queda em {t} s");
        assert!(f.pouso_v < 7.0, "queda em {t} s: pousou a {:.1} m/s, {:?}", f.pouso_v, f.eventos);
        assert_eq!(f.pulsos, [1, 1], "queda em {t} s: {:?}", f.eventos);
        if t > 5.5 {
            let apogeu = normal.fc.max_alt;
            assert!((f.fc.max_alt - apogeu).abs() < 15.0, "queda em {t} s: máximo {} em vez de {apogeu}", f.fc.max_alt);
        }
    }
}

#[test]
fn tres_reinicios_seguidos() {
    let f = voar(&[6.0, 12.0, 25.0], foguete());
    assert_eq!(f.eventos.iter().filter(|e| e.0 == EventCode::Resumed).count(), 3);
    assert!(f.pouso_v < 7.0 && f.fc.resumes == 3);
}

#[test]
fn pulso_cortado_e_repetido_mas_nao_para_sempre() {
    // Sem a chave de confirmação não se sabe se abriu: repete, até três vezes.
    let normal = voar(&[], Voo { sem_chave: true, ..foguete() });
    assert_eq!(normal.pulsos, [1, 1]);
    // Já no piloto, caindo a 20 m/s.
    let quedas: Vec<f32> = (0..6).map(|k| 30.0 + 3.0 * k as f32).collect();
    let f = voar(&quedas, Voo { sem_chave: true, ..foguete() });
    assert_eq!(f.pulsos[0], 1 + 3, "{:?}", f.eventos);
    assert!(f.pouso_v < 7.0);
}

#[test]
fn foto_velha_na_bancada_nao_vale() {
    let mut s = None;
    let mut fc = FlightComputer::new(Class::Rocket, DEFAULT_KEY, 1);
    let mut tx = TxQueue::new();
    for (state, warm) in [(State::Boost, false), (State::Ballistic, true), (State::Drogue, false), (State::Armed, true)] {
        let foto = Snapshot {
            class: Class::Rocket, state, stage: 1, commanded: [true, false], confirmed: [false; 2], resumes: 0, event_n: 7, t_ms: 90_000, t_liftoff: 80_000,
            t_apogee: None, p0: 101_325.0, gps_alt0: 0.0, h: 900.0, v: -20.0, max_alt: 1000.0, max_vel: 100.0, max_acc: 90.0,
        };
        fc = FlightComputer::new(Class::Rocket, DEFAULT_KEY, 1);
        fc.wake(foto, warm);
        // Noutro dia, com outra pressão: a altura diz 700 m, mas nada se mexe.
        for i in 0..2000u32 {
            let x = Sensors { t_ms: i * 10, acc: Some([G0, 0.0, 0.0]), gyro: Some([0.0; 3]), pressure: Some(93_000.0 + (i % 7) as f32), batt_v: 8.0, ready: [true; 2], ..Default::default() };
            let out = fc.step(&x, &mut tx);
            assert_eq!(out.deploy, [false; 2], "{state:?}: abriu na bancada");
            s = fc.snapshot();
        }
        assert_eq!(fc.state, State::Ground, "{state:?}");
        // Pronto para o próximo voo, e falando com a estação.
        assert!(s.is_none() && tx.iter().any(|p| msg::Nav::decode(&p.payload).is_some()));
        tx.clear();
        assert!(fc.alt().abs() < 2.0 && fc.status().t_ms < 21_000);
    }
    assert_eq!(fc.resumes, 0);
}

#[test]
fn sem_barometro_acredita_na_foto_se_a_energia_nao_faltou() {
    for warm in [true, false] {
        let foto = Snapshot {
            class: Class::Rocket, state: State::Coast, stage: 1, commanded: [false; 2], confirmed: [false; 2], resumes: 0, event_n: 3, t_ms: 20_000, t_liftoff: 10_000,
            t_apogee: None, p0: 101_325.0, gps_alt0: 0.0, h: 900.0, v: 50.0, max_alt: 900.0, max_vel: 100.0, max_acc: 90.0,
        };
        let mut fc = FlightComputer::new(Class::Rocket, DEFAULT_KEY, 1);
        fc.wake(foto, warm);
        let mut tx = TxQueue::new();
        let mut abriu = false;
        for i in 0..1500u32 {
            // Subida livre: o acelerômetro não sente nada.
            abriu |= fc.step(&Sensors { t_ms: i * 10, acc: Some([0.0; 3]), gyro: Some([0.0; 3]), batt_v: 8.0, ready: [true; 2], ..Default::default() }, &mut tx).deploy[0];
            tx.clear();
        }
        assert_eq!(abriu, warm);
    }
}
