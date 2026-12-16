//! Parâmetros de voo, ajustáveis pelo rádio com o veículo no chão e desarmado.

pub struct Def {
    /// Até 12 letras; é o que a estação mostra.
    pub name: &'static str,
    pub default: f32,
    pub min: f32,
    pub max: f32,
}

macro_rules! params {
    ($($id:ident $name:literal $def:literal $min:literal $max:literal;)+) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[derive(Clone, Copy)]
        enum Ix { $($id),+ }
        $(pub const $id: usize = Ix::$id as usize;)+
        pub const DEFS: &[Def] = &[$(Def { name: $name, default: $def, min: $min, max: $max }),+];
    };
}

params! {
    // Aceleração (g, já sem a gravidade) que conta como decolagem.
    LIFTOFF_G "LIFTOFF_G" 2.5 0.5 20.0;
    // Altitude que conta como decolagem mesmo sem acelerômetro, m.
    LIFTOFF_ALT "LIFTOFF_ALT" 20.0 5.0 200.0;
    // Número de estágios: com 2, uma nova aceleração na subida é o segundo motor.
    STAGES "STAGES" 1.0 1.0 4.0;
    // Espera entre o apogeu e o piloto, s.
    DROGUE_DLY "DROGUE_DLY" 0.0 0.0 30.0;
    // Só abre o piloto abaixo desta altitude, m (0 = no apogeu).
    DROGUE_ALT "DROGUE_ALT" 0.0 0.0 30000.0;
    // Altitude do principal, m.
    MAIN_ALT "MAIN_ALT" 250.0 0.0 5000.0;
    // Abre o piloto tantos segundos depois da decolagem, aconteça o que acontecer (0 = desligado).
    APOGEE_TMR "APOGEE_TMR" 0.0 0.0 900.0;
    // Acima desta velocidade o barômetro é ignorado (choque transônico), m/s.
    MACH_LOCK "MACH_LOCK" 240.0 100.0 340.0;
    // Duração do pulso de abertura, s.
    PULSE "PULSE" 1.0 0.1 5.0;
    // Inclinação máxima para aceitar armar, graus.
    ARM_TILT "ARM_TILT" 20.0 5.0 90.0;
    // Tensão mínima da bateria para armar, V.
    BATT_LOW "BATT_LOW" 7.0 0.0 30.0;
    // Telemetria de navegação por segundo.
    NAV_HZ "NAV_HZ" 10.0 1.0 20.0;
    // Balão: corta a linha nesta altitude, m (0 = só por comando ou estouro).
    CUT_ALT "CUT_ALT" 0.0 0.0 40000.0;
    // Nave: carga da bateria que força o modo seguro, %.
    SAFE_SOC "SAFE_SOC" 25.0 5.0 80.0;
}

pub const COUNT: usize = DEFS.len();

#[derive(Clone, Debug, PartialEq)]
pub struct Params(pub [f32; COUNT]);

impl Default for Params {
    fn default() -> Self {
        let mut v = [0.0; COUNT];
        let mut i = 0;
        while i < COUNT {
            v[i] = DEFS[i].default;
            i += 1;
        }
        Params(v)
    }
}

impl Params {
    pub fn get(&self, i: usize) -> f32 {
        self.0[i]
    }
    /// Recusa índice desconhecido, NaN e valor fora da faixa.
    pub fn set(&mut self, i: usize, v: f32) -> bool {
        match DEFS.get(i) {
            Some(d) if v >= d.min && v <= d.max => {
                self.0[i] = v;
                true
            }
            _ => false,
        }
    }
    pub fn index(name: &str) -> Option<usize> {
        DEFS.iter().position(|d| d.name == name)
    }
    /// Resumo do conjunto: a estação o compara com o que leu para saber se algo mudou.
    pub fn crc(&self) -> u16 {
        let mut bytes = [0u8; COUNT * 4];
        for (i, v) in self.0.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
        }
        crate::frame::crc16(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabela() {
        let p = Params::default();
        for (i, d) in DEFS.iter().enumerate() {
            assert!(d.name.len() <= 12 && d.min <= d.default && d.default <= d.max, "{}", d.name);
            assert_eq!(Params::index(d.name), Some(i));
            assert_eq!(p.get(i), d.default);
        }
    }

    #[test]
    fn limites() {
        let mut p = Params::default();
        let crc = p.crc();
        assert!(!p.set(MAIN_ALT, f32::NAN));
        assert!(!p.set(MAIN_ALT, -1.0));
        assert!(!p.set(COUNT, 1.0));
        assert_eq!(p.crc(), crc);
        assert!(p.set(MAIN_ALT, 400.0));
        assert_ne!(p.crc(), crc);
    }
}
