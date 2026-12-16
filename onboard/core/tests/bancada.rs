//! Ensaio de bancada: a placa em pé dentro de uma câmara de vácuo, parada, com a bomba
//! fazendo o "voo". É o roteiro do README do firmware.
use boitata_core::{
    G0, auth,
    fc::{FlightComputer, Sensors, TxQueue},
    frame::Packet,
    msg::{self, Class, Cmd, Command, State},
    params,
};

/// Pressão na altura `h`, em metros (troposfera padrão).
fn pressure(h: f32) -> f32 {
    101_325.0 * (1.0 - h / 44_330.77).powf(5.255_88)
}

#[test]
fn camara_de_vacuo() {
    let key = auth::key_from_phrase("bancada");
    let mut fc = FlightComputer::new(Class::Rocket, key, 9);
    let mut tx = TxQueue::new();
    let (mut drogue, mut main) = (None, None);
    // 20 s parada, sobe a 800 m em 20 s e volta em 80 s. O acelerômetro sente 1 g o tempo todo.
    for i in 0..14_000u32 {
        let t = i as f32 / 100.0;
        let h = if t < 20.0 { 0.0 } else if t < 40.0 { (t - 20.0) * 40.0 } else { (800.0 - (t - 40.0) * 10.0).max(0.0) };
        if i == 1500 {
            let c = Command { cmd: Cmd::Arm as u8, counter: 1, args: Default::default() };
            fc.command(&Packet::new(true, msg::TC_VEHICLE, 1, &c.encode(&key, msg::TC_VEHICLE, 9)).unwrap(), &mut tx);
            assert_eq!(fc.state, State::Armed);
        }
        let s = Sensors { t_ms: i * 10, acc: Some([G0, 0.0, 0.0]), gyro: Some([0.0; 3]), pressure: Some(pressure(h)), batt_v: 8.0, ready: [true; 2], ..Default::default() };
        let out = fc.step(&s, &mut tx);
        tx.clear();
        if out.deploy[0] {
            drogue.get_or_insert((t, h));
        }
        if out.deploy[1] {
            main.get_or_insert((t, h));
        }
    }
    let (t, h) = drogue.expect("o piloto não abriu");
    assert!((40.0..45.0).contains(&t) && h > 750.0, "piloto em {t} s, {h} m");
    let (_, h) = main.expect("o principal não abriu");
    assert!((h - params::DEFS[params::MAIN_ALT].default).abs() < 25.0, "principal em {h} m");
    assert_eq!(fc.state, State::Landed);
}
