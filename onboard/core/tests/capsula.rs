//! A cápsula voltando: o computador de bordo reconhece a atmosfera, abre os paraquedas na altura
//! certa e recusa abrir na hora errada.
use boitata_core::{
    auth,
    fc::{FlightComputer, Gps, Guide, Outputs, Sensors, TxQueue},
    frame::Packet,
    msg::{self, Attitude, Class, Cmd, Command, Equipment, State},
    params,
};

struct Bench {
    fc: FlightComputer,
    tx: TxQueue,
    t: u32,
    n: u32,
    ready: bool,
}

impl Bench {
    fn new() -> Self {
        let mut fc = FlightComputer::new(Class::Spacecraft, auth::key_from_phrase("capsula"), 9);
        fc.params.set(params::DROGUE_ALT, 5500.0);
        fc.params.set(params::MAIN_ALT, 1800.0);
        Bench { fc, tx: TxQueue::new(), t: 0, n: 0, ready: true }
    }
    /// Um passo de 100 ms na altura `h`, com velocidade vertical `v`.
    fn step(&mut self, h: f32, v: f32) -> Outputs {
        self.t += 100;
        let gps = Gps { fix: 3, sats: 11, alt_msl: h, vu: v, ..Default::default() };
        let s = Sensors { t_ms: self.t, gps: Some(gps), batt_v: 8.0, ready: [self.ready; 2], attitude: Some(Attitude::default()), ..Default::default() };
        self.tx.clear();
        self.fc.step(&s, &mut self.tx)
    }
    /// Desce de `from` a `to` e conta onde cada paraquedas foi comandado.
    fn fall(&mut self, from: f32, to: f32, v: f32) -> [Option<f32>; 2] {
        let (mut h, mut at) = (from, [None; 2]);
        while h > to {
            let o = self.step(h, -v);
            for ch in 0..2 {
                if o.deploy[ch] {
                    at[ch].get_or_insert(h);
                }
            }
            h -= v * 0.1;
        }
        at
    }
    fn send(&mut self, cmd: Cmd, args: &[u8]) -> bool {
        self.n += 1;
        let c = Command { cmd: cmd as u8, counter: self.n, args: args.iter().copied().collect() };
        let before = self.fc.state;
        self.fc.command(&Packet::new(true, msg::TC_VEHICLE, 1, &c.encode(&auth::key_from_phrase("capsula"), msg::TC_VEHICLE, 9)).unwrap(), &mut self.tx);
        // O resultado aparece no efeito: estado novo ou pedido ao controle de atitude.
        self.fc.state != before
    }
}

#[test]
fn abre_os_paraquedas_na_altura_certa() {
    let mut b = Bench::new();
    for _ in 0..50 {
        b.step(400_000.0, 0.0);
    }
    assert!(b.fc.state < State::Entry);
    assert_eq!(b.fall(130_000.0, 122_500.0, 150.0), [None; 2]);
    assert!(b.fc.state < State::Entry, "ainda fora da atmosfera");
    assert_eq!(b.fall(121_000.0, 100_000.0, 150.0), [None; 2]);
    assert_eq!(b.fc.state, State::Entry);
    let at = b.fall(100_000.0, 4000.0, 150.0);
    assert!(at[0].is_some_and(|h| (5400.0..5500.0).contains(&h)), "{at:?}");
    assert_eq!((b.fc.state, at[1]), (State::Drogues, None));
    let at = b.fall(4000.0, 20.0, 70.0);
    assert!(at[1].is_some_and(|h| (1700.0..1800.0).contains(&h)), "{at:?}");
    assert_eq!(b.fc.state, State::Mains);
    for _ in 0..150 {
        b.step(0.0, 0.0);
    }
    assert_eq!(b.fc.state, State::Down);
}

#[test]
fn sem_paraquedas_nao_e_reentrada() {
    let mut b = Bench::new();
    b.ready = false;
    b.fall(130_000.0, 90_000.0, 150.0);
    assert!(b.fc.state < State::Entry);
}

#[test]
fn abertura_a_mao_so_embaixo() {
    let mut b = Bench::new();
    b.step(400_000.0, 0.0);
    assert!(!b.send(Cmd::Deploy, &[0]), "em órbita");
    b.fall(121_000.0, 30_000.0, 150.0);
    assert!(!b.send(Cmd::Deploy, &[0]), "a 30 km o ar rasga o pano");
    b.fall(30_000.0, 8500.0, 150.0);
    assert!(b.send(Cmd::Deploy, &[0]));
    assert_eq!(b.fc.state, State::Drogues);
    assert!(b.step(8400.0, -100.0).deploy[0]);
}

#[test]
fn troca_de_equipamento() {
    let mut b = Bench::new();
    b.step(400_000.0, 0.0);
    b.send(Cmd::Switch, &[Equipment::Thrusters as u8, 2]);
    assert_eq!(b.step(400_000.0, 0.0).guide, Some(Guide::Switch(Equipment::Thrusters, 2)));
    assert_eq!(b.step(400_000.0, 0.0).guide, None);
    // Posição que não existe: o sensor só tem duas.
    b.send(Cmd::Switch, &[Equipment::Sensor as u8, 2]);
    assert_eq!(b.step(400_000.0, 0.0).guide, None);
}
