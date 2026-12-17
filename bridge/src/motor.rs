//! Motores de foguete: curvas de empuxo no formato RASP (`.eng`) e alguns genéricos.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motor {
    pub name: String,
    /// (s, N), crescente no tempo e terminando em zero.
    pub curve: Vec<(f64, f64)>,
    pub propellant_kg: f64,
    /// Motor carregado, com a carcaça.
    pub total_kg: f64,
}

impl Motor {
    pub fn burn_s(&self) -> f64 {
        self.curve.last().map_or(0.0, |p| p.0)
    }

    pub fn thrust(&self, t: f64) -> f64 {
        if t < 0.0 || t >= self.burn_s() {
            return 0.0;
        }
        let mut prev = (0.0, 0.0);
        for p in &self.curve {
            if t < p.0 {
                let k = (t - prev.0) / (p.0 - prev.0).max(1e-9);
                return prev.1 + (p.1 - prev.1) * k;
            }
            prev = *p;
        }
        0.0
    }

    /// Impulso até o instante `t`, N·s.
    pub fn impulse_to(&self, t: f64) -> f64 {
        let mut prev = (0.0, 0.0);
        let mut sum = 0.0;
        for p in &self.curve {
            let end = p.0.min(t);
            if end > prev.0 {
                sum += (end - prev.0) * (prev.1 + if t >= p.0 { p.1 } else { self.thrust(t) }) / 2.0;
            }
            if p.0 >= t {
                break;
            }
            prev = *p;
        }
        sum
    }

    pub fn impulse(&self) -> f64 {
        self.impulse_to(f64::INFINITY)
    }

    /// Massa do motor em `t` (o propelente sai na proporção do impulso).
    pub fn mass(&self, t: f64) -> f64 {
        let left = 1.0 - (self.impulse_to(t) / self.impulse().max(1e-9)).clamp(0.0, 1.0);
        self.total_kg - self.propellant_kg * (1.0 - left)
    }

    /// Classe do motor pela letra (A = até 2,5 N·s, dobrando a cada letra).
    pub fn letter(&self) -> String {
        let i = self.impulse();
        if i <= 0.0 {
            return "—".into();
        }
        let n = ((i / 1.25).log2().ceil() - 1.0).max(0.0) as usize;
        match n {
            0..26 => ((b'A' + n as u8) as char).to_string(),
            26..52 => format!("A{}", (b'A' + (n - 26) as u8) as char),
            _ => "—".into(),
        }
    }

    pub fn check(&self) -> Result<(), String> {
        if self.curve.len() < 2 || self.curve.len() > 500 {
            return Err(format!("{}: a curva de empuxo precisa de 2 a 500 pontos", self.name));
        }
        if self.curve.iter().any(|(t, f)| !t.is_finite() || !f.is_finite() || *f < 0.0 || *t < 0.0) || self.curve.windows(2).any(|w| w[1].0 <= w[0].0) {
            return Err(format!("{}: os tempos da curva têm de crescer e o empuxo não pode ser negativo", self.name));
        }
        if !(self.propellant_kg > 0.0 && self.total_kg >= self.propellant_kg && self.total_kg.is_finite()) {
            return Err(format!("{}: massa do motor inválida", self.name));
        }
        Ok(())
    }

    /// Curva com subida rápida, patamar que cai um pouco e cauda: o jeito de um motor sólido comum.
    fn generic(name: &str, impulse: f64, burn: f64, propellant_kg: f64, total_kg: f64) -> Motor {
        let shape = [(0.03, 1.15), (0.12, 1.1), (0.5, 1.05), (0.85, 0.85), (1.0, 0.0)];
        let mut m = Motor { name: name.into(), curve: shape.iter().map(|(t, f)| (t * burn, *f)).collect(), propellant_kg, total_kg };
        let k = impulse / m.impulse();
        for p in &mut m.curve {
            p.1 *= k;
        }
        m
    }
}

/// Motores genéricos, um por classe: servem para treinar e estimar, não para voar.
/// Para um voo de verdade, importe a curva certificada do motor.
pub fn generic_motors() -> Vec<Motor> {
    [
        // nome, impulso (N·s), queima (s), propelente (kg), total (kg)
        // Pólvora negra até E; composto (perclorato) daí em diante.
        ("Genérico A", 2.4, 0.7, 0.0033, 0.016),
        ("Genérico B", 4.6, 0.9, 0.0062, 0.019),
        ("Genérico C", 9.0, 1.7, 0.0108, 0.024),
        ("Genérico D", 17.0, 1.7, 0.0215, 0.044),
        ("Genérico E", 29.0, 2.4, 0.036, 0.065),
        ("Genérico F", 70.0, 2.0, 0.036, 0.085),
        ("Genérico G", 130.0, 2.1, 0.066, 0.15),
        ("Genérico H", 220.0, 1.8, 0.115, 0.27),
        ("Genérico I", 480.0, 2.2, 0.25, 0.52),
        ("Genérico J", 850.0, 2.6, 0.43, 0.88),
        ("Genérico K", 1900.0, 3.2, 0.95, 1.85),
        ("Genérico L", 4200.0, 3.6, 2.1, 3.9),
        ("Genérico M", 8000.0, 4.2, 3.9, 7.0),
        ("Genérico N", 16_000.0, 5.0, 7.8, 13.5),
        ("Genérico O", 32_000.0, 6.0, 15.6, 27.0),
        ("Queima longa K (a propelente lento)", 2100.0, 9.0, 1.1, 2.2),
        ("Híbrido M (N₂O)", 9000.0, 9.0, 4.9, 12.5),
        ("Sondagem leve, um estágio", 600_000.0, 18.0, 265.0, 360.0),
        ("Sondagem 1º estágio", 1_560_000.0, 13.0, 660.0, 900.0),
        ("Sondagem 2º estágio", 2_250_000.0, 26.0, 870.0, 1170.0),
    ]
    .into_iter()
    .map(|(n, i, b, p, t)| Motor::generic(n, i, b, p, t))
    .collect()
}

/// Motor de nave: empuxo no vácuo e impulso específico.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Engine {
    pub name: String,
    pub thrust_n: f64,
    pub isp_s: f64,
    /// Queima até o fim e não reacende: solta-se depois da queima.
    pub solid: bool,
}

/// Motores de nave genéricos, com os valores típicos de cada tipo.
pub fn space_engines() -> Vec<Engine> {
    [
        ("Gás frio 50 mN", 0.05, 60.0),
        ("Monopropelente verde 1 N", 1.0, 225.0),
        ("Hidrazina 22 N", 22.0, 230.0),
        ("Bipropelente 450 N", 450.0, 320.0),
        ("Bipropelente 4 kN", 4000.0, 318.0),
        ("Bipropelente regulável 45 kN", 45_000.0, 311.0),
        ("Estágio sólido 65 kN", 65_000.0, 287.0),
        ("Estágio a querosene 25 kN", 25_000.0, 345.0),
        ("Estágio a metano 60 kN", 60_000.0, 365.0),
        ("Estágio a hidrogênio 100 kN", 100_000.0, 450.0),
        ("Iônico 90 mN", 0.09, 3100.0),
    ]
    .into_iter()
    .map(|(n, thrust_n, isp_s)| Engine { name: n.into(), thrust_n, isp_s, solid: n.contains("sólido") })
    .collect()
}

/// Lê um arquivo RASP (`.eng`): linhas com `;` são comentário, depois um cabeçalho
/// `nome diâmetro comprimento atrasos propelente total fabricante` e os pontos da curva.
pub fn parse_eng(text: &str) -> Result<Vec<Motor>, String> {
    let mut out: Vec<Motor> = vec![];
    let mut cur: Option<Motor> = None;
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        let num = |s: &str| s.parse::<f64>().map_err(|_| format!("linha {}: número inválido {s:?}", n + 1));
        if f.len() >= 7 {
            out.extend(cur.take());
            cur = Some(Motor { name: format!("{} {}", f[6..].join(" "), f[0]), curve: vec![], propellant_kg: num(f[4])?, total_kg: num(f[5])? });
        } else if f.len() == 2 {
            let m = cur.as_mut().ok_or_else(|| format!("linha {}: ponto da curva antes do cabeçalho do motor", n + 1))?;
            let (t, v) = (num(f[0])?, num(f[1])?);
            // Alguns arquivos começam em t = 0 com empuxo diferente de zero.
            m.curve.push((t, v));
        } else {
            return Err(format!("linha {}: esperava o cabeçalho (7 campos) ou um ponto (2 campos)", n + 1));
        }
    }
    out.extend(cur);
    if out.is_empty() {
        return Err("nenhum motor no arquivo".into());
    }
    for m in &out {
        m.check()?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genericos() {
        for m in generic_motors() {
            m.check().unwrap();
            if let Some(letter) = m.name.strip_prefix("Genérico ") {
                assert_eq!(m.letter(), letter, "{}", m.name);
            }
            // Impulso específico do propelente sólido ou híbrido: de 65 s (pólvora) a 270 s.
            let isp = m.impulse() / (m.propellant_kg * crate::physics::G0);
            assert!((65.0..270.0).contains(&isp), "{}: {isp:.0} s", m.name);
        }
        let k = generic_motors().into_iter().find(|m| m.name == "Genérico K").unwrap();
        assert!((k.impulse() - 1900.0).abs() < 1e-6);
        assert!((k.mass(0.0) - 1.85).abs() < 1e-9 && (k.mass(99.0) - 0.9).abs() < 1e-9);
        assert!((k.impulse_to(1.0) + (100..320).map(|i| k.thrust(i as f64 / 100.0 + 0.005) * 0.01).sum::<f64>() - 1900.0).abs() < 2.0);
    }

    #[test]
    fn arquivo_rasp() {
        let m = parse_eng("; exemplo inventado\nX100 38 300 6-10-14 0.2 0.5 Teste LTDA\n 0.05 120\n 1.0 100\n 2.0 0\n;\n").unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].name.as_str(), m[0].propellant_kg, m[0].curve.len()), ("Teste LTDA X100", 0.2, 3));
        assert!((m[0].impulse() - (0.05 * 60.0 + 0.95 * 110.0 + 50.0)).abs() < 1e-9);
        assert!(parse_eng("").is_err());
        assert!(parse_eng("1 2\n").unwrap_err().contains("antes do cabeçalho"));
        assert!(parse_eng("X 38 300 0 0.2 0.5 T\n1 10\n0.5 0\n").is_err());
        assert!(parse_eng("X 38 300 0 0.6 0.5 T\n1 10\n2 0\n").unwrap_err().contains("massa"));
    }
}
