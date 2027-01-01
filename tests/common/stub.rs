//! A strict single-thread HTTP/1.1 server for cloud scenarios. It binds
//! `127.0.0.1:0` and answers a scripted list of exchanges in order, recording
//! every request. On drop it fails the test for a request that breaks the
//! server's `docs/api.md` contract, for an unexpected, chunked or unreadable
//! request, for a scripted exchange nobody asked for, and for a panic in its
//! serving thread. The rules are a copy of `yman-tracker-server`'s
//! `docs/api.md`, not of the client. The two opt-outs, `allow_bad_requests()`
//! and `allow_unused()`, each switch off one half. `std::net` only: it
//! compiles in both feature builds.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// One request as the stub read it. Header names are ASCII-lowercased and
/// values trimmed, in the order sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub method: String,
    pub path_and_query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Seen {
    /// Every value of the header `name`, which is ASCII-lowercased, in the
    /// order sent.
    pub fn values(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }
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
    /// Only for the stub's own test: the serving thread panics after reading
    /// the request.
    Panic,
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

/// A running stub. Dropping it stops the serving thread, so a test never
/// leaks a listener, and reports every request that broke a rule, every
/// exchange nobody asked for and every panic of the serving thread: it panics
/// the test, or prints to stderr when the test is already panicking. Use
/// `allow_bad_requests()` and `allow_unused()` to opt out of one half each.
pub struct Stub {
    addr: SocketAddr,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

struct State {
    script: VecDeque<Exchange>,
    seen: Vec<Seen>,
    bad: Vec<String>,
    allow_bad_requests: bool,
    allow_unused: bool,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Stub {
    /// Bind a loopback port and serve `script` in the order given.
    pub fn start(script: Vec<Exchange>) -> Stub {
        let listener = bind_unrefused();
        let addr = listener.local_addr().expect("stub local address");
        let state = Arc::new(Mutex::new(State {
            script: script.into(),
            seen: Vec::new(),
            bad: Vec::new(),
            allow_bad_requests: false,
            allow_unused: false,
        }));
        let stop = Arc::new(AtomicBool::new(false));

        let thread_state = Arc::clone(&state);
        let thread_stop = Arc::clone(&stop);
        let handle = std::thread::spawn(move || serve(&listener, &thread_state, &thread_stop));

        Stub {
            addr,
            state,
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
        lock(&self.state).seen.clone()
    }

    /// Do not report request rules, unexpected requests or requests the stub
    /// cannot read on drop. Only for the stub's own tests, and for a test that
    /// breaks a request rule on purpose.
    pub fn allow_bad_requests(self) -> Stub {
        lock(&self.state).allow_bad_requests = true;
        self
    }

    /// Do not report scripted exchanges nobody requested on drop. Only for
    /// tests that keep exchanges on purpose.
    pub fn allow_unused(self) -> Stub {
        lock(&self.state).allow_unused = true;
        self
    }

    /// Wait until the serving thread has exited, for at most 10 s, and panic
    /// if it has not. Only for the stub's own tests: a drop joins the thread
    /// itself.
    pub fn wait_for_serving_thread(&self) {
        let handle = self
            .handle
            .as_ref()
            .expect("the serving thread is not joined yet");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !handle.is_finished() {
            assert!(
                Instant::now() < deadline,
                "the serving thread did not stop within 10 s"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the thread out of `accept`; the stop flag makes it return
        // before reading, so this connection is never recorded. The connect
        // succeeds when the thread is alive, and is refused when it already
        // exited or panicked; both mean the handle can be joined. Any other
        // error leaves the thread possibly blocked, so the handle is detached
        // and the report names that instead of hanging the drop.
        let woke = match TcpStream::connect_timeout(&self.addr, Duration::from_secs(1)) {
            Ok(_) => true,
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => true,
            Err(_) => false,
        };
        let mut lines: Vec<String> = Vec::new();
        if !woke {
            lines.push("the serving thread could not be stopped".to_string());
        } else if let Some(handle) = self.handle.take()
            && let Err(payload) = handle.join()
        {
            let text = if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else {
                "unknown panic".to_string()
            };
            lines.push(format!("the serving thread panicked: {text}"));
        }
        let (bad, unused) = {
            let state = lock(&self.state);
            let bad = if state.allow_bad_requests {
                Vec::new()
            } else {
                state.bad.clone()
            };
            let unused = if state.allow_unused {
                Vec::new()
            } else {
                state
                    .script
                    .iter()
                    .map(|exchange| {
                        format!(
                            "never requested: {} {}",
                            exchange.expect.0, exchange.expect.1
                        )
                    })
                    .collect()
            };
            (bad, unused)
        };
        lines.extend(bad);
        lines.extend(unused);
        if !lines.is_empty() {
            let report = format!("stub: {}", lines.join("\nstub: "));
            if std::thread::panicking() {
                eprintln!("{report}");
            } else {
                panic!("{report}");
            }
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

enum Rule {
    Get,
    Read(Fields),
    Write(Fields),
    Upload,
    Poke,
}

struct Fields {
    required: &'static [&'static str],
    optional: &'static [&'static str],
    /// The row also accepts every field of `DEFAULTS`.
    defaults: bool,
}

struct Route {
    method: &'static str,
    path: &'static str,
    query: &'static [&'static str],
    rule: Rule,
}

const fn get(path: &'static str, query: &'static [&'static str]) -> Route {
    Route {
        method: "GET",
        path,
        query,
        rule: Rule::Get,
    }
}

const fn write(
    path: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
) -> Route {
    post(path, required, optional, false)
}

const fn write_defaults(
    path: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
) -> Route {
    post(path, required, optional, true)
}

const fn post(
    path: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
    defaults: bool,
) -> Route {
    Route {
        method: "POST",
        path,
        query: &[],
        rule: Rule::Write(Fields {
            required,
            optional,
            defaults,
        }),
    }
}

const DEFAULTS: &[&str] = &[
    "status",
    "priority",
    "type",
    "assignee",
    "due",
    "estimate_minutes",
    "tags",
    "links",
    "relations",
    "relate",
    "waits_on",
];

const ROUTES: &[Route] = &[
    get("/api/server/meta", &[]),
    get("/api/auth/me", &[]),
    get("/api/actors/list", &["disabled"]),
    get("/api/inbox/list", &["unread", "before", "limit"]),
    get("/api/projects/get", &["project", "counts"]),
    get("/api/projects/conversion/get", &["project"]),
    get("/api/projects/state/get", &["project"]),
    get("/api/projects/tags/list", &["project"]),
    get(
        "/api/sync/events",
        &[
            "project", "actor_id", "task_id", "kind", "source", "before", "after", "limit",
        ],
    ),
    get("/api/tasks/get", &["task", "project", "comments_last"]),
    get("/api/tasks/get-many", &["task", "project", "comments_last"]),
    get(
        "/api/tasks/plan",
        &["task", "project", "all", "limit", "long"],
    ),
    get("/api/tasks/log", &["task", "project", "limit", "part"]),
    get("/api/tasks/decisions/list", &["task", "project", "tail"]),
    get(
        "/api/tasks/attachments/download",
        &["attachment_id", "task", "project", "name", "inline"],
    ),
    Route {
        method: "POST",
        path: "/api/tasks/list",
        query: &[],
        rule: Rule::Read(Fields {
            required: &["project"],
            optional: &[
                "statuses", "tags", "types", "assignee", "priority", "related", "q", "all",
                "limit", "long",
            ],
            defaults: false,
        }),
    },
    write_defaults(
        "/api/tasks/create",
        &["project"],
        &["id", "title", "body_md"],
    ),
    write_defaults(
        "/api/tasks/create-from-sections",
        &["project", "sections"],
        &[],
    ),
    write(
        "/api/tasks/update",
        &["task"],
        &[
            "project",
            "title",
            "body_md",
            "base_rev",
            "status",
            "priority",
            "type",
            "assignee",
            "due",
            "estimate_minutes",
            "tags_add",
            "tags_remove",
            "links_add",
            "links_remove",
            "relations_add",
            "relations_remove",
            "relate",
            "unrelate",
            "waits_on",
            "comment",
        ],
    ),
    write("/api/tasks/delete", &["task"], &["project"]),
    write("/api/tasks/claim", &["task"], &["project", "comment"]),
    write("/api/tasks/start", &["task"], &["project", "comment"]),
    write("/api/tasks/done", &["task"], &["project", "comment"]),
    write("/api/tasks/cancel", &["task"], &["project", "comment"]),
    write("/api/tasks/reopen", &["task"], &["project", "comment"]),
    write(
        "/api/tasks/bulk",
        &["tasks", "op"],
        &["project", "set", "comment", "atomic"],
    ),
    write(
        "/api/tasks/comments/create",
        &["task"],
        &["project", "id", "body_md"],
    ),
    write(
        "/api/tasks/decisions/create",
        &["task"],
        &[
            "project",
            "decision",
            "why",
            "evidence_class",
            "evidence",
            "phase",
            "result",
        ],
    ),
    write(
        "/api/tasks/attachments/delete",
        &[],
        &["attachment_id", "task", "project", "name"],
    ),
    write("/api/projects/state/update", &["project"], &["state_md"]),
    write("/api/projects/tags/rename", &["project"], &["from", "to"]),
    write("/api/projects/tags/remove", &["project"], &["tag"]),
    write("/api/inbox/mark-read", &[], &["ids", "all"]),
    Route {
        method: "POST",
        path: "/api/tasks/attachments/upload",
        query: &["task", "project", "replace"],
        rule: Rule::Upload,
    },
    Route {
        method: "POST",
        path: "/api/mirror/poke/",
        query: &[],
        rule: Rule::Poke,
    },
];

fn check_key(request: &Seen, errors: &mut Vec<String>) {
    let values = request.values("idempotency-key");
    let valid = values.len() == 1
        && !values[0].is_empty()
        && values[0].len() <= 64
        && values[0]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !valid {
        errors.push(format!("needs one valid Idempotency-Key, got {values:?}"));
    }
}

fn check_content_type(request: &Seen, wanted: &str, errors: &mut Vec<String>) {
    let values = request.values("content-type");
    let valid = values.len() == 1
        && values[0]
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            == wanted;
    if !valid {
        errors.push(format!("needs Content-Type {wanted}, got {values:?}"));
    }
}

#[cfg(feature = "cloud")]
fn check_json_body(body: &[u8], fields: &Fields, bulk: bool, errors: &mut Vec<String>) {
    let Ok(text) = std::str::from_utf8(body) else {
        errors.push("the body is not a JSON object".to_string());
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        errors.push("the body is not a JSON object".to_string());
        return;
    };
    let Some(object) = value.as_object() else {
        errors.push("the body is not a JSON object".to_string());
        return;
    };
    for name in object.keys() {
        let known = fields.required.contains(&name.as_str())
            || fields.optional.contains(&name.as_str())
            || (fields.defaults && DEFAULTS.contains(&name.as_str()));
        if !known {
            errors.push(format!("unknown field {name}"));
        }
    }
    for name in fields.required {
        if object.get(*name).is_none_or(|value| value.is_null()) {
            errors.push(format!("missing field {name}"));
        }
    }
    if bulk {
        let op_is_set = object.get("op").and_then(|value| value.as_str()) == Some("set");
        let set = object.get("set");
        if op_is_set {
            let Some(set) = set.and_then(|value| value.as_object()) else {
                errors.push("set goes with op set, and only with it".to_string());
                return;
            };
            const SET_FIELDS: &[&str] = &[
                "title",
                "status",
                "priority",
                "type",
                "assignee",
                "due",
                "estimate_minutes",
                "tags_add",
                "tags_remove",
                "links_add",
                "links_remove",
            ];
            for name in set.keys() {
                if !SET_FIELDS.contains(&name.as_str()) {
                    errors.push(format!("unknown field set.{name}"));
                }
            }
        } else if set.is_some() {
            errors.push("set goes with op set, and only with it".to_string());
        }
    }
}

#[cfg(not(feature = "cloud"))]
fn check_json_body(_body: &[u8], _fields: &Fields, _bulk: bool, errors: &mut Vec<String>) {
    errors.push("a JSON body cannot be checked without the cloud feature".to_string());
}

fn check_upload(request: &Seen, errors: &mut Vec<String>) {
    check_key(request, errors);
    let values = request.values("content-type");
    let content_type = if values.len() == 1
        && values[0]
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("multipart/form-data")
    {
        values[0]
    } else {
        errors.push(format!(
            "needs Content-Type multipart/form-data, got {values:?}"
        ));
        return;
    };
    let boundary = content_type
        .split(';')
        .skip(1)
        .filter_map(|param| param.trim().split_once('='))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("boundary"))
        .map(|(_, value)| value.trim().trim_matches('"').to_string())
        .filter(|boundary| !boundary.is_empty());
    let Some(boundary) = boundary else {
        errors.push("the body is not multipart with the boundary of its Content-Type".to_string());
        return;
    };
    let text: String = request.body.iter().map(|&byte| byte as char).collect();
    let opening = format!("--{boundary}\r\n");
    let closing = format!("\r\n--{boundary}--");
    let Some((inner, tail)) = text
        .strip_prefix(&opening)
        .and_then(|rest| rest.split_once(&closing))
    else {
        errors.push("the body is not multipart with the boundary of its Content-Type".to_string());
        return;
    };
    match tail {
        "\r\n" => {}
        "" => {
            errors.push(
                "the body is not multipart with the boundary of its Content-Type".to_string(),
            );
            return;
        }
        _ => {
            errors.push("the body goes on after its closing delimiter".to_string());
            return;
        }
    }
    let separator = format!("\r\n--{boundary}\r\n");
    let mut names: Vec<String> = Vec::new();
    for part in inner.split(&separator) {
        let head = match part.strip_prefix("\r\n") {
            Some(_) => "",
            None => match part.split_once("\r\n\r\n") {
                Some((head, _)) => head,
                None => {
                    errors.push("a part has no empty line after its headers".to_string());
                    continue;
                }
            },
        };
        let name = head
            .split("\r\n")
            .find_map(|line| {
                let (header, value) = line.split_once(':')?;
                header
                    .trim()
                    .eq_ignore_ascii_case("content-disposition")
                    .then_some(value)
            })
            .and_then(|value| {
                let mut params = value.split(';');
                if !params.next()?.trim().eq_ignore_ascii_case("form-data") {
                    return None;
                }
                params.find_map(|param| {
                    let (key, value) = param.split_once('=')?;
                    if !key.trim().eq_ignore_ascii_case("name") {
                        return None;
                    }
                    let quoted = value.trim().strip_prefix('"')?;
                    quoted.strip_suffix('"')
                })
            });
        match name {
            Some("file") => names.push("file".to_string()),
            Some("name") => names.push("name".to_string()),
            Some(name) => errors.push(format!("unknown part {name:?}")),
            None => errors.push("a part has no name".to_string()),
        }
    }
    let files = names.iter().filter(|name| *name == "file").count();
    let name_fields = names.iter().filter(|name| *name == "name").count();
    if files == 0 || name_fields > 1 {
        errors.push(format!(
            "needs a file part and at most one name part, got {names:?}"
        ));
    }
}

fn check(request: &Seen) -> Vec<String> {
    let mut errors = Vec::new();
    let (path, query) = match request.path_and_query.split_once('?') {
        Some((path, query)) => (path, query),
        None => (request.path_and_query.as_str(), ""),
    };
    let route = ROUTES.iter().find(|route| {
        if route.method != request.method {
            return false;
        }
        if matches!(&route.rule, Rule::Poke) {
            return path
                .strip_prefix(route.path)
                .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'));
        }
        route.path == path
    });
    let Some(route) = route else {
        errors.push("unknown route".to_string());
        return errors;
    };
    for piece in query.split('&').filter(|piece| !piece.is_empty()) {
        let name = piece.split_once('=').map_or(piece, |(name, _)| name);
        if !route.query.contains(&name) {
            errors.push(format!("unknown query parameter {name}"));
        }
    }
    match &route.rule {
        Rule::Get => {
            if !request.body.is_empty() {
                errors.push("takes no body".to_string());
            }
        }
        Rule::Read(fields) => {
            check_content_type(request, "application/json", &mut errors);
            check_json_body(&request.body, fields, false, &mut errors);
        }
        Rule::Write(fields) => {
            check_key(request, &mut errors);
            check_content_type(request, "application/json", &mut errors);
            check_json_body(
                &request.body,
                fields,
                route.path == "/api/tasks/bulk",
                &mut errors,
            );
        }
        Rule::Upload => {
            check_upload(request, &mut errors);
        }
        Rule::Poke => {
            if !request.body.is_empty() {
                errors.push("takes no body".to_string());
            }
            if request
                .headers
                .iter()
                .any(|(name, _)| name == "authorization" || name == "cookie")
            {
                errors.push("a poke takes no credential".to_string());
            }
        }
    }
    errors
}

fn serve(listener: &TcpListener, state: &Mutex<State>, stop: &AtomicBool) {
    for conn in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = conn else {
            continue;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let Some(request) = read_request(&stream) else {
            lock(state).bad.push("unreadable request".to_string());
            continue;
        };

        lock(state).seen.push(request.clone());

        // A transfer-encoded body is not supported: answer 599 without
        // consuming the exchange, so a client that starts chunking gets a
        // clear stub error instead of an empty `body` and a transport error.
        let transfer_encoded = request
            .headers
            .iter()
            .any(|(name, _)| name == "transfer-encoding");
        let matched = !transfer_encoded && {
            let state = lock(state);
            state.script.front().is_some_and(|head| {
                head.expect.0 == request.method && head.expect.1 == request.path_and_query
            })
        };
        let reply = if transfer_encoded {
            let text = format!(
                "Transfer-Encoding is not supported: {} {}",
                request.method, request.path_and_query
            );
            lock(state).bad.push(text.clone());
            Reply::Bytes {
                status: 599,
                headers: Vec::new(),
                body: format!("stub: {text}").into_bytes(),
            }
        } else if matched {
            let rules = check(&request);
            let mut state = lock(state);
            for rule in rules {
                state.bad.push(format!(
                    "{} {}: {rule}",
                    request.method, request.path_and_query
                ));
            }
            state.script.pop_front().expect("front checked").reply
        } else {
            let text = format!("unexpected {} {}", request.method, request.path_and_query);
            lock(state).bad.push(text.clone());
            Reply::Bytes {
                status: 599,
                headers: Vec::new(),
                body: format!("stub: {text}").into_bytes(),
            }
        };
        write_reply(&stream, &reply);
    }
}

/// Read one request. `None` means a malformed request or a read error: the
/// caller drops the connection and records an unreadable request.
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
        Reply::Panic => panic!("reply panicked on purpose"),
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
