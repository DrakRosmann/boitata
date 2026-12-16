//! As missões têm de chegar em qualquer dia, não só no dos outros testes.

use boitata_bridge::mission::{Mission, Status};
use boitata_bridge::scenario::scenarios;

fn voa(id: &str, date: f64) -> (Status, Mission) {
    let s = scenarios().into_iter().find(|s| s.id == id).unwrap();
    let p = s.profile().space;
    let mut m = Mission::launch(&p, p.launcher.as_ref().unwrap(), s.site, date);
    m.sync = true;
    m.ignite();
    for _ in 0..2_000_000 {
        m.step(if !m.separated() { 0.05 } else if m.burning() { 2.0 } else { 50_000.0 });
        if matches!(m.status, Status::Done | Status::Failed) {
            break;
        }
    }
    (m.status, m)
}

#[test]
fn chega_em_qualquer_data() {
    let mut bad = vec![];
    for (id, n, every) in [("cubesat", 6, 61.3), ("geo", 8, 45.7), ("lua", 30, 12.3), ("lua_passagem", 30, 12.3), ("marte", 8, 390.0), ("venus", 8, 290.0)] {
        for i in 0..n {
            let date = 1_797_422_400_000.0 + i as f64 * every * 86_400_000.0;
            let (st, m) = voa(id, date);
            if st != Status::Done {
                bad.push(format!("{id} +{:.0} d: {st:?} em {:?}, {:.1} d, sobra {:.0} m/s", i as f64 * every, m.body(), (m.ms - m.window) / 86.4e6, m.craft.dv()));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
