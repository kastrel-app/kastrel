use super::*;
use std::net::TcpListener;

/// A WebSocket server for one plain connection. It drops the TLS attempt that comes first,
/// answers the upgrade with `status` (and the compression extension if `deflate`), then runs
/// `script` on the socket.
fn server(status: &'static str, deflate: bool, script: impl FnOnce(&mut TcpStream) + Send + 'static) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut script = Some(script);
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let mut first = [0u8; 1];
            if s.peek(&mut first).is_err() || first[0] == 0x16 {
                continue; // TLS client hello: hang up
            }
            let mut buf = vec![];
            let mut chunk = [0u8; 1024];
            while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = s.read(&mut chunk).unwrap();
                if n == 0 {
                    return;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            let ext = if deflate { "Sec-WebSocket-Extensions: permessage-deflate\r\n" } else { "" };
            s.write_all(format!("HTTP/1.1 {status}\r\nUpgrade: websocket\r\n{ext}\r\n").as_bytes()).unwrap();
            if let Some(f) = script.take() {
                f(&mut s);
            }
            return;
        }
    });
    port
}

fn frame(fin: bool, rsv1: bool, opcode: u8, payload: &[u8], mask: Option<[u8; 4]>) -> Vec<u8> {
    let mut f = vec![(if fin { 0x80 } else { 0 }) | (if rsv1 { 0x40 } else { 0 }) | opcode];
    let m = if mask.is_some() { 0x80 } else { 0 };
    match payload.len() {
        n if n < 126 => f.push(m | n as u8),
        n if n <= 0xffff => {
            f.push(m | 126);
            f.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            f.push(m | 127);
            f.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    match mask {
        Some(k) => {
            f.extend_from_slice(&k);
            f.extend(payload.iter().enumerate().map(|(i, b)| b ^ k[i % 4]));
        }
        None => f.extend_from_slice(payload),
    }
    f
}

/// Raw deflate of `text` as permessage-deflate sends it (sync flush, tail removed).
fn deflate(c: &mut flate2::Compress, text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 64);
    c.compress_vec(text, &mut out, flate2::FlushCompress::Sync).unwrap();
    assert!(out.ends_with(&[0, 0, 0xff, 0xff]));
    out.truncate(out.len() - 4);
    out
}

/// Reads one client frame (masked) and returns (opcode, payload).
fn read_client_frame(s: &mut TcpStream) -> (u8, Vec<u8>) {
    let mut h = [0u8; 2];
    s.read_exact(&mut h).unwrap();
    let len = match h[1] & 0x7f {
        126 => {
            let mut b = [0u8; 2];
            s.read_exact(&mut b).unwrap();
            u16::from_be_bytes(b) as usize
        }
        127 => {
            let mut b = [0u8; 8];
            s.read_exact(&mut b).unwrap();
            u64::from_be_bytes(b) as usize
        }
        n => n as usize,
    };
    let mut k = [0u8; 4];
    s.read_exact(&mut k).unwrap();
    let mut p = vec![0u8; len];
    s.read_exact(&mut p).unwrap();
    for (i, b) in p.iter_mut().enumerate() {
        *b ^= k[i % 4];
    }
    (h[0] & 0x0f, p)
}

fn read_all(c: &mut Client, n: usize) -> Vec<String> {
    let mut out = vec![];
    let until = Instant::now() + Duration::from_secs(10);
    while out.len() < n && Instant::now() < until {
        if let Some(t) = c.read().unwrap() {
            out.push(t);
        }
    }
    out
}

#[test]
fn frames_of_every_size_and_kind() {
    let port = server("101 Switching Protocols", false, |s| {
        // what the client sends: text in all three length forms
        for want in [5usize, 300, 70_000] {
            let (op, p) = read_client_frame(s);
            assert_eq!((op, p.len()), (1, want));
        }
        let mut out = vec![];
        out.extend(frame(true, false, 0x1, b"small", None));
        out.extend(frame(true, false, 0x1, &[b'm'; 300], None));
        out.extend(frame(true, false, 0x1, &vec![b'l'; 70_000], None));
        out.extend(frame(true, false, 0x1, b"masked", Some([1, 2, 3, 4])));
        out.extend(frame(true, false, 0x9, b"ping", None));
        out.extend(frame(true, false, 0xA, b"pong", None));
        out.extend(frame(true, false, 0x3, b"reserved", None));
        out.extend(frame(false, false, 0x1, b"frag", None));
        out.extend(frame(true, false, 0x0, b"mented", None));
        // sent in pieces, so the client has to wait for the rest of a frame
        for piece in out.chunks(7000) {
            s.write_all(piece).unwrap();
            s.flush().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        let (op, p) = read_client_frame(s);
        assert_eq!((op, p.as_slice()), (0xA, &b"ping"[..]), "ping answered with pong");
        s.write_all(&frame(true, false, 0x8, &1000u16.to_be_bytes(), None)).unwrap();
        let (op, _) = read_client_frame(s);
        assert_eq!(op, 0x8, "close answered");
    });
    let mut c = Client::connect("127.0.0.1", port).unwrap();
    assert!(!c.compressed());
    c.set_poll(Duration::from_millis(50));
    c.send("hello").unwrap();
    c.send(&"x".repeat(300)).unwrap();
    c.send(&"y".repeat(70_000)).unwrap();
    let got = read_all(&mut c, 5);
    assert_eq!(got[0], "small");
    assert_eq!(got[1].len(), 300);
    assert_eq!(got[2].len(), 70_000);
    assert_eq!(got[3], "masked");
    assert_eq!(got[4], "fragmented");
    // the close frame ends the connection
    let until = Instant::now() + Duration::from_secs(5);
    let err = loop {
        match c.read() {
            Err(e) => break e,
            Ok(_) if Instant::now() > until => panic!("no close"),
            Ok(_) => {}
        }
    };
    assert_eq!(err.message, "Connection closed: the server closed the connection");
    assert!(c.read().is_err(), "stays closed");
    c.close(); // nothing left to say
}

#[test]
fn compressed_messages() {
    let port = server("101 Switching Protocols", true, |s| {
        let mut out = vec![];
        // a message that ends its stream, then one in a fresh stream
        let mut whole = flate2::Compress::new(flate2::Compression::default(), false);
        let mut fin = Vec::with_capacity(256);
        whole.compress_vec(b"first", &mut fin, flate2::FlushCompress::Finish).unwrap();
        out.extend(frame(true, true, 0x1, &fin, None));
        let mut c = flate2::Compress::new(flate2::Compression::default(), false);
        out.extend(frame(true, true, 0x1, &deflate(&mut c, b"second"), None));
        // history spans messages; a big one needs more than one round of output space
        let big: Vec<u8> = (0..400_000u32).map(|i| b'a' + (i % 7) as u8).collect();
        let d = deflate(&mut c, &big);
        out.extend(frame(false, true, 0x1, &d[..d.len() / 2], None));
        out.extend(frame(true, false, 0x0, &d[d.len() / 2..], None));
        out.extend(frame(true, false, 0x1, b"plain too", None));
        s.write_all(&out).unwrap();
        // then the server goes away without a close frame
        std::thread::sleep(Duration::from_millis(100));
    });
    let mut c = Client::connect("127.0.0.1", port).unwrap();
    assert!(c.compressed());
    c.set_poll(Duration::from_millis(50));
    let got = read_all(&mut c, 4);
    assert_eq!(got[0], "first");
    assert_eq!(got[1], "second");
    assert_eq!(got[2].len(), 400_000);
    assert_eq!(got[3], "plain too");
    let until = Instant::now() + Duration::from_secs(5);
    let err = loop {
        match c.read() {
            Err(e) => break e,
            Ok(None) if Instant::now() < until => {}
            Ok(x) => panic!("{x:?}"),
        }
    };
    assert!(err.message.contains("closed the connection"));
}

fn one_bad_message(bytes: Vec<u8>, deflate: bool) -> Error {
    let port = server("101 Switching Protocols", deflate, move |s| {
        s.write_all(&bytes).unwrap();
        std::thread::sleep(Duration::from_millis(300));
    });
    let mut c = Client::connect("127.0.0.1", port).unwrap();
    c.set_poll(Duration::from_millis(50));
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match c.read() {
            Err(e) => return e,
            Ok(None) if Instant::now() < until => {}
            Ok(x) => panic!("{x:?}"),
        }
    }
}

#[test]
fn broken_messages_end_the_connection() {
    assert!(one_bad_message(frame(true, false, 0x0, b"x", None), false).message.contains("unexpected continuation"));
    assert!(one_bad_message(frame(true, true, 0x1, b"x", None), false).message.contains("without agreement"));
    assert!(one_bad_message(frame(true, false, 0x1, &[0xff, 0xfe], None), false).title.contains("Could not reach"));
    assert!(one_bad_message(frame(true, true, 0x1, &[0xff; 8], None), true).message.starts_with("Connection lost"));
    let mut huge = vec![0x81, 127];
    huge.extend_from_slice(&(u64::MAX / 2).to_be_bytes());
    assert!(one_bad_message(huge, false).message.contains("message too large"));
}

#[test]
fn handshakes_that_fail() {
    let port = server("404 Not Found", false, |_| {});
    let e = Client::connect("127.0.0.1", port).err().unwrap();
    assert!(e.message.contains("HTTP answer: HTTP/1.1 404 Not Found"), "{}", e.message);
    assert!(e.message.contains("wss: "), "the TLS attempt is reported too: {}", e.message);

    // an answer without an end
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let mut first = [0u8; 1];
            if s.peek(&mut first).is_err() || first[0] == 0x16 {
                continue;
            }
            let mut b = [0u8; 4096];
            let _ = s.read(&mut b);
            let _ = s.write_all(&vec![b'x'; 70 * 1024]);
            std::thread::sleep(Duration::from_millis(200));
            return;
        }
    });
    assert!(Client::connect("127.0.0.1", port).err().unwrap().message.contains("answer too long"));

    // a server that hangs up at once
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming().take(2) {
            drop(s);
        }
    });
    assert!(Client::connect("127.0.0.1", port).is_err());
}

#[test]
fn closing_says_goodbye() {
    let port = server("101 Switching Protocols", false, |s| {
        let (op, p) = read_client_frame(s);
        assert_eq!((op, p), (0x8, 1000u16.to_be_bytes().to_vec()));
        s.write_all(&frame(true, false, 0x8, &1000u16.to_be_bytes(), None)).unwrap();
        let _ = read_client_frame(s);
    });
    let mut c = Client::connect("127.0.0.1", port).unwrap();
    c.set_poll(Duration::from_millis(50));
    c.close();
    assert!(c.read().is_err());
    assert!(is_timeout(&std::io::Error::from(ErrorKind::TimedOut)));
    assert!(!is_timeout(&std::io::Error::from(ErrorKind::Other)));
}
