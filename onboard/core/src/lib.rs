//! Núcleo de bordo da Boitatá.
//!
//! O mesmo código roda em três lugares: no computador de bordo (STM32, sem sistema
//! operacional), no veículo simulado e na ponte de solo. Assim, o que se testa no
//! simulador é a lógica que voa, e os dois lados do rádio nunca discordam do formato.
#![cfg_attr(not(test), no_std)]

pub mod auth;
pub mod estimator;
pub mod drivers;
pub mod fc;
pub mod frame;
pub mod log;
pub mod msg;
pub mod pad;
pub mod params;
pub mod resume;
pub mod store;

pub const G0: f32 = 9.80665;
