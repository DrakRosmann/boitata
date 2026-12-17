//! Voos completos: a física alimenta os sensores e o computador de voo, o mesmo da placa,
//! decide quando abrir os paraquedas.

use boitata_bridge::mission::Status;
use boitata_bridge::planner::Site;
use boitata_bridge::profile::presets;
use boitata_bridge::simulator::{Board, Config, Fail, Sim, Start};
use boitata_core::auth::DEFAULT_KEY;
use boitata_core::fc::TxQueue;
use boitata_core::frame::Packet;
use boitata_core::msg::{self, Ack, Cmd, Command, Event, EventCode, Nav, State, TC_VEHICLE};
use boitata_core::params::Params;

const SITE: Site = Site { lat: -2.3733, lon: -44.3964, elev: 40.0 };

struct Voo {
    sim: Sim,
    placa: Board,
    sessao: u32,
    tx: TxQueue,
    counter: u32,
    eventos: Vec<(EventCode, f64, f64)>,
    /// Tempo, atitude medida e verdadeira (inclinação e rumo), em cada pacote de navegação.
    atitude: Vec<(f64, State, (f64, f64), (f64, f64))>,
    vistos: Vec<u8>,
    apogeu: f64,
    /// Altura verdadeira quando cada paraquedas foi mandado abrir.
    pouso_v: f64,
}

impl Voo {
    fn new(preset: &str, fail: &[Fail]) -> Voo {
        let p = presets().into_iter().find(|p| p.0 == preset).unwrap().1;
        let cfg = Config { site: SITE, wind: (90.0, 4.0), rail: (4.0, 90.0), fail: fail.to_vec(), no_pad_box: true, release_after: 3.0, loss: 0.0, seed: 5, in_orbit: preset == "nave", from: if preset == "capsula" { Start::Near } else { Start::Normal }, date: None };
        let placa = Board::new(&p, DEFAULT_KEY, 1);
        let sessao = placa.fc.status().session;
        let mut v = Voo { sim: Sim::new(cfg, p).unwrap(), placa, sessao, tx: TxQueue::new(), counter: 0, eventos: vec![], atitude: vec![], vistos: vec![], apogeu: 0.0, pouso_v: 0.0 };
        v.run(5.0, |_| false);
        v
    }

    fn cmd(&mut self, c: Cmd, args: &[u8]) -> (u8, u8) {
        self.counter += 1;
        let c = Command { cmd: c as u8, counter: self.counter, args: args.try_into().unwrap() };
        let mut tx = TxQueue::new();
        self.placa.fc.command(&Packet::new(true, TC_VEHICLE, 0, &c.encode(&DEFAULT_KEY, TC_VEHICLE, self.sessao)).unwrap(), &mut tx);
        let a = Ack::decode(&tx.pop_front().expect("confirmação").payload).unwrap();
        (a.result, a.reason)
    }

    fn run(&mut self, limite: f64, fim: impl Fn(&Voo) -> bool) {
        let t0 = self.sim.t();
        while self.sim.t() - t0 < limite && !fim(self) {
            self.placa.step(&mut self.sim, 0.01, &mut self.tx);
            let (h, v) = self.sim.truth();
            self.apogeu = self.apogeu.max(h);
            if h > 1.0 {
                self.pouso_v = -v;
            }
            while let Some(p) = self.tx.pop_front() {
                if let (true, Some(n), Some(real)) = (p.apid == msg::TM_VEHICLE | msg::id::NAV, Nav::decode(&p.payload), self.sim.nose()) {
                    self.atitude.push((self.sim.t(), self.placa.fc.state, (n.tilt as f64, n.tilt_az as f64), real));
                }
                if p.apid == msg::TM_VEHICLE | msg::id::EVENT {
                    let e = Event::decode(&p.payload).unwrap();
                    if !self.vistos.contains(&e.n) {
                        self.vistos.push(e.n);
                        self.eventos.push((EventCode::from_u8(e.code).unwrap(), self.sim.t(), h));
                    }
                }
            }
        }
    }

    fn voar(mut self) -> Voo {
        assert_eq!(self.cmd(Cmd::Arm, &[]), (0, 0), "não armou");
        self.run(14_000.0, |v| v.placa.fc.state == State::Landed);
        self
    }

    fn evento(&self, c: EventCode) -> Option<(f64, f64)> {
        self.eventos.iter().find(|e| e.0 == c).map(|e| (e.1, e.2))
    }
    fn codigos(&self) -> Vec<EventCode> {
        self.eventos.iter().map(|e| e.0).collect()
    }
}

#[test]
fn foguetes_de_um_estagio() {
    use EventCode::*;
    for id in ["iniciante", "modelo", "alta_potencia", "universitario", "sondagem_leve"] {
        let v = Voo::new(id, &[]).voar();
        assert_eq!(v.codigos(), [Boot, Armed, Liftoff, Burnout, Apogee, DrogueCmd, DrogueOk, MainCmd, MainOk, Landed], "{id}");
        let (_, h) = v.evento(Apogee).unwrap();
        println!("{id}: apogeu {:.0} m, detectado em {h:.0} m, pouso a {:.1} m/s", v.apogeu, v.pouso_v);
        assert!(v.apogeu - h < 15.0, "{id}: apogeu {:.0} m, detectado em {h:.0} m", v.apogeu);
        assert!((v.placa.fc.max_alt as f64 - v.apogeu).abs() < v.apogeu * 0.02 + 5.0, "{id}: máximo estimado {} e real {}", v.placa.fc.max_alt, v.apogeu);
        let alvo = v.sim_main_alt();
        let (_, hm) = v.evento(MainCmd).unwrap();
        assert!((hm - alvo).abs() < 25.0, "{id}: principal a {hm:.0} m em vez de {alvo:.0}");
        assert!(v.pouso_v < 7.0, "{id}: pousou a {:.1} m/s", v.pouso_v);
    }
}

impl Voo {
    fn sim_main_alt(&self) -> f64 {
        self.placa.fc.params.get(Params::index("MAIN_ALT").unwrap()) as f64
    }
}

/// Diferença entre dois rumos, graus.
fn giro(a: f64, b: f64) -> f64 {
    ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
}

#[test]
fn atitude_do_foguete_confere() {
    // A rampa aponta para o leste, e o nariz tomba para o leste.
    let v = Voo::new("universitario", &[]).voar();
    let subida: Vec<_> = v.atitude.iter().filter(|a| matches!(a.1, State::Boost | State::Coast)).collect();
    assert!(subida.len() > 100);
    for (t, _, m, r) in &subida {
        assert!((m.0 - r.0).abs() < 3.0, "{t}: {m:?} {r:?}");
        assert!(r.0 < 3.0 || giro(m.1, r.1) < 20.0, "{t}: {m:?} {r:?}");
    }
    assert!(subida.iter().any(|a| a.3.0 > 4.0 && giro(a.3.1, 90.0) < 45.0));
}

#[test]
fn sondagem_de_dois_estagios() {
    use EventCode::*;
    let v = Voo::new("sondagem", &[]).voar();
    let c = v.codigos();
    assert!(c.starts_with(&[Boot, Armed, Liftoff, Burnout, StageIgnition, Burnout, Apogee, DrogueCmd]), "{c:?}");
    println!("sondagem: apogeu {:.0} m, detectado em {:.0} m", v.apogeu, v.evento(Apogee).unwrap().1);
    assert!(v.apogeu > 150_000.0);
    assert!(v.apogeu - v.evento(Apogee).unwrap().1 < 2000.0);
    // O piloto espera a reentrada, abaixo de 6 km.
    let (_, hd) = v.evento(DrogueCmd).unwrap();
    assert!((4500.0..6500.0).contains(&hd), "{hd}");
}

#[test]
fn piloto_que_nao_abre_ainda_tem_o_principal() {
    let v = Voo::new("alta_potencia", &[Fail::Drogue]).voar();
    let c = v.codigos();
    assert!(c.contains(&EventCode::DrogueCmd) && !c.contains(&EventCode::DrogueOk));
    assert!(c.contains(&EventCode::MainOk));
    assert!(v.pouso_v < 12.0, "{}", v.pouso_v);
}

#[test]
fn sem_barometro_nao_arma() {
    let mut v = Voo::new("alta_potencia", &[Fail::Baro]);
    assert_eq!(v.cmd(Cmd::Arm, &[]), (1, msg::Reason::NoSensors as u8));
    assert_eq!(v.placa.fc.state, State::Ground);
}

#[test]
fn sem_gps_voa_pelo_barometro() {
    let v = Voo::new("alta_potencia", &[Fail::Gps]).voar();
    assert!(v.codigos().contains(&EventCode::MainOk) && v.pouso_v < 7.0);
}

#[test]
fn temporizador_de_reserva() {
    let mut v = Voo::new("alta_potencia", &[]);
    v.placa.fc.params.set(Params::index("APOGEE_TMR").unwrap(), 10.0);
    let v = v.voar();
    let (t0, _) = v.evento(EventCode::Liftoff).unwrap();
    let (t, _) = v.evento(EventCode::BackupTimer).unwrap();
    assert!((t - t0 - 10.0).abs() < 0.1 && v.evento(EventCode::DrogueCmd).unwrap().0 - t < 0.1);
}

#[test]
fn abrir_a_mao_so_em_voo() {
    use msg::Reason;
    let mut v = Voo::new("alta_potencia", &[]);
    assert_eq!(v.cmd(Cmd::Deploy, &[0]), (1, Reason::StillOnGround as u8));
    assert_eq!(v.cmd(Cmd::Arm, &[]), (0, 0));
    assert_eq!(v.cmd(Cmd::Deploy, &[1]), (1, Reason::StillOnGround as u8));
    v.run(60.0, |v| v.placa.fc.state == State::Boost);
    v.run(0.5, |_| false);
    assert_eq!(v.cmd(Cmd::Deploy, &[0]), (1, Reason::BadState as u8), "não pode abrir com o motor queimando");
    v.run(60.0, |v| v.placa.fc.state == State::Coast);
    assert_eq!(v.cmd(Cmd::Deploy, &[7]), (2, 0));
    assert_eq!(v.cmd(Cmd::Deploy, &[0]), (0, 0));
    assert_eq!(v.placa.fc.state, State::Drogue);
    // Parâmetros e desarme não valem em voo.
    let mut arg = vec![0u8];
    arg.extend(2f32.to_be_bytes());
    assert_eq!(v.cmd(Cmd::ParamSet, &arg), (1, Reason::NotOnGround as u8));
    assert_eq!(v.cmd(Cmd::Disarm, &[]), (1, Reason::BadState as u8));
}

#[test]
fn desarmado_nao_vira_voo() {
    // Carregar o foguete, com trancos e tudo, não pode abrir paraquedas nenhum.
    let mut v = Voo::new("alta_potencia", &[]);
    let mut s = v.sim.step(0.01);
    for i in 0..500u32 {
        s.t_ms += 10;
        s.acc = Some(if i % 60 < 30 { [60.0, 10.0, 5.0] } else { [2.0, 9.0, 1.0] });
        let o = v.placa.fc.step(&s, &mut v.tx);
        assert_eq!(o.deploy, [false; 2]);
    }
    assert_eq!(v.placa.fc.state, State::Ground);
}

#[test]
fn balao_estouro_e_corte() {
    use EventCode::*;
    let v = Voo::new("balao", &[]).voar();
    assert_eq!(v.codigos(), [Boot, Armed, Liftoff, Burst, Landed]);
    assert!((v.apogeu - 30_000.0).abs() < 100.0, "{}", v.apogeu);
    assert!((v.placa.fc.max_alt as f64 - v.apogeu).abs() < 600.0, "{}", v.placa.fc.max_alt);

    let mut v = Voo::new("balao", &[]);
    assert_eq!(v.cmd(Cmd::Cutdown, &[]).0, 1, "corte no chão");
    v.cmd(Cmd::Arm, &[]);
    v.run(2000.0, |v| v.sim.truth().0 > 3000.0);
    assert_eq!(v.cmd(Cmd::Cutdown, &[]), (0, 0));
    v.run(5000.0, |v| v.placa.fc.state == State::Landed);
    assert!(v.apogeu < 3100.0, "{}", v.apogeu);
    assert!(v.codigos().contains(&Cutdown));
}

#[test]
fn nave_para_o_giro_e_obedece_os_modos() {
    let mut v = Voo::new("nave", &[]);
    assert_eq!(v.placa.fc.state, State::Detumble);
    v.run(300.0, |v| v.placa.fc.state == State::Nominal);
    assert_eq!(v.placa.fc.state, State::Nominal);
    assert_eq!(v.cmd(Cmd::Arm, &[]), (1, msg::Reason::WrongVehicle as u8));
    assert_eq!(v.cmd(Cmd::SetMode, &[State::Science as u8]), (0, 0));
    assert_eq!(v.cmd(Cmd::SetMode, &[State::Main as u8]), (2, 0));
    v.run(1.0, |_| false);
    assert_eq!(v.placa.fc.state, State::Science);
}

#[test]
fn pilotar_so_com_a_nave_pronta() {
    let i = |v: i16| v.to_be_bytes().to_vec();
    let eixo = |a: u8, v: i16| [vec![a], i(v)].concat();
    let reto = |x: i16| [i(x), i(0), i(0)].concat();
    let (parado, errado) = (msg::Reason::BadState as u8, msg::Reason::WrongVehicle as u8);
    // Foguete não aponta; nave ainda girando não aceita nada além de apagar o motor.
    let mut v = Voo::new("modelo", &[]);
    assert_eq!(v.cmd(Cmd::Point, &[2]), (1, errado));
    let mut v = Voo::new("nave", &[]);
    assert_eq!(v.cmd(Cmd::Point, &[2]), (1, parado));
    assert_eq!(v.cmd(Cmd::EngineCut, &[]), (0, 0));
    v.run(300.0, |v| v.placa.fc.state == State::Nominal);
    assert_eq!(v.cmd(Cmd::Point, &[msg::Pointing::Retrograde as u8]), (0, 0));
    v.run(120.0, |_| false);
    let g = &v.sim.mission().unwrap().gnc;
    assert!(g.mode == msg::Pointing::Retrograde && g.error() < 0.1, "{} {}", g.mode.name(), g.error());
    // Argumentos sem sentido.
    for (c, a) in [(Cmd::Point, vec![99]), (Cmd::Turn, eixo(3, 100)), (Cmd::Turn, eixo(1, 19_000)), (Cmd::Translate, i(100)), (Cmd::Burn, (-1f32).to_be_bytes().to_vec()), (Cmd::Burn, f32::NAN.to_be_bytes().to_vec())] {
        assert_eq!(v.cmd(c, &a), (2, 0), "{}", c.name());
    }
    // Em segurança, aponta, mas não empurra.
    assert_eq!(v.cmd(Cmd::SetMode, &[State::Safe as u8]), (0, 0));
    v.run(1.0, |_| false);
    assert_eq!(v.sim.mission().unwrap().gnc.mode, msg::Pointing::Sun);
    assert_eq!(v.cmd(Cmd::Translate, &reto(100)), (1, parado));
    assert_eq!(v.cmd(Cmd::Burn, &2f32.to_be_bytes()), (1, parado));
    assert_eq!(v.cmd(Cmd::Turn, &eixo(1, 250)), (0, 0));
}

#[test]
fn acoplagem_pela_placa() {
    let mut v = Voo::new("capsula", &[]);
    v.run(2.0, |_| false);
    assert_eq!(v.placa.fc.state, State::Nominal);
    let t = v.sim.mission().unwrap();
    assert!(!t.auto && t.gnc.error() < 0.1, "a mão de quem pilota manda: {}", t.gnc.error());
    v.sim.mission_mut().unwrap().set_auto(true);
    v.run(1500.0, |v| v.sim.mission().unwrap().status == Status::Done);
    v.run(3.0, |_| false);
    assert!(v.codigos().contains(&EventCode::Docked), "{:?}", v.codigos());
    assert_eq!(v.cmd(Cmd::Undock, &[]), (0, 0));
    v.run(30.0, |_| false);
    assert!(v.codigos().contains(&EventCode::Undocked));
    assert!(!v.codigos().contains(&EventCode::HardContact));
}

#[test]
fn reinicio_em_voo_ainda_recupera() {
    for id in ["iniciante", "modelo", "alta_potencia", "universitario", "dois_estagios", "sondagem_leve", "sondagem", "balao"] {
        let v = Voo::new(id, &[Fail::Reset]).voar();
        let c = v.codigos();
        assert!(c.contains(&EventCode::Resumed), "{id}: {c:?}");
        assert_eq!(c.iter().filter(|e| **e == EventCode::Boot).count(), 1, "{id}: {c:?}");
        assert!(v.pouso_v < 9.0, "{id}: pousou a {:.1} m/s, {c:?}", v.pouso_v);
        assert!((v.placa.fc.max_alt as f64 - v.apogeu).abs() < v.apogeu * 0.02 + 15.0, "{id}: máximo estimado {} e real {}", v.placa.fc.max_alt, v.apogeu);
    }
}

#[test]
fn gravacao_de_bordo_tem_o_voo_inteiro() {
    for (id, fail) in [("modelo", vec![]), ("alta_potencia", vec![Fail::Radio]), ("alta_potencia", vec![Fail::Reset]), ("universitario", vec![]), ("sondagem", vec![]), ("balao", vec![])] {
        let mut v = Voo::new(id, &fail).voar();
        // O fechamento vem uns segundos depois do pouso.
        v.run(10.0, |_| false);
        let voos = v.placa.recorded();
        assert_eq!(voos.len(), 1, "{id}");
        let eventos: Vec<_> = voos[0].iter().filter(|p| p.apid & 0xFF == msg::id::EVENT).map(|p| EventCode::from_u8(Event::decode(&p.payload).unwrap().code).unwrap()).collect();
        let esperado: Vec<_> = v.codigos().into_iter().filter(|e| !matches!(e, EventCode::Boot | EventCode::Armed)).collect();
        let gravado: Vec<_> = eventos.iter().copied().filter(|e| !matches!(e, EventCode::Boot | EventCode::Armed)).collect();
        assert_eq!(gravado, esperado, "{id}");
        println!("{id} {fail:?}: {} quadros, {:.0}% da memória", voos[0].len(), v.placa.memory_used() * 100.0);
        assert!(v.placa.memory_used() < 0.9, "{id}: {:.0}% da memória", v.placa.memory_used() * 100.0);
    }
}

/// Missão espacial inteira, da rampa ao destino, com a placa olhando.
fn missao(cenario: &str) -> (Vec<EventCode>, Board, Sim) {
    let s = boitata_bridge::scenario::find(cenario).unwrap();
    let p = s.profile();
    let cfg = Config { site: s.site, wind: s.wind, rail: s.rail, fail: vec![], no_pad_box: true, release_after: 3.0, loss: 0.0, seed: 5, in_orbit: false, from: s.from, date: Some(1_797_422_400_000.0) };
    let mut placa = Board::new(&p, DEFAULT_KEY, 1);
    let mut sim = Sim::new(cfg, p).unwrap();
    sim.set_fails(s.fails);
    sim.mission_mut().unwrap().sync = true;
    let mut tx = TxQueue::new();
    let mut eventos: Vec<(u8, EventCode)> = vec![];
    let mut armado = false;
    for i in 0..5_000_000 {
        let m = sim.mission().unwrap();
        if matches!(m.status, Status::Done | Status::Failed) {
            break;
        }
        let dt = if !m.separated() { 0.01 } else if m.burning() { 2.0 } else { m.jump().clamp(0.05, 2e6) };
        placa.step(&mut sim, dt, &mut tx);
        if !armado && i > 500 {
            armado = true;
            let c = Command { cmd: Cmd::Arm as u8, counter: 1, args: Default::default() };
            let session = placa.fc.status().session;
            placa.fc.command(&Packet::new(true, TC_VEHICLE, 0, &c.encode(&DEFAULT_KEY, TC_VEHICLE, session)).unwrap(), &mut tx);
        }
        while let Some(p) = tx.pop_front() {
            if p.apid == msg::TM_VEHICLE | msg::id::EVENT {
                let e = Event::decode(&p.payload).unwrap();
                if !eventos.iter().rev().take(20).any(|x| x.0 == e.n) {
                    eventos.push((e.n, EventCode::from_u8(e.code).unwrap()));
                }
            }
        }
    }
    (eventos.into_iter().map(|e| e.1).collect(), placa, sim)
}

#[test]
fn missoes_espaciais_do_chao_ao_destino() {
    use EventCode::*;
    for s in boitata_bridge::scenario::scenarios().iter().filter(|s| s.group == "espaco" && s.from == Start::Normal && s.id != "tripulada") {
        let (ev, placa, sim) = missao(s.id);
        let queimas = ev.iter().filter(|e| **e == BurnStart).count();
        println!("{}: {:?}, {queimas} queimas, {:.1} dias, {ev:?}", s.id, sim.mission().unwrap().status, sim.t() / 86_400.0);
        assert_eq!(sim.mission().unwrap().status, Status::Done, "{}", s.id);
        assert!(placa.fc.craft());
        let subida: Vec<_> = ev.iter().filter(|e| matches!(e, Armed | Liftoff | Burnout | StageIgnition | Fairing | Separation)).copied().collect();
        assert_eq!(subida.iter().filter(|e| **e != Fairing).copied().collect::<Vec<_>>(), [Armed, Liftoff, Burnout, StageIgnition, Burnout, Separation], "{}", s.id);
        assert!(subida.contains(&Fairing));
        assert_eq!(queimas, ev.iter().filter(|e| **e == BurnEnd).count(), "{}", s.id);
        assert_eq!(queimas > 0, !matches!(s.id, "cubesat" | "observacao" | "motor_a_menos"), "{}", s.id);
    }
}

#[test]
fn atitude_do_lancador_confere() {
    let s = boitata_bridge::scenario::find("cubesat").unwrap();
    let cfg = Config { site: s.site, wind: s.wind, rail: s.rail, fail: vec![], no_pad_box: true, release_after: 3.0, loss: 0.0, seed: 5, in_orbit: false, from: s.from, date: None };
    let mut placa = Board::new(&s.profile(), DEFAULT_KEY, 1);
    let sessao = placa.fc.status().session;
    let mut sim = Sim::new(cfg, s.profile()).unwrap();
    let mut tx = TxQueue::new();
    let (mut pior, mut deitou) = (0f64, 0f64);
    for i in 0..60_000 {
        placa.step(&mut sim, 0.01, &mut tx);
        if i == 500 {
            let c = Command { cmd: Cmd::Arm as u8, counter: 1, args: Default::default() };
            placa.fc.command(&Packet::new(true, TC_VEHICLE, 0, &c.encode(&DEFAULT_KEY, TC_VEHICLE, sessao)).unwrap(), &mut tx);
        }
        if sim.mission().unwrap().separated() {
            break;
        }
        while let Some(p) = tx.pop_front() {
            if p.apid == msg::TM_VEHICLE | msg::id::NAV {
                let (n, r) = (Nav::decode(&p.payload).unwrap(), sim.nose().unwrap());
                pior = pior.max((n.tilt as f64 - r.0).abs());
                deitou = deitou.max(r.0);
                assert!(r.0 < 5.0 || giro(n.tilt_az as f64, r.1) < 5.0, "{i}: {n:?} {r:?}");
            }
        }
    }
    println!("erro {pior:.1}°, deitou até {deitou:.0}°");
    assert!(pior < 3.0 && deitou > 75.0, "{pior} {deitou}");
}

#[test]
fn segundo_estagio_que_nao_acende_perde_a_missao() {
    let s = boitata_bridge::scenario::find("lua").unwrap();
    let cfg = Config { site: s.site, wind: s.wind, rail: s.rail, fail: vec![], no_pad_box: true, release_after: 3.0, loss: 0.0, seed: 5, in_orbit: false, from: s.from, date: None };
    let mut sim = Sim::new(cfg, s.profile()).unwrap();
    sim.set_fails(vec![Fail::SecondStage]);
    sim.mission_mut().unwrap().ignite();
    for _ in 0..200_000 {
        sim.step(0.01);
    }
    assert_eq!(sim.mission().unwrap().status, Status::Failed);
    assert!(sim.truth().0.abs() < 2000.0);
}

#[test]
fn volta_da_estacao_ate_o_mar() {
    use EventCode::*;
    let (ev, placa, sim) = missao("volta");
    let m = sim.mission().unwrap();
    println!("{:?} {:?} zona {:?}, {:.1} h, {:?}", m.status, ev, m.zone(), sim.t() / 3600.0, m.score);
    assert_eq!(m.status, Status::Done);
    for e in [Undocked, BurnStart, BurnEnd, Staging, Entry, DrogueCmd, DrogueOk, MainCmd, MainOk] {
        assert!(ev.contains(&e), "{e:?}");
    }
    assert_eq!(placa.fc.state, State::Mains);
    let s = m.score.clone().unwrap();
    assert!(s.kind == "splash" && s.auto && s.total > 80.0, "{s:?}");
}

#[test]
fn missao_tripulada_do_chao_ao_mar() {
    use EventCode::*;
    let (ev, _, sim) = missao("tripulada");
    let m = sim.mission().unwrap();
    println!("{:?} {:?} {:.1} h, sobrou {:.0} m/s, {:?}", m.status, ev, sim.t() / 3600.0, m.craft.dv(), m.score);
    assert_eq!(m.status, Status::Done);
    let order = [Liftoff, Separation, Docked, Undocked, Entry, DrogueOk, MainOk];
    let at: Vec<_> = order.iter().map(|e| ev.iter().position(|x| x == e).unwrap_or_else(|| panic!("{e:?}"))).collect();
    assert!(at.is_sorted(), "{at:?}");
}

#[test]
fn pouso_na_lua_com_motor() {
    let (ev, placa, sim) = missao("pouso_lua");
    let m = sim.mission().unwrap();
    let l = m.lander.as_ref().unwrap();
    println!("{:?} {:?} {:?} {:.0} s, sobrou {:.0} kg, {:?}", m.status, ev, l.touch, sim.t(), m.craft.prop(), m.score);
    assert_eq!(m.status, Status::Done);
    assert_eq!(placa.fc.state, State::Down);
    assert!(l.touch[0] < 2.0 && l.touch[1] < 0.6 && l.touch[3] < 20.0 && m.craft.prop() > 300.0, "{:?}", l.touch);
}

#[test]
fn acoplagem_com_falhas_pelo_piloto_automatico() {
    for f in [Fail::Thruster, Fail::Sensor, Fail::Camera] {
        let p = boitata_bridge::scenario::find("acoplagem").unwrap().profile();
        let cfg = Config { site: SITE, wind: (90.0, 4.0), rail: (0.0, 0.0), fail: vec![], no_pad_box: true, release_after: 3.0, loss: 0.0, seed: 5, in_orbit: false, from: Start::Near, date: None };
        let mut placa = Board::new(&p, DEFAULT_KEY, 1);
        let mut sim = Sim::new(cfg, p).unwrap();
        sim.set_fails(vec![f]);
        sim.mission_mut().unwrap().set_auto(true);
        let mut tx = TxQueue::new();
        for _ in 0..60_000 {
            placa.step(&mut sim, 0.05, &mut tx);
            tx.clear();
            if sim.mission().unwrap().status != Status::Cruise {
                break;
            }
        }
        let m = sim.mission().unwrap();
        println!("{f:?}: {:?} em {:.0} s, grupo {} reserva {} {:?}", m.status, sim.t(), m.closed, m.reserve, m.score);
        assert_eq!(m.status, Status::Done, "{f:?}");
    }
}
