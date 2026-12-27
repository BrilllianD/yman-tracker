//! One private HTTP core for every cloud command (cloud §4, §7).
//!
//! [`Client`] builds the `ureq` agent once: timeouts, the user agent and
//! `Accept` header, no redirect following (the bearer token must not travel to
//! another host), and the proxy from the environment except for loopback.
//! [`Client::read`] and its neighbours then either parse a `2xx` body with `serde_json` or hands
//! status and body to [`refusal::error_for`]. The commands not yet moved to the
//! `/api` addresses still go to `/api/v1` through [`Client::get`] and its
//! neighbours, whose refusals [`error_for`] words. Every request names this
//! build in `Client-Version`. [`poke`] is the one request outside `Client`: a
//! credential-free `POST` to the mirror's poke URL.
//!
//! Transport failures are classified by [`classify`], which decides exit 5
//! (retried once) from exit 1; a pure function, so the timeout and TLS cases
//! are unit-tested without a real wait or a real certificate.

use crate::cloud::Target;
use crate::cloud::refusal;
use crate::cloud::token;
use crate::cloud::wire;
use crate::errors::{NotFound, Unreachable};
use anyhow::{Result, anyhow};
use serde::Deserialize;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::cell::Cell;
use std::io::{ErrorKind, Read, Write};
use std::thread;
use std::time::Duration;
use ureq::http::{HeaderMap, HeaderValue, Method};
use ureq::middleware::MiddlewareNext;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Proxy, SendBody};

/// Connect timeout, cloud §4.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Whole-request timeout, cloud §4.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Whole-request timeout for an attachment transfer: an upload may take up
/// to 10 minutes (cloud §4).
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(600);
/// Whole-request timeout for a mirror poke: an unreachable mirror may delay
/// `sync` by this much, never fail it (git-mirror §5).
const POKE_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest `429` wait the client takes on itself, cloud §4.
const MAX_RETRY_AFTER: u64 = 10;

/// Words the refusal of one non-`2xx` answer: the configured URL and project,
/// the id the command sent, the status and the body.
type Mapper = fn(&str, &str, Option<&str>, u16, &str) -> anyhow::Error;

/// What one request through [`Client::exchange`] sends: a read with its
/// query or its body, a write with its method, body, content type and `Idempotency-Key`,
/// or an attachment download. The key lives here so every attempt of that
/// call reuses it.
enum Req<'a> {
    Read(&'a [(&'a str, String)]),
    /// A reading `POST`: its arguments are a JSON body and it changes
    /// nothing, so it has no `Idempotency-Key`.
    Ask(&'a [u8]),
    Write {
        method: &'a Method,
        body: &'a [u8],
        key: &'a str,
        content_type: &'a str,
        /// An attachment transfer gets the 10-minute timeout, everything
        /// else the ordinary one.
        transfer: bool,
    },
    /// A `GET` whose body streams to the caller, with no size limit.
    Download,
}

impl Req<'_> {
    fn timeout(&self) -> Duration {
        match self {
            Req::Read(_) | Req::Ask(_) => REQUEST_TIMEOUT,
            Req::Write { transfer: true, .. } => TRANSFER_TIMEOUT,
            Req::Write { .. } => REQUEST_TIMEOUT,
            Req::Download => TRANSFER_TIMEOUT,
        }
    }
}

/// A cloud client for one target. No `Debug`: it holds the token.
pub struct Client {
    agent: Agent,
    /// `Target.url` as configured, never the request URL.
    url: String,
    project: String,
    token: String,
    /// `<host>:<port>` of the proxy in use, for the transport-error suffix.
    proxy: Option<String>,
    /// Whether the `YMAN_ACTOR` check has run: the warning is once per
    /// invocation, however many writes follow.
    actor_checked: Cell<bool>,
    /// Whether the note about a newer `yman` has been printed: once per
    /// invocation.
    outdated_told: Cell<bool>,
}

impl Client {
    pub fn new(target: &Target) -> Result<Client> {
        Self::with_token(target, token::read(&target.url)?)
    }

    /// A client for a token that is not stored yet: `yman login` checks the
    /// token with `/api/auth/me` before it writes the credentials file.
    pub fn with_token(target: &Target, token: String) -> Result<Client> {
        let proxy = proxy_for(&target.url)?;
        let proxy_note = proxy.as_ref().map(|p| format!("{}:{}", p.host(), p.port()));
        Ok(Client {
            agent: agent(proxy, REQUEST_TIMEOUT),
            url: target.url.clone(),
            project: target.project.clone(),
            token,
            proxy: proxy_note,
            actor_checked: Cell::new(false),
            outdated_told: Cell::new(false),
        })
    }

    /// `GET <url>/api<path>`; `path` is "/tasks/get" and the like.
    pub fn read<T: DeserializeOwned>(&self, path: &str, query: &[(&str, String)]) -> Result<T> {
        let path = format!("/api{path}");
        self.call(None, &path, Req::Read(query), refusal::error_for)
    }

    /// [`read`](Self::read) for a request about one id given on the command
    /// line: it sends `task` and `project` itself, and `id` words `task <id>
    /// not found`.
    pub fn read_task<T: DeserializeOwned>(
        &self,
        path: &str,
        id: &str,
        more: &[(&str, String)],
    ) -> Result<T> {
        let mut query = vec![("task", id.to_string()), ("project", self.project.clone())];
        query.extend_from_slice(more);
        let path = format!("/api{path}");
        self.call(Some(id), &path, Req::Read(&query), refusal::error_for)
    }

    /// A reading `POST <url>/api<path>`: a JSON body, no `Idempotency-Key`
    /// and no `YMAN_ACTOR` check.
    pub fn ask<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T> {
        let bytes = serde_json::to_vec(body)?;
        let path = format!("/api{path}");
        self.call(None, &path, Req::Ask(&bytes), refusal::error_for)
    }

    /// `GET <url>/api/v1<path>`, with `path` starting at the slash.
    pub fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, String)]) -> Result<T> {
        self.call_v1(None, path, Req::Read(query))
    }

    /// [`get`](Self::get) for a request about one id given on the command
    /// line: a `task_not_found` is worded `task <id> not found` from `id`,
    /// never from the server's message.
    pub fn get_task<T: DeserializeOwned>(
        &self,
        id: &str,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T> {
        self.call_v1(Some(id), path, Req::Read(query))
    }

    /// A write: one request with `body`, and one `Idempotency-Key` for the
    /// whole call, shared by both retries inside it (api §4). A second
    /// [`send`](Self::send) on this client mints a new key, so it is never
    /// answered with the first write's replay. On its first call this also
    /// runs the once-per-invocation `YMAN_ACTOR` check.
    pub fn send<B: Serialize, T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
    ) -> Result<T> {
        self.check_actor_once()?;
        let key = idempotency_key();
        let bytes = serde_json::to_vec(body)?;
        self.call_v1(
            None,
            path,
            Req::Write {
                method: &method,
                body: &bytes,
                key: &key,
                content_type: "application/json",
                transfer: false,
            },
        )
    }

    /// An attachment upload: one `POST` with a hand-built body and its own
    /// content type. It shares [`send`](Self::send)'s key rule (one key per
    /// call, reused by the retry) and gets the transfer timeout.
    pub fn upload<T: DeserializeOwned>(
        &self,
        path: &str,
        content_type: &str,
        body: &[u8],
    ) -> Result<T> {
        self.check_actor_once()?;
        let key = idempotency_key();
        let method = Method::POST;
        self.call_v1(
            None,
            path,
            Req::Write {
                method: &method,
                body,
                key: &key,
                content_type,
                transfer: true,
            },
        )
    }

    /// An attachment download: one `GET` whose body streams, unchanged and
    /// with no size limit, into `out`. Nothing is written before a `2xx`
    /// arrives, so every error before the first body byte leaves `out`
    /// untouched; a transfer cut midway keeps the bytes already written and
    /// fails as exit 5.
    pub fn download(&self, id: &str, path: &str, out: &mut dyn Write) -> Result<()> {
        let url = format!("{}/api/v1{path}", self.url);
        let response = self.exchange(Some(id), &url, &Req::Download, error_for)?;
        let mut reader = response.into_body().into_with_config().reader();
        let mut buf = [0u8; 64 * 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => out.write_all(&buf[..n])?,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                // The status arrived, so there is nothing left to retry.
                Err(e) => return Err(self.reach(self.failure(&ureq::Error::from(e)))),
            }
        }
        out.flush()?;
        Ok(())
    }

    /// The `YMAN_ACTOR` check runs once per invocation, however many writes
    /// follow.
    fn check_actor_once(&self) -> Result<()> {
        if !self.actor_checked.get() {
            self.warn_actor()?;
            self.actor_checked.set(true);
        }
        Ok(())
    }

    /// `YMAN_ACTOR` cannot override the token's actor in cloud mode; when it
    /// is set and names neither the handle nor an alias, say so once.
    fn warn_actor(&self) -> Result<()> {
        let Some(raw) = std::env::var_os("YMAN_ACTOR") else {
            return Ok(());
        };
        let value = crate::task::one_line(&raw.to_string_lossy());
        if value.is_empty() {
            return Ok(());
        }
        let me: wire::Me = self.get("/auth/me", &[])?;
        if actor_ignored(&value, &me.actor.handle, &me.actor.aliases) {
            eprintln!(
                "warning: YMAN_ACTOR \"{value}\" ignored in cloud mode; acting as {}",
                me.actor.handle
            );
        }
        Ok(())
    }

    /// `/projects/<KEY><rest>`, the key percent-encoded.
    pub fn project(&self, rest: &str) -> String {
        format!("/projects/{}{rest}", encode(&self.project))
    }

    /// [`call`](Self::call) for a request under `/api/v1`.
    fn call_v1<T: DeserializeOwned>(
        &self,
        sent_id: Option<&str>,
        path: &str,
        req: Req<'_>,
    ) -> Result<T> {
        self.call(sent_id, &format!("/api/v1{path}"), req, error_for)
    }

    /// The request core. `path` is the whole path under the configured URL;
    /// `sent_id` is the id a "task not found" message is worded from.
    fn call<T: DeserializeOwned>(
        &self,
        sent_id: Option<&str>,
        path: &str,
        req: Req<'_>,
        mapper: Mapper,
    ) -> Result<T> {
        let url = format!("{}{path}", self.url);
        let response = self.exchange(sent_id, &url, &req, mapper)?;
        let status = response.status().as_u16();
        let body = match response.into_body().read_to_string() {
            Ok(body) => body,
            // The status arrived, so there is nothing left to retry.
            Err(e) => return Err(self.reach(self.failure(&e))),
        };
        // A `204` has no body; a caller that reads nothing (`IgnoredAny`)
        // still expects JSON.
        let body: &str = if status == 204 { "null" } else { &body };
        serde_json::from_str::<T>(body).map_err(|_| unexpected(&self.url))
    }

    /// The retry loop of one request: a transport failure is retried once; a
    /// short `429` is read as text, slept and retried once. A `2xx` comes
    /// back with its body unread, so [`download`](Self::download) can stream
    /// it; any other status is mapped to its error here.
    fn exchange(
        &self,
        sent_id: Option<&str>,
        url: &str,
        req: &Req<'_>,
        mapper: Mapper,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        let mut attempt = 1;
        loop {
            let response = match self.transmit(url, req) {
                Ok(response) => response,
                // A failure before any response is retried once.
                Err(e) => match self.failure(&e) {
                    Failure::Unreachable(_) if attempt == 1 => {
                        attempt += 1;
                        continue;
                    }
                    failure => return Err(self.reach(failure)),
                },
            };
            let status = response.status().as_u16();
            // A `426` already says that this `yman` is too old.
            if status != 426 {
                self.note_outdated(response.headers());
            }
            if (200..300).contains(&status) {
                return Ok(response);
            }
            let body = match response.into_body().read_to_string() {
                Ok(body) => body,
                // The status arrived, so there is nothing left to retry.
                Err(e) => return Err(self.reach(self.failure(&e))),
            };
            if status == 429
                && attempt == 1
                && let Some(secs) = retry_after_secs(&body)
                && secs <= MAX_RETRY_AFTER
            {
                thread::sleep(Duration::from_secs(secs));
                attempt += 1;
                continue;
            }
            if (300..400).contains(&status) {
                // A redirect is never followed, so its body is not an answer.
                return Err(unexpected(&self.url));
            }
            return Err(mapper(&self.url, &self.project, sent_id, status, &body));
        }
    }

    /// Tell the user once that the server knows a newer `yman` than this one.
    fn note_outdated(&self, headers: &HeaderMap) {
        if self.outdated_told.get() {
            return;
        }
        let Some(current) = headers
            .get("client-outdated")
            .and_then(|value| value.to_str().ok())
        else {
            return;
        };
        let own = env!("CARGO_PKG_VERSION");
        if newer(current, own) {
            eprintln!("note: yman {current} is available; this is {own}");
            self.outdated_told.set(true);
        }
    }

    fn transmit(
        &self,
        url: &str,
        req: &Req<'_>,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        match req {
            Req::Read(query) => {
                let mut request = self.agent.get(url);
                for (key, value) in *query {
                    request = request.query(*key, value);
                }
                request = request.header("Authorization", format!("Bearer {}", self.token));
                request.call()
            }
            Req::Ask(body) => {
                let request = ureq::http::Request::builder()
                    .method(Method::POST)
                    .uri(url)
                    .header("Authorization", format!("Bearer {}", self.token))
                    .header("Content-Type", "application/json")
                    .body(*body);
                self.run_with_timeout(request, req)
            }
            Req::Write {
                method,
                body,
                key,
                content_type,
                ..
            } => {
                let request = ureq::http::Request::builder()
                    .method((*method).clone())
                    .uri(url)
                    .header("Authorization", format!("Bearer {}", self.token))
                    .header("Content-Type", *content_type)
                    .header("Idempotency-Key", *key)
                    .body(*body);
                self.run_with_timeout(request, req)
            }
            Req::Download => {
                let request = ureq::http::Request::builder()
                    .method(Method::GET)
                    .uri(url)
                    .header("Authorization", format!("Bearer {}", self.token))
                    .body(());
                self.run_with_timeout(request, req)
            }
        }
    }

    /// Run one configured request with its own timeout. A transfer gets its
    /// longer one per request; the agent's default stays at the ordinary one.
    fn run_with_timeout<B: ureq::AsSendBody>(
        &self,
        request: Result<ureq::http::Request<B>, ureq::http::Error>,
        req: &Req<'_>,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        match request {
            Ok(request) => {
                let request = self
                    .agent
                    .configure_request(request)
                    .timeout_global(Some(req.timeout()))
                    .build();
                self.agent.run(request)
            }
            Err(e) => Err(ureq::Error::Http(e)),
        }
    }

    /// `classify`, with the proxy named in the reason when one is in use.
    fn failure(&self, e: &ureq::Error) -> Failure {
        match (&self.proxy, classify(e)) {
            (Some(proxy), Failure::Unreachable(why)) => {
                Failure::Unreachable(format!("{why} (proxy {proxy})"))
            }
            (Some(proxy), Failure::Fatal(why)) => Failure::Fatal(format!("{why} (proxy {proxy})")),
            (None, failure) => failure,
        }
    }

    /// A transport failure as the command's error: exit 5 or exit 1.
    fn reach(&self, failure: Failure) -> anyhow::Error {
        match failure {
            Failure::Unreachable(why) => {
                Unreachable::new(format!("cannot reach {}: {why}", self.url)).into()
            }
            Failure::Fatal(why) => anyhow!("cannot reach {}: {why}", self.url),
        }
    }
}

/// Whether the version `theirs` is newer than `own`. The three numbers decide,
/// then a release is newer than a pre-release of it; two pre-releases are
/// equal. A text that is not a version is never newer.
fn newer(theirs: &str, own: &str) -> bool {
    match (version(theirs), version(own)) {
        (Some(theirs), Some(own)) => theirs > own,
        _ => false,
    }
}

/// `major.minor.patch` with an optional `-pre` and `+build`, as its three
/// numbers and whether it is a release. Only ASCII letters, digits, `.`, `+`
/// and `-` pass, so a version is safe to print.
fn version(text: &str) -> Option<([u64; 3], bool)> {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b".+-".contains(&b);
    if !text.bytes().all(allowed) {
        return None;
    }
    let (text, build) = match text.split_once('+') {
        Some((text, build)) => (text, Some(build)),
        None => (text, None),
    };
    let (core, pre) = match text.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text, None),
    };
    if build == Some("") || pre == Some("") {
        return None;
    }
    let mut parts = core.split('.');
    let mut numbers = [0u64; 3];
    for number in &mut numbers {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some((numbers, pre.is_none()))
}

/// Whether `YMAN_ACTOR` names nobody on the server: the handle and every alias
/// compare case-insensitively.
fn actor_ignored(value: &str, handle: &str, aliases: &[String]) -> bool {
    let value = value.to_lowercase();
    value != handle.to_lowercase() && !aliases.iter().any(|a| a.to_lowercase() == value)
}

/// The `Idempotency-Key` of one write (api §4): a UUID v7 minted per
/// [`Client::send`] call, never stored on the client.
fn idempotency_key() -> String {
    let ms = chrono::Utc::now().timestamp_millis() as u64;
    uuid_v7(ms, rand::random())
}

/// A UUID v7 (RFC 9562) from a millisecond timestamp and ten random bytes:
/// 48-bit big-endian time, version 7 and the RFC variant.
fn uuid_v7(ms: u64, random: [u8; 10]) -> String {
    let mut bytes = [0u8; 16];
    bytes[..6].copy_from_slice(&ms.to_be_bytes()[2..]);
    bytes[6] = 0x70 | (random[0] & 0x0F);
    bytes[7] = random[1];
    bytes[8] = 0x80 | (random[2] & 0x3F);
    bytes[9..].copy_from_slice(&random[3..]);
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// One `POST` to the mirroring server's poke URL: no credential, no body, one
/// attempt. The server always answers `202`; any other status is a failure.
pub fn poke(url: &str) -> Result<()> {
    url.parse::<ureq::http::Uri>()
        .map_err(|_| anyhow!("invalid url"))?;
    let proxy = proxy_for(url)?;
    let proxy_note = proxy.as_ref().map(|p| format!("{}:{}", p.host(), p.port()));
    let response = match agent(proxy, POKE_TIMEOUT).post(url).send_empty() {
        Ok(response) => response,
        Err(e) => {
            let why = match &proxy_note {
                Some(note) => format!("{e} (proxy {note})"),
                None => e.to_string(),
            };
            return Err(anyhow!("{why}"));
        }
    };
    let status = response.status().as_u16();
    if status == 202 {
        Ok(())
    } else {
        Err(anyhow!("unexpected status {status}"))
    }
}

/// The `ureq` agent every request goes through: the timeouts, the user agent,
/// `Client-Version` and `Accept` headers, no redirect following, and the
/// caller's proxy.
fn agent(proxy: Option<Proxy>, timeout: Duration) -> Agent {
    Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(timeout))
        .user_agent(format!("yman/{}", env!("CARGO_PKG_VERSION")))
        .accept("application/json")
        .middleware(
            |mut request: ureq::http::Request<SendBody>, next: MiddlewareNext| {
                request.headers_mut().insert(
                    "client-version",
                    HeaderValue::from_static(concat!("yman/", env!("CARGO_PKG_VERSION"))),
                );
                next.handle(request)
            },
        )
        .max_redirects(0)
        .max_redirects_will_error(false)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .proxy(proxy)
        .build()
        .new_agent()
}

/// The proxy from the environment, unless the target is loopback or listed in
/// `NO_PROXY`.
fn proxy_for(url: &str) -> Result<Option<Proxy>> {
    let Some(proxy) = Proxy::try_from_env() else {
        return Ok(None);
    };
    let uri = parse_url(url)?;
    let loopback = matches!(
        uri.host(),
        Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
    );
    if loopback || proxy.is_no_proxy(&uri) {
        return Ok(None);
    }
    Ok(Some(proxy))
}

/// The configured URL as a URI, for the loopback and `NO_PROXY` checks.
fn parse_url(url: &str) -> Result<ureq::http::Uri> {
    url.parse().map_err(|_| anyhow!("invalid cloud url {url}"))
}

/// The answer when the body is not the shape expected: a `2xx` that does not
/// parse, or a `3xx` (never followed, so its body is not an answer).
pub(super) fn unexpected(url: &str) -> anyhow::Error {
    anyhow!("unexpected answer from {url}; the server may be newer than this yman")
}

/// Whether a transport failure means no usable answer (exit 5) or a local
/// fault such as a certificate the client will not accept (exit 1).
fn classify(e: &ureq::Error) -> Failure {
    let unreachable = match e {
        ureq::Error::Timeout(_)
        | ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::ConnectProxyFailed(_)
        | ureq::Error::BodyStalled => true,
        // rustls reports a certificate or handshake failure as `InvalidData`;
        // every other I/O error means the connection died.
        ureq::Error::Io(io) => io.kind() != ErrorKind::InvalidData,
        _ => false,
    };
    if unreachable {
        Failure::Unreachable(e.to_string())
    } else {
        Failure::Fatal(e.to_string())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Unreachable(String),
    Fatal(String),
}

/// The wait a `429` body asks for: `params.retry_after_secs`, or
/// `error.details.retry_after_secs` under `/api/v1`.
fn retry_after_secs(body: &str) -> Option<u64> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    value
        .pointer("/params/retry_after_secs")
        .or_else(|| value.pointer("/error/details/retry_after_secs"))?
        .as_u64()
}

/// Percent-encode every byte outside `A-Za-z0-9-._~`, for a path segment.
pub fn encode(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for &byte in segment.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The server's `409 body_conflict` (api §8.3): the body changed after the
/// `base_rev` the edit read, so nothing in the patch was applied. `edit`
/// recognises it by downcast and prints its own line; the message is the
/// server's.
#[derive(Debug)]
pub struct BodyConflict(pub String);

impl std::fmt::Display for BodyConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BodyConflict {}

/// The server's error envelope, cloud §7 / api §3.
#[derive(Deserialize)]
struct Envelope {
    error: EnvelopeError,
}

#[derive(Deserialize)]
struct EnvelopeError {
    code: String,
    message: String,
    #[serde(default)]
    details: serde_json::Value,
}

fn detail_str<'a>(details: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    details.get(key).and_then(serde_json::Value::as_str)
}

fn detail_u64(details: &serde_json::Value, key: &str) -> Option<u64> {
    details.get(key).and_then(serde_json::Value::as_u64)
}

/// The single §7 mapping from a non-`2xx` answer to an error. `url` is the
/// configured base URL; `project` is the target key.
pub fn error_for(
    url: &str,
    project: &str,
    sent_id: Option<&str>,
    status: u16,
    body: &str,
) -> anyhow::Error {
    if status == 401 {
        return anyhow!("not authenticated at {url}; set YMAN_TOKEN or run: yman login");
    }
    let Ok(envelope) = serde_json::from_str::<Envelope>(body) else {
        if status >= 500 {
            return Unreachable::new(format!("{url} failed ({status})")).into();
        }
        // A proxy or a server that cuts an over-large upload before it can
        // read the body answers `413` with a page, not the envelope.
        if status == 413 {
            return anyhow!("{url} refused the request as too large (413)");
        }
        return anyhow!("unexpected answer from {url}; the server may be newer than this yman");
    };
    let error = envelope.error;
    if status >= 500 {
        return Unreachable::new(format!("{url} failed ({status}): {}", error.message)).into();
    }
    match error.code.as_str() {
        "task_not_found" => match sent_id {
            Some(id) => NotFound::new(format!("task {id} not found")).into(),
            None => NotFound::new(error.message).into(),
        },
        "forbidden" => match detail_str(&error.details, "reason") {
            Some("token_projects") => {
                anyhow!("this token has no access to project {project}")
            }
            Some("level") => {
                match (
                    detail_str(&error.details, "level"),
                    detail_str(&error.details, "required"),
                ) {
                    (Some(level), Some(required)) => {
                        anyhow!(
                            "you have {level} access to project {project}; this needs {required}"
                        )
                    }
                    _ => anyhow!("{}", error.message),
                }
            }
            _ => anyhow!("{}", error.message),
        },
        "project_not_found" => anyhow!("no project {project} at {url}; check .yman.toml"),
        "project_archived" => anyhow!("project {project} is archived"),
        "git_project" => {
            anyhow!("project {project} is mirrored from git; use git mode in its repository")
        }
        "client_too_old" => match detail_str(&error.details, "minimum") {
            Some(minimum) => anyhow!(
                "yman {} is too old for {url} (needs {minimum} or newer)",
                env!("CARGO_PKG_VERSION")
            ),
            None => anyhow!("{}", error.message),
        },
        "rate_limited" => match detail_u64(&error.details, "retry_after_secs") {
            Some(secs) => anyhow!("too many requests to {url}; retry in {secs} s"),
            None => anyhow!("{}", error.message),
        },
        "body_conflict" => BodyConflict(error.message).into(),
        _ => anyhow!("{}", error.message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{exit, exit_code_for};

    fn envelope(code: &str, message: &str, details: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}","details":{details}}}}}"#)
    }

    /// Every cloud §7 row this client implements: `(status, body, sent_id,
    /// message, exit)`.
    #[test]
    fn error_for_maps_the_cloud_table() {
        let url = "https://t.example.test";
        let html = "<html><body>Internal Server Error</body></html>";
        let auth = "not authenticated at https://t.example.test; set YMAN_TOKEN or run: yman login";
        let rows: Vec<(u16, String, Option<&str>, String, i32)> = vec![
            (
                401,
                envelope("unauthenticated", "no token", "{}"),
                None,
                auth.to_string(),
                exit::ERROR,
            ),
            (401, html.to_string(), None, auth.to_string(), exit::ERROR),
            (
                403,
                envelope("forbidden", "no", r#"{"reason":"token_projects"}"#),
                None,
                "this token has no access to project LGT".to_string(),
                exit::ERROR,
            ),
            (
                403,
                envelope(
                    "forbidden",
                    "no",
                    r#"{"reason":"level","level":"read","required":"write"}"#,
                ),
                None,
                "you have read access to project LGT; this needs write".to_string(),
                exit::ERROR,
            ),
            (
                403,
                envelope("forbidden", "your role cannot do this", r#"{"reason":"role"}"#),
                None,
                "your role cannot do this".to_string(),
                exit::ERROR,
            ),
            (
                404,
                envelope("project_not_found", "no project", "{}"),
                None,
                "no project LGT at https://t.example.test; check .yman.toml".to_string(),
                exit::ERROR,
            ),
            (
                404,
                envelope("not_found", "no such route", "{}"),
                None,
                "no such route".to_string(),
                exit::ERROR,
            ),
            (
                404,
                envelope("task_not_found", "task 99 not found", "{}"),
                Some("14"),
                "task 14 not found".to_string(),
                exit::NOT_FOUND,
            ),
            (
                422,
                envelope("validation_failed", "title is required", "{}"),
                None,
                "title is required".to_string(),
                exit::ERROR,
            ),
            (
                409,
                envelope("project_archived", "archived", "{}"),
                None,
                "project LGT is archived".to_string(),
                exit::ERROR,
            ),
            (
                409,
                envelope("git_project", "mirrored", "{}"),
                None,
                "project LGT is mirrored from git; use git mode in its repository".to_string(),
                exit::ERROR,
            ),
            (
                426,
                envelope("client_too_old", "old", r#"{"minimum":"0.13.0"}"#),
                None,
                format!(
                    "yman {} is too old for https://t.example.test (needs 0.13.0 or newer)",
                    env!("CARGO_PKG_VERSION")
                ),
                exit::ERROR,
            ),
            (
                429,
                envelope("rate_limited", "slow down", r#"{"retry_after_secs":30}"#),
                None,
                "too many requests to https://t.example.test; retry in 30 s".to_string(),
                exit::ERROR,
            ),
            (
                413,
                envelope(
                    "payload_too_large",
                    "payload too large, at most 1048576 bytes",
                    "{}",
                ),
                None,
                "payload too large, at most 1048576 bytes".to_string(),
                exit::ERROR,
            ),
            (
                413,
                html.to_string(),
                None,
                "https://t.example.test refused the request as too large (413)".to_string(),
                exit::ERROR,
            ),
            (
                418,
                html.to_string(),
                None,
                "unexpected answer from https://t.example.test; the server may be newer than this yman"
                    .to_string(),
                exit::ERROR,
            ),
            (
                500,
                envelope("internal", "boom", "{}"),
                None,
                "https://t.example.test failed (500): boom".to_string(),
                exit::UNREACHABLE,
            ),
            (
                502,
                envelope("mirror_unreachable", "mirror down", "{}"),
                None,
                "https://t.example.test failed (502): mirror down".to_string(),
                exit::UNREACHABLE,
            ),
            (
                503,
                html.to_string(),
                None,
                "https://t.example.test failed (503)".to_string(),
                exit::UNREACHABLE,
            ),
        ];

        for (status, body, sent_id, want_message, want_exit) in rows {
            let err = error_for(url, "LGT", sent_id, status, &body);
            assert_eq!(err.to_string(), want_message, "{status} {body}");
            assert_eq!(exit_code_for(&err), want_exit, "{status} {body}");
        }
    }

    /// The `409 body_conflict` keeps its own type, so `edit` can replace the
    /// server's message with the line the spec pins down; the message and exit
    /// code are otherwise the server's.
    #[test]
    fn a_body_conflict_keeps_the_servers_message() {
        let err = error_for(
            "https://t.example.test",
            "LGT",
            Some("14"),
            409,
            &envelope(
                "body_conflict",
                "the body changed after base_rev",
                r#"{"rev":8,"body_md":"theirs","changed_by":null}"#,
            ),
        );
        assert_eq!(
            err.downcast_ref::<BodyConflict>().map(|e| e.0.as_str()),
            Some("the body changed after base_rev")
        );
        assert_eq!(err.to_string(), "the body changed after base_rev");
        assert_eq!(exit_code_for(&err), exit::ERROR);
    }

    /// Only an attachment transfer gets the 10-minute budget: an ordinary write
    /// that took 30 s would otherwise be retried and fail as exit 5.
    #[test]
    fn a_transfer_write_gets_the_long_timeout() {
        let read = Req::Read(&[]);
        assert_eq!(read.timeout(), Duration::from_secs(30));

        let method = Method::POST;
        let write = Req::Write {
            method: &method,
            body: b"{}",
            key: "k",
            content_type: "application/json",
            transfer: false,
        };
        assert_eq!(write.timeout(), Duration::from_secs(30));

        let transfer = Req::Write {
            method: &method,
            body: b"{}",
            key: "k",
            content_type: "multipart/form-data; boundary=b",
            transfer: true,
        };
        assert_eq!(transfer.timeout(), Duration::from_secs(600));

        assert_eq!(Req::Download.timeout(), Duration::from_secs(600));
    }

    /// `check_url` rejects a bad URL before the client exists, so this line is
    /// reachable only through the URL parse itself.
    #[test]
    fn an_unparsable_cloud_url_is_a_plain_error() {
        let err = parse_url("not a url").unwrap_err();
        assert_eq!(err.to_string(), "invalid cloud url not a url");
        assert_eq!(exit_code_for(&err), exit::ERROR);
        assert_eq!(
            parse_url("http://127.0.0.1:8080").unwrap().host(),
            Some("127.0.0.1")
        );
    }

    #[test]
    fn encode_leaves_the_unreserved_set_and_escapes_the_rest() {
        assert_eq!(encode("LGT"), "LGT");
        assert_eq!(encode("a b/é"), "a%20b%2F%C3%A9");
        assert_eq!(encode("-._~"), "-._~");
    }

    #[test]
    fn a_timeout_is_unreachable() {
        assert_eq!(
            classify(&ureq::Error::Timeout(ureq::Timeout::Global)),
            Failure::Unreachable("timeout: global".to_string())
        );
        assert_eq!(
            classify(&ureq::Error::Timeout(ureq::Timeout::Connect)),
            Failure::Unreachable("timeout: connect".to_string())
        );
    }

    #[test]
    fn a_dead_connection_is_unreachable() {
        for kind in [
            ErrorKind::ConnectionRefused,
            ErrorKind::ConnectionReset,
            ErrorKind::UnexpectedEof,
        ] {
            let e = ureq::Error::Io(std::io::Error::new(kind, "peer"));
            assert!(
                matches!(classify(&e), Failure::Unreachable(_)),
                "{kind:?}: {:?}",
                classify(&e)
            );
        }
    }

    #[test]
    fn a_tls_failure_is_fatal() {
        for e in [
            ureq::Error::Io(std::io::Error::new(ErrorKind::InvalidData, "certificate")),
            ureq::Error::Tls("certificate"),
        ] {
            assert!(matches!(classify(&e), Failure::Fatal(_)), "{e:?}");
        }
    }

    /// api §4: lowercase hex, 36 chars, version 7 and the RFC variant.
    fn assert_key_format(key: &str) {
        let bytes = key.as_bytes();
        assert_eq!(bytes.len(), 36, "{key}");
        for (i, b) in bytes.iter().enumerate() {
            if [8, 13, 18, 23].contains(&i) {
                assert_eq!(*b, b'-', "{key}");
            } else {
                assert!(b.is_ascii_digit() || (b'a'..=b'f').contains(b), "{key}");
            }
        }
        assert_eq!(bytes[14], b'7', "{key}");
        assert!(b"89ab".contains(&bytes[19]), "{key}");
    }

    #[test]
    fn uuid_v7_sets_time_version_and_variant() {
        assert_eq!(
            uuid_v7(0x0189_7f2a_3b4c, [0xff; 10]),
            "01897f2a-3b4c-7fff-bfff-ffffffffffff"
        );
        assert_eq!(
            uuid_v7(0x0189_7f2a_3b4c, [0; 10]),
            "01897f2a-3b4c-7000-8000-000000000000"
        );
        assert_ne!(idempotency_key(), idempotency_key());
    }

    #[test]
    fn newer_compares_versions_by_number() {
        let yes = [
            ("99.0.0", "0.13.0"),
            ("0.13.1", "0.13.0"),
            ("1.0.0", "0.99.99"),
            ("0.14.0", "0.9.0"),
            ("0.13.0", "0.13.0-rc.1"),
            ("0.14.0-rc.1", "0.13.0"),
            ("0.14.0+build.5", "0.13.0"),
        ];
        for (theirs, own) in yes {
            assert!(newer(theirs, own), "{theirs} against {own}");
        }
        let no = [
            ("0.9.0", "0.13.0"),
            ("0.13.0", "0.13.0"),
            ("0.12.9", "0.13.0"),
            ("0.13.0+build", "0.13.0"),
            ("0.13.0-rc.1", "0.13.0"),
            ("0.13.0-rc.2", "0.13.0-rc.1"),
            ("0.14", "0.13.0"),
            ("0.14.0.1", "0.13.0"),
            ("0.14.x", "0.13.0"),
            ("v0.14.0", "0.13.0"),
            ("0..14", "0.13.0"),
            ("0.14.0-", "0.13.0"),
            ("0.14.0+", "0.13.0"),
            ("+1.0.0", "0.13.0"),
            ("99.0.0\u{1b}[2J", "0.13.0"),
            ("99.0.0-a b", "0.13.0"),
            ("", "0.13.0"),
        ];
        for (theirs, own) in no {
            assert!(!newer(theirs, own), "{theirs:?} against {own}");
        }
    }

    #[test]
    fn actor_ignored_folds_case_and_aliases() {
        let aliases = vec!["cl".to_string()];
        assert!(!actor_ignored("Claude", "claude", &aliases));
        assert!(!actor_ignored("CL", "claude", &aliases));
        assert!(actor_ignored("bob", "claude", &aliases));
    }

    fn target(addr: std::net::SocketAddr) -> Target {
        Target {
            url: format!("http://{addr}"),
            project: "LGT".to_string(),
            leftover: false,
        }
    }

    /// The download reader keeps the raw bytes: `\xff` and a NUL must reach
    /// `out` unchanged, so no string form may sit in the copy loop.
    #[test]
    fn download_copies_the_body_raw() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = b"\xff\x00\r\n\x80z".to_vec();
        let answer = body.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).unwrap();
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n\
                      Content-Length: 6\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            stream.write_all(&answer).unwrap();
        });
        let client = Client::with_token(&target(addr), "ymc_test".to_string()).unwrap();
        let mut out = Vec::new();
        client.download("1", "/x", &mut out).unwrap();
        server.join().unwrap();
        assert_eq!(out, body);
    }

    /// A body cut short of its `Content-Length` exits 5, keeps the bytes
    /// already written, and is not retried: a retry would restart the file.
    #[test]
    fn a_cut_download_exits_5() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).unwrap();
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nabcd",
                )
                .unwrap();
            drop(stream);
            std::thread::sleep(Duration::from_millis(200));
            listener.set_nonblocking(true).unwrap();
            let second = listener.accept();
            assert!(second.is_err(), "the client retried after the body bytes");
        });
        let client = Client::with_token(&target(addr), "ymc_test".to_string()).unwrap();
        let mut out = Vec::new();
        let err = client.download("1", "/x", &mut out).unwrap_err();
        assert_eq!(exit_code_for(&err), exit::UNREACHABLE, "{err}");
        assert!(out.len() <= 4, "{}", out.len());
        server.join().unwrap();
    }

    /// Two writes mint two keys: one key on the `Client` would make the
    /// server replay the first answer for the second write.
    #[test]
    fn two_sends_carry_two_keys() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut keys = Vec::new();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&stream);
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                assert!(request_line.starts_with("POST "), "{request_line}");
                let mut key = None;
                let mut len = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    let (name, value) = line.split_once(':').unwrap();
                    match name.trim().to_ascii_lowercase().as_str() {
                        "idempotency-key" => key = Some(value.trim().to_string()),
                        "content-length" => len = value.trim().parse().unwrap(),
                        _ => {}
                    }
                }
                let mut body = vec![0u8; len];
                reader.read_exact(&mut body).unwrap();
                keys.push(key.expect("Idempotency-Key"));
                stream
                    .write_all(
                        b"HTTP/1.1 201 Created\r\nContent-Type: application/json\r\n\
                          Content-Length: 2\r\nConnection: close\r\n\r\n{}",
                    )
                    .unwrap();
            }
            keys
        });
        let target = target(addr);
        let client = Client::with_token(&target, "ymc_test".to_string()).unwrap();
        // The first `send` would ask GET /auth/me for the YMAN_ACTOR check.
        client.actor_checked.set(true);
        let body = serde_json::json!({});
        let method = Method::POST;
        let first: serde_json::Value = client.send(method.clone(), "/x", &body).unwrap();
        let second: serde_json::Value = client.send(method, "/x", &body).unwrap();
        assert_eq!(first, serde_json::json!({}));
        assert_eq!(second, serde_json::json!({}));
        let keys = server.join().unwrap();
        for key in &keys {
            assert_key_format(key);
        }
        assert_ne!(keys[0], keys[1]);
    }
}
