//! Caminhos até o rádio: serial, UDP e TCP, com o mesmo fluxo de bytes em todos.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::sync::Mutex;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_millis(200);

pub enum Transport {
    Udp {
        sock: UdpSocket,
        /// Para onde responder: fixo (`udpout`) ou de quem falou por último (`udpin`).
        peer: Mutex<Option<SocketAddr>>,
        fixed: bool,
    },
    Stream {
        reader: Mutex<Box<dyn Read + Send>>,
        writer: Mutex<Box<dyn Write + Send>>,
    },
}

impl Transport {
    /// `serial:/dev/ttyUSB0:57600`, `udpin:IP:PORTA`, `udpout:IP:PORTA` ou `tcpout:IP:PORTA`.
    pub fn open(url: &str) -> io::Result<Transport> {
        let bad = |m: &str| io::Error::new(ErrorKind::InvalidInput, format!("{m}: {url:?}"));
        let (kind, rest) = url.split_once(':').ok_or_else(|| bad("endereço inválido"))?;
        match kind {
            "serial" => {
                let (port, baud) = rest.rsplit_once(':').ok_or_else(|| bad("use serial:PORTA:VELOCIDADE"))?;
                let baud = baud.parse().map_err(|_| bad("velocidade inválida"))?;
                let p = serialport::new(port, baud).timeout(TIMEOUT).open().map_err(io::Error::from)?;
                let w = p.try_clone().map_err(io::Error::from)?;
                Ok(Transport::Stream { reader: Mutex::new(Box::new(p)), writer: Mutex::new(Box::new(w)) })
            }
            "udpin" | "udpout" => {
                let fixed = kind == "udpout";
                let sock = UdpSocket::bind(if fixed { "0.0.0.0:0" } else { rest })?;
                sock.set_read_timeout(Some(TIMEOUT))?;
                let peer = if fixed { Some(rest.parse().map_err(|_| bad("endereço inválido"))?) } else { None };
                Ok(Transport::Udp { sock, peer: Mutex::new(peer), fixed })
            }
            "tcpout" => {
                let addr = std::net::ToSocketAddrs::to_socket_addrs(rest)?.next().ok_or_else(|| bad("endereço inválido"))?;
                let s = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
                s.set_read_timeout(Some(TIMEOUT))?;
                s.set_nodelay(true)?;
                let w = s.try_clone()?;
                Ok(Transport::Stream { reader: Mutex::new(Box::new(s)), writer: Mutex::new(Box::new(w)) })
            }
            _ => Err(bad("tipo de conexão desconhecido")),
        }
    }

    /// Lê o que houver; 0 bytes = nada chegou agora. Erro = a conexão caiu.
    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        let r = match self {
            Transport::Udp { sock, peer, fixed } => match sock.recv_from(buf) {
                Ok((n, from)) => {
                    if !fixed {
                        *peer.lock().unwrap() = Some(from);
                    }
                    Ok(n)
                }
                // No UDP, "conexão recusada" só diz que ninguém escuta ainda do outro lado.
                Err(e) if matches!(e.kind(), ErrorKind::ConnectionRefused | ErrorKind::ConnectionReset) => Ok(0),
                Err(e) => Err(e),
            },
            Transport::Stream { reader, .. } => match reader.lock().unwrap().read(buf) {
                Ok(0) => Err(io::Error::new(ErrorKind::UnexpectedEof, "conexão encerrada")),
                r => r,
            },
        };
        match r {
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted) => Ok(0),
            r => r,
        }
    }

    /// Quem fala do outro lado está nesta máquina?
    pub fn local(&self) -> bool {
        match self {
            Transport::Udp { peer, .. } => peer.lock().unwrap().is_some_and(|p| p.ip().is_loopback()),
            Transport::Stream { .. } => false,
        }
    }

    pub fn write(&self, data: &[u8]) -> io::Result<()> {
        match self {
            Transport::Udp { sock, peer, .. } => match *peer.lock().unwrap() {
                Some(p) => sock.send_to(data, p).map(|_| ()),
                None => Err(io::Error::new(ErrorKind::NotConnected, "nenhum veículo falou ainda")),
            },
            Transport::Stream { writer, .. } => writer.lock().unwrap().write_all(data),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn udp_responde_a_quem_falou() {
        let a = Transport::open("udpin:127.0.0.1:28691").unwrap();
        assert!(a.write(b"x").is_err());
        let b = Transport::open("udpout:127.0.0.1:28691").unwrap();
        b.write(b"oi").unwrap();
        let mut buf = [0; 16];
        assert_eq!(a.read(&mut buf).unwrap(), 2);
        a.write(b"ola").unwrap();
        assert_eq!(b.read(&mut buf).unwrap(), 3);
        assert_eq!(b.read(&mut buf).unwrap(), 0);
    }

    #[test]
    fn enderecos_ruins() {
        for u in ["", "udpin", "serial:/dev/ttyUSB0", "serial:/dev/ttyUSB0:abc", "foo:1:2", "udpout:nada"] {
            assert!(Transport::open(u).is_err(), "{u}");
        }
    }
}
