use std::{
    io::{self, ErrorKind},
    net::{SocketAddr, ToSocketAddrs, UdpSocket},
};

#[derive(Clone, Debug, PartialEq)]
pub enum OscArg {
    Int(i32),
    Float(f32),
    Str(String),
    True,
    False,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OscMessage {
    pub address: String,
    pub args: Vec<OscArg>,
}

impl OscMessage {
    pub fn new(address: impl Into<String>, args: Vec<OscArg>) -> Self {
        Self {
            address: address.into(),
            args,
        }
    }
}

fn pad4(v: &mut Vec<u8>) {
    while v.len() % 4 != 0 {
        v.push(0);
    }
}

fn put_string(v: &mut Vec<u8>, s: &str) {
    v.extend_from_slice(s.as_bytes());
    v.push(0);
    pad4(v);
}

pub fn encode_message(msg: &OscMessage) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    put_string(&mut out, &msg.address);

    let mut tags = String::from(",");
    for arg in &msg.args {
        tags.push(match arg {
            OscArg::Int(_) => 'i',
            OscArg::Float(_) => 'f',
            OscArg::Str(_) => 's',
            OscArg::True => 'T',
            OscArg::False => 'F',
        });
    }
    put_string(&mut out, &tags);

    for arg in &msg.args {
        match arg {
            OscArg::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
            OscArg::Float(v) => out.extend_from_slice(&v.to_bits().to_be_bytes()),
            OscArg::Str(v) => put_string(&mut out, v),
            OscArg::True | OscArg::False => {}
        }
    }
    out
}

fn read_string(data: &[u8], pos: &mut usize) -> io::Result<String> {
    if *pos >= data.len() {
        return Err(io::Error::new(ErrorKind::UnexpectedEof, "OSC string"));
    }
    let start = *pos;
    let rel_end = data[start..]
        .iter()
        .position(|b| *b == 0)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "unterminated OSC string"))?;
    let end = start + rel_end;
    let s = std::str::from_utf8(&data[start..end])
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "OSC string is not UTF-8"))?
        .to_owned();
    *pos = (end + 4) & !3;
    if *pos > data.len() {
        return Err(io::Error::new(ErrorKind::UnexpectedEof, "OSC padding"));
    }
    Ok(s)
}

fn take4(data: &[u8], pos: &mut usize) -> io::Result<[u8; 4]> {
    if *pos + 4 > data.len() {
        return Err(io::Error::new(ErrorKind::UnexpectedEof, "OSC argument"));
    }
    let mut out = [0u8; 4];
    out.copy_from_slice(&data[*pos..*pos + 4]);
    *pos += 4;
    Ok(out)
}

pub fn decode_message(data: &[u8]) -> io::Result<OscMessage> {
    if data.starts_with(b"#bundle\0") {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "OSC bundles are not handled here",
        ));
    }
    let mut pos = 0;
    let address = read_string(data, &mut pos)?;
    let tags = read_string(data, &mut pos)?;
    if !tags.starts_with(',') {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "missing OSC type tag string",
        ));
    }

    let mut args = Vec::with_capacity(tags.len().saturating_sub(1));
    for tag in tags[1..].chars() {
        args.push(match tag {
            'i' => OscArg::Int(i32::from_be_bytes(take4(data, &mut pos)?)),
            'f' => OscArg::Float(f32::from_bits(u32::from_be_bytes(take4(data, &mut pos)?))),
            's' => OscArg::Str(read_string(data, &mut pos)?),
            'T' => OscArg::True,
            'F' => OscArg::False,
            other => {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    format!("unsupported OSC type tag {other}"),
                ))
            }
        });
    }
    Ok(OscMessage { address, args })
}

#[derive(Debug)]
pub struct OscClient {
    socket: UdpSocket,
    target: SocketAddr,
}

impl OscClient {
    pub fn connect(host: &str, port: u16, local_port: u16) -> io::Result<Self> {
        let target = (host, port).to_socket_addrs()?.next().ok_or_else(|| {
            io::Error::new(ErrorKind::AddrNotAvailable, "BEYOND OSC target not found")
        })?;
        let bind = if target.is_ipv6() {
            format!("[::]:{local_port}")
        } else {
            format!("0.0.0.0:{local_port}")
        };
        let socket = UdpSocket::bind(bind)?;
        // Do not connect the UDP socket. BEYOND's OSC feedback is emitted by its
        // OSC Client and may use a different source port from the OSC Server port.
        // An unconnected socket can send to the server and receive feedback from
        // the configured BEYOND output socket on the same local port.
        socket.set_nonblocking(true)?;
        Ok(Self { socket, target })
    }

    pub fn target(&self) -> SocketAddr {
        self.target
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    pub fn send(&self, msg: &OscMessage) -> io::Result<usize> {
        self.socket.send_to(&encode_message(msg), self.target)
    }

    pub fn send_raw(&self, address: impl Into<String>, args: Vec<OscArg>) -> io::Result<usize> {
        self.send(&OscMessage::new(address, args))
    }

    pub fn poll(&self) -> io::Result<Vec<OscMessage>> {
        let mut out = Vec::new();
        let mut buf = [0u8; 65535];
        loop {
            match self.socket.recv_from(&mut buf) {
                Ok((n, _source)) => {
                    if let Ok(msg) = decode_message(&buf[..n]) {
                        out.push(msg);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codec_round_trip() {
        let msg = OscMessage::new(
            "/b/master/brightness",
            vec![
                OscArg::Float(75.5),
                OscArg::Int(3),
                OscArg::Str("zone".into()),
                OscArg::True,
            ],
        );
        let encoded = encode_message(&msg);
        assert_eq!(decode_message(&encoded).unwrap(), msg);
    }

    #[test]
    fn udp_send_uses_valid_osc_packet() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(std::time::Duration::from_secs(1)))
            .unwrap();
        let port = rx.local_addr().unwrap().port();
        let tx = OscClient::connect("127.0.0.1", port, 0).unwrap();
        tx.send_raw("/beyond/general/MasterPause", vec![OscArg::Int(1)])
            .unwrap();

        let mut buf = [0u8; 256];
        let (n, _) = rx.recv_from(&mut buf).unwrap();
        let got = decode_message(&buf[..n]).unwrap();
        assert_eq!(got.address, "/beyond/general/MasterPause");
        assert_eq!(got.args, vec![OscArg::Int(1)]);
    }
}
