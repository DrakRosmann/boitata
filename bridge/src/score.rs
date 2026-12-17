//! Nota de quem pilotou: o que se mediu no fim, e quantos pontos cada coisa vale.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub value: f64,
    pub points: f64,
    pub max: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Score {
    /// dock, splash ou moon.
    pub kind: String,
    /// De 0 a 100.
    pub total: f64,
    /// O piloto automático ajudou.
    pub auto: bool,
    pub items: Vec<Item>,
}

/// Cada medida: nome, valor, até quanto vale tudo, a partir de quanto não vale nada, e pontos.
pub fn score(kind: &str, auto: bool, list: &[(&str, f64, f64, f64, f64)]) -> Score {
    let items: Vec<Item> = list
        .iter()
        .map(|(id, value, best, worst, max)| Item { id: (*id).into(), value: *value, points: (((worst - value) / (worst - best)).clamp(0.0, 1.0) * max).round(), max: *max })
        .collect();
    Score { kind: kind.into(), total: items.iter().map(|i| i.points).sum(), auto, items }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pontos() {
        // Também quando mais é melhor: propelente que sobrou.
        let s = score("moon", false, &[("miss", 5.0, 5.0, 200.0, 30.0), ("sink", 3.0, 0.8, 3.0, 25.0), ("left", 5.0, 10.0, 0.0, 20.0)]);
        assert_eq!(s.items.iter().map(|i| i.points).collect::<Vec<_>>(), [30.0, 0.0, 10.0]);
        assert_eq!(s.total, 40.0);
    }
}
