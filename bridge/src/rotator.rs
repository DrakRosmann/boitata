//! Rotor de antena pelo rotctld do Hamlib: manda `P azimute elevação` uma vez por segundo.

use crate::Shared;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Para onde apontar agora e como está a ligação com o rotor.
#[derive(Default)]
pub struct Aim {
    target: Mutex<Option<(f64, f64)>>,
}

impl Aim {
    pub fn set(&self, t: Option<(f64, f64)>) {
        *self.target.lock().unwrap() = t;
    }
}

fn connect(addr: &str) -> std::io::Result<BufReader<TcpStream>> {
    let a = addr.to_socket_addrs()?.next().ok_or_else(|| std::io::Error::other("endereço inválido"))?;
    let s = TcpStream::connect_timeout(&a, Duration::from_secs(2))?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    Ok(BufReader::new(s))
}

fn point(c: &mut BufReader<TcpStream>, az: f64, el: f64) -> std::io::Result<String> {
    c.get_mut().write_all(format!("P {az:.1} {:.1}\n", el.clamp(0.0, 90.0)).as_bytes())?;
    let mut line = String::new();
    if c.read_line(&mut line)? == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    Ok(line.trim().into())
}

pub fn run(s: Arc<Shared>) {
    let mut conn: Option<(String, BufReader<TcpStream>)> = None;
    let mut last_error = String::new();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let cfg = s.station.lock().unwrap().rotator.clone();
        if !cfg.on || s.link.replay().is_some() {
            conn = None;
            continue;
        }
        let Some((az, el)) = *s.aim.target.lock().unwrap() else { continue };
        // Abaixo do horizonte o rotor espera parado.
        if el < -1.0 {
            continue;
        }
        if conn.as_ref().is_none_or(|(a, _)| *a != cfg.addr) {
            conn = match connect(&cfg.addr) {
                Ok(c) => Some((cfg.addr.clone(), c)),
                Err(e) => {
                    report(&s, &mut last_error, format!("rotor em {}: {e}", cfg.addr));
                    continue;
                }
            };
        }
        if let Some((_, c)) = &mut conn {
            match point(c, az, el) {
                Ok(r) if r == "RPRT 0" => last_error.clear(),
                Ok(r) => report(&s, &mut last_error, format!("rotor recusou o apontamento: {r}")),
                Err(e) => {
                    report(&s, &mut last_error, format!("rotor: {e}"));
                    conn = None;
                }
            }
        }
    }
}

/// Avisa uma vez por problema, não a cada segundo.
fn report(s: &Shared, last: &mut String, msg: String) {
    if *last != msg {
        tracing::warn!("{msg}");
        s.error(&msg);
        *last = msg;
    }
}
