//! Memória de backup do STM32H7 (4 KB): sobrevive a reinícios, ao cão de guarda e às quedas de tensão
//! curtas. É onde fica a foto do voo em andamento.

use boitata_core::resume::{self, SIZE, Snapshot};
use embassy_stm32::pac;

const BASE: *mut u32 = 0x3880_0000 as *mut u32;
const WORDS: usize = SIZE / 4;
/// Depois das duas cópias da foto.
const ERASE_AT: usize = WORDS * 2;
const ERASE: u32 = 0x4150_4147;

pub struct Backup {
    second: bool,
    dirty: bool,
}

impl Backup {
    /// Também diz se a alimentação se manteve desde a última vez (reinício "quente").
    pub fn open() -> (Backup, bool) {
        pac::PWR.cr1().modify(|w| w.set_dbp(true));
        while !pac::PWR.cr1().read().dbp() {}
        pac::RCC.ahb4enr().modify(|w| w.set_bkpsramen(true));
        // A leitura garante que o relógio do bloco já chegou antes do primeiro acesso.
        let _ = pac::RCC.ahb4enr().read();
        let warm = !pac::RCC.rsr().read().porrstf();
        pac::RCC.rsr().modify(|w| w.set_rmvf(true));
        pac::RCC.rsr().modify(|w| w.set_rmvf(false));
        (Backup { second: false, dirty: true }, warm)
    }

    fn word(i: usize) -> *mut u32 {
        // SAFETY: `i` é sempre menor que as 1024 palavras do bloco.
        unsafe { BASE.add(i) }
    }

    pub fn load(&self) -> Option<Snapshot> {
        let mut c = [[0u8; SIZE]; 2];
        for (i, b) in c.as_flattened_mut().chunks_exact_mut(4).enumerate() {
            // SAFETY: memória mapeada, com o relógio ligado em `open`.
            b.copy_from_slice(&unsafe { Self::word(i).read_volatile() }.to_le_bytes());
        }
        resume::newest(&c[0], &c[1])
    }

    /// Guarda a foto, ou apaga as duas cópias quando não há voo.
    pub fn save(&mut self, s: Option<Snapshot>) {
        let Some(s) = s else {
            if self.dirty {
                (0..ERASE_AT).for_each(|i| Self::set(i, 0));
                self.dirty = false;
            }
            return;
        };
        let at = if self.second { WORDS } else { 0 };
        for (i, b) in s.encode().chunks_exact(4).enumerate() {
            Self::set(at + i, u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        }
        (self.second, self.dirty) = (!self.second, true);
    }

    fn set(i: usize, v: u32) {
        // SAFETY: idem; palavras inteiras, como o código de correção desta memória exige.
        unsafe { Self::word(i).write_volatile(v) }
    }

    /// Apagar a gravação leva segundos, mais que o cão de guarda espera: fica para a próxima partida.
    pub fn ask_erase(&mut self) {
        Self::set(ERASE_AT, ERASE);
    }
    pub fn take_erase(&mut self) -> bool {
        // SAFETY: idem.
        let on = unsafe { Self::word(ERASE_AT).read_volatile() } == ERASE;
        Self::set(ERASE_AT, 0);
        on
    }
}
