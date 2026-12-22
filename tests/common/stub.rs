//! A single-thread HTTP/1.1 server for cloud scenarios. It binds
//! `127.0.0.1:0` and answers a scripted list of exchanges in order, recording
//! every request. `std::net` only: it compiles in both feature builds.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// One request as the stub read it. Header names are ASCII-lowercased and
/// values trimmed, in the order sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub method: String,
    pub path_and_query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// What the stub answers one request with.
#[derive(Clone, Debug)]
pub enum Reply {
    Json {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    },
    Bytes {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
    Close,
}

/// One expected request and its answer.
#[derive(Clone, Debug)]
pub struct Exchange {
    pub expect: (String, String),
    pub reply: Reply,
}

impl Exchange {
    pub fn new(method: &str, path_and_query: &str, reply: Reply) -> Exchange {
        Exchange {
            expect: (method.to_string(), path_and_query.to_string()),
            reply,
        }
    }
}

/// A running stub. Dropping it stops the thread, so a test never leaks a
/// listener.
pub struct Stub {
    addr: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Stub {
    /// Bind a loopback port and serve `script` in the order given.
    pub fn start(script: Vec<Exchange>) -> Stub {
        let listener = bind_unrefused();
        let addr = listener.local_addr().expect("stub local address");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let script: VecDeque<Exchange> = script.into();

        let thread_seen = Arc::clone(&seen);
        let thread_stop = Arc::clone(&stop);
        let handle =
            std::thread::spawn(move || serve(&listener, script, &thread_seen, &thread_stop));

        Stub {
            addr,
            seen,
            stop,
            handle: Some(handle),
        }
    }

    /// `http://127.0.0.1:<port>`, with no trailing slash.
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Every recorded request, in arrival order.
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("stub seen lock").clone()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the thread out of `accept`; the stop flag makes it return
        // before reading, so this connection is never recorded. The timeout
        // keeps a wedged thread from hanging the drop. A failed connect (full
        // backlog, timeout, or a thread that already died) leaves the handle
        // detached: a live thread then keeps the listener and its port until
        // its next connection or the end of the test process. Leaking that
        // inside the test process is preferred to a drop that can hang.
        let woke = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1)).is_ok();
        if woke && let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// The URL of a port that was bound and then dropped: a connection to it is
/// refused.
pub fn refused_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind 127.0.0.1:0");
    let addr = listener.local_addr().expect("local address");
    // Record the port before freeing it, so no stub in this process can
    // bind it in between (the kernel may hand a just-freed port out again).
    refused_ports().push(addr.port());
    drop(listener);
    format!("http://{addr}")
}

/// Ports handed out by `refused_url` in this test process.
fn refused_ports() -> std::sync::MutexGuard<'static, Vec<u16>> {
    static PORTS: Mutex<Vec<u16>> = Mutex::new(Vec::new());
    PORTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Bind `127.0.0.1:0`, skipping any port `refused_url` promised stays
/// closed. A skipped listener is held until the end so the next bind cannot
/// return the same port.
fn bind_unrefused() -> TcpListener {
    let mut skipped = Vec::new();
    loop {
        let listener = TcpListener::bind("127.0.0.1:0").expect("stub binds 127.0.0.1:0");
        let port = listener.local_addr().expect("stub local address").port();
        if !refused_ports().contains(&port) {
            return listener;
        }
        skipped.push(listener);
    }
}

fn serve(
    listener: &TcpListener,
    mut script: VecDeque<Exchange>,
    seen: &Mutex<Vec<Seen>>,
    stop: &AtomicBool,
) {
    for conn in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = conn else {
            continue;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let Some(request) = read_request(&stream) else {
            continue;
        };

        seen.lock().expect("stub seen lock").push(request.clone());

        // A transfer-encoded body is not supported: answer 599 without
        // consuming the exchange, so a client that starts chunking gets a
        // clear stub error instead of an empty `body` and a transport error.
        let transfer_encoded = request
            .headers
            .iter()
            .any(|(name, _)| name == "transfer-encoding");
        let matched = !transfer_encoded
            && script.front().is_some_and(|head| {
                head.expect.0 == request.method && head.expect.1 == request.path_and_query
            });
        let reply = if transfer_encoded {
            Reply::Bytes {
                status: 599,
                headers: Vec::new(),
                body: format!(
                    "stub: Transfer-Encoding is not supported: {} {}",
                    request.method, request.path_and_query
                )
                .into_bytes(),
            }
        } else if matched {
            script.pop_front().expect("front checked").reply
        } else {
            Reply::Bytes {
                status: 599,
                headers: Vec::new(),
                body: format!(
                    "stub: unexpected {} {}",
                    request.method, request.path_and_query
                )
                .into_bytes(),
            }
        };
        write_reply(&stream, &reply);
    }
}

/// Read one request. `None` means a malformed request or a read error: the
/// caller drops the connection and records nothing.
fn read_request(stream: &TcpStream) -> Option<Seen> {
    let mut reader = BufReader::new(stream);

    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let request_line = line.trim_end_matches(['\r', '\n']);
    let mut parts = request_line.split(' ');
    let method = parts.next()?.to_string();
    let path_and_query = parts.next()?.to_string();
    let version = parts.next()?;
    if method.is_empty()
        || path_and_query.is_empty()
        || version.is_empty()
        || parts.next().is_some()
    {
        return None;
    }

    let mut headers: Vec<(String, String)> = Vec::new();
    loop {
        let mut header_line = String::new();
        if reader.read_line(&mut header_line).ok()? == 0 {
            return None;
        }
        let header = header_line.trim_end_matches(['\r', '\n']);
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':')?;
        headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
    }

    let transfer_encoded = headers.iter().any(|(name, _)| name == "transfer-encoding");
    let mut body = Vec::new();
    if transfer_encoded {
        // Chunked bodies are not supported. Drain whatever body bytes the
        // client has already sent so the socket closes with FIN, not RST:
        // otherwise the 599 reply can be lost in a transport error.
        let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
        let mut sink = [0u8; 1024];
        loop {
            match reader.read(&mut sink) {
                Ok(0) => break,
                Ok(_) => continue,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    break;
                }
                Err(_) => break,
            }
        }
    } else {
        let len = match headers.iter().find(|(name, _)| name == "content-length") {
            Some((_, value)) => value.parse::<usize>().ok()?,
            None => 0,
        };
        body.resize(len, 0);
        reader.read_exact(&mut body).ok()?;
    }

    Some(Seen {
        method,
        path_and_query,
        headers,
        body,
    })
}

/// Write one reply and let the caller drop the stream. Write errors are
/// ignored: the client may have gone.
fn write_reply(mut stream: &TcpStream, reply: &Reply) {
    let (status, headers, body, content_type) = match reply {
        Reply::Close => return,
        Reply::Json {
            status,
            headers,
            body,
        } => (*status, headers, body.as_bytes(), Some("application/json")),
        Reply::Bytes {
            status,
            headers,
            body,
        } => (*status, headers, body.as_slice(), None),
    };

    let mut out = Vec::new();
    out.extend_from_slice(format!("HTTP/1.1 {status} Stub\r\n").as_bytes());
    if let Some(content_type) = content_type {
        out.extend_from_slice(format!("Content-Type: {content_type}\r\n").as_bytes());
    }
    for (name, value) in headers {
        out.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
    }
    out.extend_from_slice(format!("Content-Length: {}\r\n", body.len()).as_bytes());
    out.extend_from_slice(b"Connection: close\r\n\r\n");
    out.extend_from_slice(body);

    let _ = stream.write_all(&out);
    let _ = stream.flush();
}
