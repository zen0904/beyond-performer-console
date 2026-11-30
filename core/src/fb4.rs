use crate::osc::{OscArg, OscClient};
use std::{fmt, io};

pub const FB4_OSC_PORT: u16 = 8000;

#[derive(Debug)]
pub enum Fb4Error {
    InvalidSerial(String),
    Io(io::Error),
}

impl fmt::Display for Fb4Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fb4Error::InvalidSerial(v) => {
                write!(f, "FB4 serial must resolve to exactly 5 digits, got {v:?}")
            }
            Fb4Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Fb4Error {}

impl From<io::Error> for Fb4Error {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

pub fn normalize_serial(serial: &str) -> Result<String, Fb4Error> {
    let trimmed = serial.trim();
    let stripped = trimmed
        .strip_prefix("FB4-")
        .or_else(|| trimmed.strip_prefix("fb4-"))
        .unwrap_or(trimmed);

    if stripped.len() > 5 || stripped.is_empty() || !stripped.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Fb4Error::InvalidSerial(serial.to_owned()));
    }

    Ok(format!("{:0>5}", stripped))
}

#[derive(Debug)]
pub struct Fb4Client {
    osc: OscClient,
    serial: String,
}

impl Fb4Client {
    pub fn connect(host: &str, serial: &str) -> Result<Self, Fb4Error> {
        Self::connect_port(host, FB4_OSC_PORT, serial)
    }

    pub fn connect_port(host: &str, port: u16, serial: &str) -> Result<Self, Fb4Error> {
        Ok(Self {
            osc: OscClient::connect(host, port, 0)?,
            serial: normalize_serial(serial)?,
        })
    }

    pub fn serial(&self) -> &str {
        &self.serial
    }

    pub fn set_color_levels(&self, r: f32, g: f32, b: f32) -> Result<(), Fb4Error> {
        for (name, value) in [("red", r), ("green", g), ("blue", b)] {
            self.send_percent(&format!("color_{name}"), value)?;
        }
        Ok(())
    }

    pub fn set_color_level(&self, channel: &str, value: f32) -> Result<(), Fb4Error> {
        let command = match channel {
            "r" | "red" => "color_red",
            "g" | "green" => "color_green",
            "b" | "blue" => "color_blue",
            "deepblue" | "darkblue" => "color_darkblue",
            "yellow" => "color_yellow",
            "cyan" => "color_cyan",
            other => {
                return Err(Fb4Error::Io(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unsupported FB4 color channel {other}"),
                )))
            }
        };
        self.send_percent(command, value)
    }

    /// FB4's hardware master color sliders use 0..100. The Studio model uses 0..1.
    fn send_percent(&self, command: &str, normalized: f32) -> Result<(), Fb4Error> {
        let value = normalized.clamp(0.0, 1.0) * 100.0;
        self.osc.send_raw(
            format!("/FB4-{}/{command}", self.serial),
            vec![OscArg::Float(value)],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osc::decode_message;
    use std::{net::UdpSocket, time::Duration};

    #[test]
    fn serial_normalization_matches_pangolin_five_digit_rule() {
        assert_eq!(normalize_serial("2356").unwrap(), "02356");
        assert_eq!(normalize_serial("FB4-02356").unwrap(), "02356");
        assert!(normalize_serial("FB4-ABC").is_err());
        assert!(normalize_serial("123456").is_err());
    }

    #[test]
    fn color_levels_encode_official_fb4_addresses_and_percent_units() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let port = rx.local_addr().unwrap().port();

        let fb4 = Fb4Client::connect_port("127.0.0.1", port, "2356").unwrap();
        fb4.set_color_levels(1.0, 0.5, 0.25).unwrap();

        let mut got = Vec::new();
        for _ in 0..3 {
            let mut buf = [0u8; 256];
            let (n, _) = rx.recv_from(&mut buf).unwrap();
            got.push(decode_message(&buf[..n]).unwrap());
        }

        assert_eq!(got[0].address, "/FB4-02356/color_red");
        assert_eq!(got[0].args, vec![OscArg::Float(100.0)]);
        assert_eq!(got[1].address, "/FB4-02356/color_green");
        assert_eq!(got[1].args, vec![OscArg::Float(50.0)]);
        assert_eq!(got[2].address, "/FB4-02356/color_blue");
        assert_eq!(got[2].args, vec![OscArg::Float(25.0)]);
    }
}
