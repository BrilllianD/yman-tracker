//! One private HTTP core for every cloud command (cloud §4, §7).
//!
//! [`Client`] builds the `ureq` agent once: timeouts, the user agent and
//! `Accept` header, no redirect following (the bearer token must not travel to
//! another host), and the proxy from the environment except for loopback.
//! [`Client::get`] then either parses a `2xx` body with `serde_json` or hands
//! status and body to [`error_for`], the single §7 mapping. [`poke`] is the
//! one request outside `Client`: a credential-free `POST` to the mirror's
//! poke URL.
//!
//! Transport failures are classified by [`classify`], which decides exit 5
//! (retried once) from exit 1; a pure function, so the timeout and TLS cases
//! are unit-tested without a real wait or a real certificate.

use crate::cloud::Target;
use crate::cloud::token;
use crate::errors::{NotFound, Unreachable};
use anyhow::{Result, anyhow};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::io::ErrorKind;
use std::thread;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Proxy};

/// Connect timeout, cloud §4.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Whole-request timeout, cloud §4.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Whole-request timeout for a mirror poke: an unreachable mirror may delay
/// `sync` by this much, never fail it (git-mirror §5).
const POKE_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest `429` wait the client takes on itself, cloud §4.
const MAX_RETRY_AFTER: u64 = 10;

/// A cloud client for one target. No `Debug`: it holds the token.
pub struct Client {
    agent: Agent,
    /// `Target.url` as configured, never the request URL.
    url: String,
    project: String,
    token: String,
    /// `<host>:<port>` of the proxy in use, for the transport-error suffix.
    proxy: Option<String>,
}

impl Client {
    pub fn new(target: &Target) -> Result<Client> {
        Self::with_token(target, token::read(&target.url)?)
    }

    /// A client for a token that is not stored yet: `yman login` checks the
    /// token with `/auth/me` before it writes the credentials file.
    pub fn with_token(target: &Target, token: String) -> Result<Client> {
        let proxy = proxy_for(&target.url)?;
        let proxy_note = proxy.as_ref().map(|p| format!("{}:{}", p.host(), p.port()));
        Ok(Client {
            agent: agent(proxy, REQUEST_TIMEOUT),
            url: target.url.clone(),
            project: target.project.clone(),
            token,
            proxy: proxy_note,
        })
    }

    /// `GET <url>/api/v1<path>`, with `path` starting at the slash.
    pub fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, String)]) -> Result<T> {
        self.call(None, path, query)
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
        self.call(Some(id), path, query)
    }

    /// `/projects/<KEY><rest>`, the key percent-encoded.
    pub fn project(&self, rest: &str) -> String {
        format!("/projects/{}{rest}", encode(&self.project))
    }

    /// The request core. `sent_id` is the id a `task_not_found` message is
    /// worded from; writes in later slices pass the id they sent.
    fn call<T: DeserializeOwned>(
        &self,
        sent_id: Option<&str>,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T> {
        let url = format!("{}/api/v1{path}", self.url);
        let mut attempt = 1;
        let (status, body) = loop {
            let response = match self.send(&url, query) {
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
            break (status, body);
        };
        if (200..300).contains(&status) {
            serde_json::from_str::<T>(&body).map_err(|_| unexpected(&self.url))
        } else if (300..400).contains(&status) {
            // A redirect is never followed, so its body is not an answer.
            Err(unexpected(&self.url))
        } else {
            Err(error_for(&self.url, &self.project, sent_id, status, &body))
        }
    }

    fn send(
        &self,
        url: &str,
        query: &[(&str, String)],
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let mut request = self.agent.get(url);
        for (key, value) in query {
            request = request.query(*key, value);
        }
        request = request.header("Authorization", format!("Bearer {}", self.token));
        request.call()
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

/// The `ureq` agent every request goes through: the timeouts, the user agent
/// and `Accept` header, no redirect following, and the caller's proxy.
fn agent(proxy: Option<Proxy>, timeout: Duration) -> Agent {
    Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(timeout))
        .user_agent(format!("yman/{}", env!("CARGO_PKG_VERSION")))
        .accept("application/json")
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
fn unexpected(url: &str) -> anyhow::Error {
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

/// `error.details.retry_after_secs` of a `429` envelope.
fn retry_after_secs(body: &str) -> Option<u64> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    value
        .get("error")?
        .get("details")?
        .get("retry_after_secs")?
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
}
