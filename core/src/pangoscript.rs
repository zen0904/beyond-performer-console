use std::{
    io::{self, ErrorKind, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EchoMode {
    None = 0,
    Status = 1,
    Full = 2,
}

#[derive(Debug)]
pub struct TalkClient {
    stream: TcpStream,
    echo: EchoMode,
    read_timeout: Duration,
}

impl TalkClient {
    pub fn connect(host: &str, port: u16) -> io::Result<Self> {
        let addr = (host, port).to_socket_addrs()?.next().ok_or_else(|| {
            io::Error::new(
                ErrorKind::AddrNotAvailable,
                "BEYOND Talk TCP target not found",
            )
        })?;
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(Duration::from_secs(1)))?;
        let mut out = Self {
            stream,
            echo: EchoMode::None,
            read_timeout: Duration::from_millis(80),
        };
        out.set_echo(EchoMode::Status)?;
        Ok(out)
    }

    pub fn set_read_timeout(&mut self, timeout: Duration) {
        self.read_timeout = timeout;
    }

    pub fn set_echo(&mut self, mode: EchoMode) -> io::Result<()> {
        self.write_line(&format!("Echo {}", mode as u8))?;
        self.echo = mode;
        // The Echo command may itself answer if the prior mode already had feedback enabled.
        let _ = self.read_available();
        Ok(())
    }

    pub fn hello(&mut self) -> io::Result<Vec<String>> {
        self.send("Hello")
    }

    pub fn send(&mut self, script: &str) -> io::Result<Vec<String>> {
        let cleaned = script.replace("\r", " ").replace("\n", " ");
        self.write_line(&cleaned)?;
        if self.echo == EchoMode::None {
            return Ok(Vec::new());
        }
        self.read_available()
    }

    pub fn send_many<'a>(
        &mut self,
        scripts: impl IntoIterator<Item = &'a str>,
    ) -> io::Result<Vec<String>> {
        let mut replies = Vec::new();
        for script in scripts {
            replies.extend(self.send(script)?);
        }
        Ok(replies)
    }

    fn write_line(&mut self, text: &str) -> io::Result<()> {
        self.stream.write_all(text.as_bytes())?;
        self.stream.write_all(b"\r\n")?;
        self.stream.flush()
    }

    fn read_available(&mut self) -> io::Result<Vec<String>> {
        self.stream.set_read_timeout(Some(self.read_timeout))?;
        let mut bytes = Vec::new();
        let mut buf = [0u8; 2048];

        loop {
            match self.stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    bytes.extend_from_slice(&buf[..n]);
                    if bytes.ends_with(b"\r\n") && self.echo == EchoMode::Status {
                        break;
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => break,
                Err(e) => return Err(e),
            }
        }

        Ok(String::from_utf8_lossy(&bytes)
            .split(['\r', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };

    #[test]
    fn talk_client_uses_crlf_and_reads_status() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let clone = stream.try_clone().unwrap();
            let mut reader = BufReader::new(clone);

            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, "Echo 1\r\n");

            line.clear();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, "SetBpm 128\r\n");
            stream.write_all(b"OK\r\n").unwrap();
        });

        let mut client = TalkClient::connect("127.0.0.1", port).unwrap();
        let reply = client.send("SetBpm 128").unwrap();
        assert_eq!(reply, vec!["OK"]);
        server.join().unwrap();
    }
}
