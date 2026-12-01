//! A small WebSocket client for Archipelago servers.
//!
//! Archipelago wants compressed connections (`permessage-deflate`, RFC 7692) and warns clients
//! that lack them; the general-purpose crate in use elsewhere does not offer that. This client
//! does what is needed here and no more: text messages, TLS or plain, compressed receiving.
//! Reads return after a short poll interval so one thread can serve several sockets.
use crate::{Error, Result};
use base64::Engine;
use flate2::{Decompress, FlushDecompress, Status};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
/// Largest message accepted after decompression (data packages of big multiworlds are several MB).
const MAX_MESSAGE: usize = 256 << 20;

enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Stream {
    /// The socket itself. Timeouts have to be set here: on Windows they belong to the handle
    /// they were set on, a clone of the socket does not share them.
    fn tcp(&self) -> &TcpStream {
        match self {
            Stream::Plain(s) => s,
            Stream::Tls(s) => s.get_ref(),
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Stream::Plain(s) => s.read(buf),
            Stream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Stream::Plain(s) => s.write(buf),
            Stream::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Stream::Plain(s) => s.flush(),
            Stream::Tls(s) => s.flush(),
        }
    }
}

pub struct Client {
    stream: Stream,
    /// Bytes received but not yet consumed.
    buf: Vec<u8>,
    /// Decompressor, if the server agreed to compress. Its history spans messages.
    inflate: Option<Decompress>,
    /// A message that arrives in several frames: (compressed, payload so far).
    partial: Option<(bool, Vec<u8>)>,
    closed: bool,
}

fn net_err(what: &str, e: impl std::fmt::Display) -> Error {
    Error::new("Could not reach the Archipelago server", format!("{what}: {e}")).with_solution("Check the address and port, and that the room is still running.")
}

fn is_timeout(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

fn tls_config() -> Arc<rustls::ClientConfig> {
    static CONFIG: std::sync::OnceLock<Arc<rustls::ClientConfig>> = std::sync::OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
            let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .expect("default TLS versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

impl Client {
    /// Connect, trying TLS first (archipelago.gg) and plain text second (most self-hosted rooms).
    pub fn connect(host: &str, port: u16) -> Result<Self> {
        // the sandbox only lets rooms on this machine through, before a name is even looked up
        if crate::sandbox::active() && !matches!(host, "localhost" | "127.0.0.1" | "::1") {
            return Err(crate::sandbox::refused("A room on the internet"));
        }
        let addr = (host, port)
            .to_socket_addrs()
            .map_err(|e| net_err("The address could not be resolved", e))?
            .next()
            .ok_or_else(|| net_err("The address could not be resolved", host))?;
        let mut errors = vec![];
        for tls in [true, false] {
            let tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| net_err("Connection failed", e))?;
            match Self::handshake(tcp, host, port, tls) {
                Ok(c) => return Ok(c),
                Err(e) => errors.push(format!("{}: {e}", if tls { "wss" } else { "ws" })),
            }
        }
        Err(net_err("The server did not answer like an Archipelago room", errors.join("; ")))
    }

    fn handshake(tcp: TcpStream, host: &str, port: u16, tls: bool) -> std::result::Result<Self, String> {
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_read_timeout(Some(CONNECT_TIMEOUT));
        let _ = tcp.set_write_timeout(Some(CONNECT_TIMEOUT));
        let mut stream = if tls {
            let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
            let conn = rustls::ClientConnection::new(tls_config(), name).map_err(|e| e.to_string())?;
            Stream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)))
        } else {
            Stream::Plain(tcp)
        };
        let key = base64::engine::general_purpose::STANDARD.encode(uuid::Uuid::new_v4().as_bytes());
        let request = format!(
            "GET / HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Extensions: permessage-deflate\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).and_then(|_| stream.flush()).map_err(|e| e.to_string())?;
        // the answer's header block; whatever follows it already belongs to the first frame
        let mut buf = vec![];
        let mut chunk = [0u8; 4096];
        let end = loop {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
            if buf.len() > 64 * 1024 {
                return Err("answer too long".into());
            }
            match stream.read(&mut chunk) {
                Ok(0) => return Err("connection closed".into()),
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(e) => return Err(e.to_string()),
            }
        };
        let head = String::from_utf8_lossy(&buf[..end]).to_string();
        let status = head.lines().next().unwrap_or("");
        if status.split_whitespace().nth(1) != Some("101") {
            return Err(format!("HTTP answer: {status}"));
        }
        let compressed = head.lines().any(|l| {
            let l = l.to_ascii_lowercase();
            l.starts_with("sec-websocket-extensions:") && l.contains("permessage-deflate")
        });
        buf.drain(..end);
        Ok(Self { stream, buf, inflate: compressed.then(|| Decompress::new(false)), partial: None, closed: false })
    }

    /// The server compresses what it sends.
    pub fn compressed(&self) -> bool {
        self.inflate.is_some()
    }

    /// How long [`Client::read`] waits for data before it returns `None`.
    pub fn set_poll(&self, d: Duration) {
        let _ = self.stream.tcp().set_read_timeout(Some(d));
    }

    fn write_frame(&mut self, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
        let mask = *uuid::Uuid::new_v4().as_bytes();
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x80 | opcode);
        match payload.len() {
            n if n < 126 => frame.push(0x80 | n as u8),
            n if n <= 0xffff => {
                frame.push(0x80 | 126);
                frame.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                frame.push(0x80 | 127);
                frame.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        frame.extend_from_slice(&mask[..4]);
        frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        self.stream.write_all(&frame)?;
        self.stream.flush()
    }

    /// Send a text message (uncompressed, which the extension allows).
    pub fn send(&mut self, text: &str) -> Result<()> {
        self.write_frame(0x1, text.as_bytes()).map_err(|e| net_err("Connection lost", e))
    }

    /// Take one complete frame out of the buffer: (fin, rsv1, opcode, payload).
    fn take_frame(&mut self) -> Result<Option<(bool, bool, u8, Vec<u8>)>> {
        let b = &self.buf;
        if b.len() < 2 {
            return Ok(None);
        }
        let (fin, rsv1, opcode) = (b[0] & 0x80 != 0, b[0] & 0x40 != 0, b[0] & 0x0f);
        let masked = b[1] & 0x80 != 0;
        let (len, mut at) = match b[1] & 0x7f {
            126 => {
                if b.len() < 4 {
                    return Ok(None);
                }
                (u16::from_be_bytes([b[2], b[3]]) as usize, 4)
            }
            127 => {
                if b.len() < 10 {
                    return Ok(None);
                }
                (u64::from_be_bytes(b[2..10].try_into().unwrap()) as usize, 10)
            }
            n => (n as usize, 2),
        };
        if len > MAX_MESSAGE {
            return Err(net_err("Connection lost", "message too large"));
        }
        let key = if masked {
            if b.len() < at + 4 {
                return Ok(None);
            }
            at += 4;
            Some([b[at - 4], b[at - 3], b[at - 2], b[at - 1]])
        } else {
            None
        };
        if b.len() < at + len {
            return Ok(None);
        }
        let mut payload = b[at..at + len].to_vec();
        if let Some(k) = key {
            for (i, x) in payload.iter_mut().enumerate() {
                *x ^= k[i % 4];
            }
        }
        self.buf.drain(..at + len);
        Ok(Some((fin, rsv1, opcode, payload)))
    }

    fn inflate(&mut self, mut data: Vec<u8>) -> Result<Vec<u8>> {
        let Some(z) = self.inflate.as_mut() else { return Err(net_err("Connection lost", "compressed message without agreement")) };
        // the sender strips this tail from every message (RFC 7692, 7.2.2)
        data.extend_from_slice(&[0x00, 0x00, 0xff, 0xff]);
        let mut out: Vec<u8> = Vec::with_capacity(data.len() * 4 + 4096);
        let mut pos = 0usize;
        loop {
            // decompress_vec fills the spare capacity; keep some available
            if out.capacity() - out.len() < 16 * 1024 {
                out.reserve(out.len().max(64 * 1024));
            }
            let before = (z.total_in(), z.total_out());
            let status = z.decompress_vec(&data[pos..], &mut out, FlushDecompress::Sync).map_err(|e| net_err("Connection lost", e))?;
            let (consumed, produced) = (z.total_in() - before.0, z.total_out() - before.1);
            pos += consumed as usize;
            if out.len() > MAX_MESSAGE {
                return Err(net_err("Connection lost", "message too large"));
            }
            // a sender may end its stream with a message; the next one then starts afresh
            if status == Status::StreamEnd {
                z.reset(false);
                break;
            }
            // done once all input is used and the output still had room, or nothing moves any more
            if (pos >= data.len() && out.len() < out.capacity()) || (consumed == 0 && produced == 0) {
                break;
            }
        }
        Ok(out)
    }

    /// The next text message, or `None` if none is complete within the poll interval.
    pub fn read(&mut self) -> Result<Option<String>> {
        if self.closed {
            return Err(net_err("Connection closed", "the server closed the connection"));
        }
        loop {
            while let Some((fin, rsv1, opcode, payload)) = self.take_frame()? {
                match opcode {
                    0x8 => {
                        self.closed = true;
                        let _ = self.write_frame(0x8, &payload[..payload.len().min(2)]);
                        return Err(net_err("Connection closed", "the server closed the connection"));
                    }
                    0x9 => self.write_frame(0xA, &payload).map_err(|e| net_err("Connection lost", e))?,
                    0xA => {}
                    0x0 | 0x1 | 0x2 => {
                        let (compressed, mut data) = match (opcode, self.partial.take()) {
                            (0x0, Some((c, mut d))) => {
                                d.extend_from_slice(&payload);
                                (c, d)
                            }
                            (0x0, None) => return Err(net_err("Connection lost", "unexpected continuation")),
                            _ => (rsv1, payload),
                        };
                        if !fin {
                            self.partial = Some((compressed, data));
                            continue;
                        }
                        if compressed {
                            data = self.inflate(data)?;
                        }
                        return String::from_utf8(data).map(Some).map_err(|e| net_err("Unreadable packet", e));
                    }
                    _ => {}
                }
            }
            let mut chunk = [0u8; 32 * 1024];
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    self.closed = true;
                    return Err(net_err("Connection lost", "the server closed the connection"));
                }
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if is_timeout(&e) => return Ok(None),
                Err(e) => return Err(net_err("Connection lost", e)),
            }
        }
    }

    /// Say goodbye properly: send the close frame and wait briefly for the server's answer.
    /// Without that the server only notices seconds later that the client is gone, and the
    /// multiworld chat shows the departure long after the fact.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        let _ = self.write_frame(0x8, &1000u16.to_be_bytes());
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until && !self.closed {
            if self.read().is_err() {
                break;
            }
        }
        self.closed = true;
    }
}

#[cfg(test)]
#[path = "../tests/archipelago_ws.rs"]
mod tests;
