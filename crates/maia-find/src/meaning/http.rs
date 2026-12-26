//! Asking a server on this computer over HTTP, by hand: one request for each connection, answers
//! read as they arrive, everything bounded, and an end within moments when it is called off.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use maia_base::work::Cancel;

/// Where Ollama listens when nobody says otherwise.
const PORT: u16 = 11434;

/// A server on this computer answers at once or is not there.
const CONNECT: Duration = Duration::from_millis(800);
/// How long a read or a write waits before it looks whether it was called off.
const MOMENT: Duration = Duration::from_millis(100);

/// The longest line of a head or a stream, and the most lines of a head. A server that sends more
/// is none we know.
const LINE: u64 = 64 << 10;
const HEAD: usize = 100;
/// The longest answer read whole: fingerprints for a batch are a few hundred kilobytes.
const BODY: u64 = 16 << 20;

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Trouble {
    /// Nobody listens there.
    Absent,
    /// It was called off.
    Stopped,
    /// The connection broke, or what came is no answer.
    Broken(String),
    /// The server says no.
    Refused(String),
}

impl Trouble {
    /// In words, for the person.
    pub(super) fn text(self) -> String {
        match self {
            Self::Absent => "Ollama isn't running".into(),
            Self::Stopped => "Stopped".into(),
            Self::Broken(why) | Self::Refused(why) => why,
        }
    }
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        Self::Broken(error.to_string())
    }
}

/// The address of a server on this computer. There is no way to make one of another computer:
/// what is asked are the texts of the person's own files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    address: SocketAddr,
}

impl Default for Local {
    fn default() -> Self {
        Self::at(PORT)
    }
}

impl Local {
    /// The server at a port of this computer.
    pub fn at(port: u16) -> Self {
        Self {
            address: (Ipv4Addr::LOCALHOST, port).into(),
        }
    }

    /// Reads the form of `OLLAMA_HOST`: an address, a port or both, `http://` before it or not.
    /// Nothing means the usual place. `None` when it is another computer's.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix("http://").unwrap_or(text);
        let text = text.trim_end_matches('/');
        let (name, port) = match text.rsplit_once(':') {
            // The colons of a bare IPv6 address are not that of a port.
            Some((name, port)) if !name.contains(':') || name.ends_with(']') => {
                (name, port.parse().ok()?)
            }
            _ => (text, PORT),
        };
        let name = name.trim_start_matches('[').trim_end_matches(']');
        let ip = match name {
            "" | "localhost" => Ipv4Addr::LOCALHOST.into(),
            name => name.parse::<IpAddr>().ok()?,
        };
        let ip = match ip {
            // A server told to listen everywhere is asked here.
            ip if ip.is_unspecified() && ip.is_ipv4() => Ipv4Addr::LOCALHOST.into(),
            ip if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
            ip => ip,
        };
        ip.is_loopback().then_some(Self {
            address: (ip, port).into(),
        })
    }

    /// Asks, and gives the answer once its head has come. `silence` is how long the server may
    /// say nothing at a time: a model works for a while before its first word.
    pub(super) fn ask(
        self,
        method: &str,
        path: &str,
        body: &[u8],
        silence: Duration,
        cancel: &Cancel,
    ) -> Result<Answer, Trouble> {
        let stream =
            TcpStream::connect_timeout(&self.address, CONNECT).map_err(|_| Trouble::Absent)?;
        stream.set_read_timeout(Some(MOMENT))?;
        stream.set_write_timeout(Some(MOMENT))?;
        let mut wire = Wire {
            stream,
            silence,
            cancel: cancel.clone(),
        };
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            self.address,
            body.len(),
        );
        let answer = wire
            .write_all(head.as_bytes())
            .and_then(|()| wire.write_all(body))
            .and_then(|()| Answer::read(BufReader::new(wire)));
        answer.map_err(|error| trouble(&error, cancel))
    }
}

/// What a failed read or write means.
fn trouble(error: &io::Error, cancel: &Cancel) -> Trouble {
    if cancel.is_cancelled() {
        Trouble::Stopped
    } else {
        Trouble::Broken(error.to_string())
    }
}

/// A connection that ends when it is called off.
struct Wire {
    stream: TcpStream,
    silence: Duration,
    cancel: Cancel,
}

impl Wire {
    fn wait(&self, mut act: impl FnMut(&TcpStream) -> io::Result<usize>) -> io::Result<usize> {
        let start = Instant::now();
        loop {
            // Not `Interrupted`, which readers take as a reason to try again.
            if self.cancel.is_cancelled() {
                return Err(io::Error::other("Stopped"));
            }
            match act(&self.stream) {
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if start.elapsed() >= self.silence {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "Ollama did not answer in time",
                        ));
                    }
                }
                done => return done,
            }
        }
    }
}

impl Read for Wire {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.wait(|mut stream| stream.read(out))
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.wait(|mut stream| stream.write(bytes))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// How the end of a body is told.
enum Length {
    /// Bytes still to come.
    Bytes(u64),
    /// Pieces with their lengths before them; bytes left of this one, `None` once the last came.
    Pieces(Option<u64>),
    /// All until the connection ends.
    Open,
}

/// An answer whose body is read as it arrives.
pub(super) struct Answer {
    status: u16,
    length: Length,
    from: BufReader<Wire>,
}

impl Answer {
    fn read(mut from: BufReader<Wire>) -> io::Result<Self> {
        let first = line(&mut from)?.unwrap_or_default();
        let mut words = first.split_whitespace();
        let status = words
            .next()
            .filter(|version| version.starts_with("HTTP/1."))
            .and_then(|_| words.next()?.parse().ok())
            .ok_or_else(|| io::Error::other("That is no answer of Ollama"))?;
        let mut length = Length::Open;
        for _ in 0..HEAD {
            let line = line(&mut from)?.unwrap_or_default();
            let Some((name, value)) = line.split_once(':') else {
                return Ok(Self {
                    status,
                    length,
                    from,
                });
            };
            let (name, value) = (name.trim(), value.trim());
            if name.eq_ignore_ascii_case("transfer-encoding") {
                if value.eq_ignore_ascii_case("chunked") {
                    length = Length::Pieces(Some(0));
                }
            } else if name.eq_ignore_ascii_case("content-length")
                && !matches!(length, Length::Pieces(_))
            {
                length = Length::Bytes(value.parse().map_err(io::Error::other)?);
            }
        }
        Err(io::Error::other("The head of the answer never ends"))
    }

    fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The whole answer, read as `T`. A server that says no tells why.
    pub(super) fn json<T: serde::de::DeserializeOwned>(
        mut self,
        cancel: &Cancel,
    ) -> Result<T, Trouble> {
        #[derive(serde::Deserialize)]
        struct No {
            error: String,
        }
        let mut body = Vec::new();
        let read = (&mut self).take(BODY).read_to_end(&mut body);
        read.map_err(|error| trouble(&error, cancel))?;
        if !self.is_ok() {
            let why = serde_json::from_slice(&body).map_or_else(
                |_| format!("Ollama answered {}", self.status),
                |no: No| no.error,
            );
            return Err(Trouble::Refused(why));
        }
        serde_json::from_slice(&body)
            .map_err(|_| Trouble::Broken("Ollama gave an answer that makes no sense".into()))
    }

    /// The answer a line at a time, as `each` says to go on. An answer that says no is given back
    /// as an error.
    pub(super) fn lines(
        self,
        cancel: &Cancel,
        mut each: impl FnMut(&str) -> bool,
    ) -> Result<(), Trouble> {
        if !self.is_ok() {
            return self.json::<serde::de::IgnoredAny>(cancel).map(|_| ());
        }
        let mut body = BufReader::new(self);
        while let Some(line) = line(&mut body).map_err(|error| trouble(&error, cancel))? {
            if !each(&line) {
                break;
            }
        }
        Ok(())
    }
}

impl Read for Answer {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if let Length::Pieces(Some(0)) = self.length {
            // The line that ends the piece before, if there was one, then the next length.
            let mut size = line(&mut self.from)?;
            if size.as_deref() == Some("") {
                size = line(&mut self.from)?;
            }
            let size = size.unwrap_or_default();
            let size = size.split(';').next().unwrap_or_default().trim();
            let size = u64::from_str_radix(size, 16).map_err(io::Error::other)?;
            self.length = Length::Pieces(Some(size).filter(|&size| size > 0));
        }
        let left = match self.length {
            Length::Bytes(left) | Length::Pieces(Some(left)) => left,
            Length::Pieces(None) => 0,
            Length::Open => u64::MAX,
        };
        let read = (&mut self.from).take(left).read(out)?;
        if read == 0 && left > 0 && !out.is_empty() && !matches!(self.length, Length::Open) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let rest = left.saturating_sub(read as u64);
        match &mut self.length {
            Length::Bytes(left) | Length::Pieces(Some(left)) => *left = rest,
            Length::Pieces(None) | Length::Open => {}
        }
        Ok(read)
    }
}

/// The next line without its end; `None` when there is no more.
fn line(from: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    let read = from.take(LINE).read_until(b'\n', &mut line)?;
    if read as u64 == LINE && !line.ends_with(b"\n") {
        return Err(io::Error::other("The answer has a line that never ends"));
    }
    let line = String::from_utf8_lossy(&line);
    Ok((read > 0).then(|| line.trim_end_matches(['\r', '\n']).to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Answers one request with these bytes, then leaves the connection open for a while.
    fn server(answer: Vec<u8>, stay: Duration) -> Local {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        maia_base::work::start("server", move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0; 4096];
            let _ = stream.read(&mut buffer);
            let _ = stream.write_all(&answer);
            std::thread::sleep(stay);
        });
        Local::at(port)
    }

    fn get(answer: &[u8]) -> Result<serde_json::Value, Trouble> {
        let cancel = Cancel::new();
        let server = server(answer.to_vec(), Duration::ZERO);
        server
            .ask("GET", "/", b"", Duration::from_secs(5), &cancel)?
            .json(&cancel)
    }

    #[test]
    fn only_this_computer_is_ever_asked() {
        let at = |text: &str| Local::parse(text).map(|local| local.address.to_string());
        for (text, address) in [
            ("", "127.0.0.1:11434"),
            (" localhost ", "127.0.0.1:11434"),
            (":8080", "127.0.0.1:8080"),
            ("http://127.0.0.1:9/", "127.0.0.1:9"),
            ("0.0.0.0", "127.0.0.1:11434"),
            ("::1", "[::1]:11434"),
            ("[::]:7", "[::1]:7"),
        ] {
            assert_eq!(at(text).as_deref(), Some(address), "{text}");
        }
        for text in [
            "192.168.1.5",
            "ollama.example:11434",
            "localhost.example",
            "127.0.0.1:x",
        ] {
            assert_eq!(at(text), None, "{text}");
        }
    }

    #[test]
    fn answers_come_whole_whichever_way_they_are_cut() {
        let value = serde_json::json!({"a": 1});
        let whole = b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\n{\"a\":1}trailing";
        assert_eq!(get(whole), Ok(value.clone()));
        let pieces = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n{\"a\r\n4;x\r\n\":1}\r\n0\r\n\r\n";
        assert_eq!(get(pieces), Ok(value.clone()));
        assert_eq!(get(b"HTTP/1.0 200 OK\r\n\r\n{\"a\":1}"), Ok(value));
    }

    #[test]
    fn a_no_tells_why() {
        let no = b"HTTP/1.1 404 Not Found\r\n\r\n{\"error\":\"model not found\"}";
        assert_eq!(get(no), Err(Trouble::Refused("model not found".into())));
        let other = b"HTTP/1.1 500 Oh\r\n\r\n<html>";
        assert_eq!(
            get(other),
            Err(Trouble::Refused("Ollama answered 500".into()))
        );
    }

    #[test]
    fn nonsense_is_an_error_not_a_wait() {
        let endless = [b"HTTP/1.1 200 OK\r\nX: ".to_vec(), vec![b'x'; 100_000]].concat();
        let heads = [b"HTTP/1.1 200 OK\r\n".to_vec(), b"X: y\r\n".repeat(200)].concat();
        for answer in [
            b"hello\r\n\r\n".to_vec(),
            Vec::new(),
            endless,
            heads,
            b"HTTP/1.1 200 OK\r\nContent-Length: 70\r\n\r\n{\"a\":1}".to_vec(),
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n".to_vec(),
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nff\r\n{\"a\":1}".to_vec(),
        ] {
            assert!(
                matches!(get(&answer), Err(Trouble::Broken(_))),
                "{answer:?}"
            );
        }
    }

    #[test]
    fn a_silent_server_is_given_up() {
        let ask = |silence: Duration, cancel: &Cancel| {
            let server = server(Vec::new(), Duration::from_secs(3));
            let start = Instant::now();
            let answer = server.ask("GET", "/", b"", silence, cancel);
            assert!(start.elapsed() < Duration::from_millis(1500));
            answer.err()
        };
        let cancel = Cancel::new();
        let late = ask(Duration::from_millis(200), &cancel);
        assert_eq!(
            late,
            Some(Trouble::Broken("Ollama did not answer in time".into()))
        );
        cancel.cancel();
        assert_eq!(
            ask(Duration::from_secs(60), &cancel),
            Some(Trouble::Stopped)
        );
        assert_eq!(Trouble::Absent.text(), "Ollama isn't running");
    }
}
