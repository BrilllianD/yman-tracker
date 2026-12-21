//! Cloud-mode scenarios. They talk only to the loopback stub in
//! `tests/common/stub.rs`, never to the network.

#![cfg(feature = "cloud")]

mod common;

use common::stub::{Exchange, Reply, Stub};
use common::{stderr, stdout};
use std::io::{Read, Write};
use std::net::TcpStream;

#[test]
fn cloud_interim_refusal_sends_no_request() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);

    let out = fx.cloud(&plain, &stub).arg("log").output().unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: yman log is not supported in cloud mode by yman {} yet\n",
            env!("CARGO_PKG_VERSION")
        )
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

/// Send `request` to `url` and return every answer byte. A reset after the
/// server closes the socket counts as the end of the answer.
fn raw(url: &str, request: &[u8]) -> Vec<u8> {
    let addr = url.strip_prefix("http://").expect("http:// stub url");
    let mut stream = TcpStream::connect(addr).expect("connect to stub");
    stream.write_all(request).expect("write request");
    let mut out = Vec::new();
    match stream.read_to_end(&mut out) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
        Err(e) => panic!("read response: {e}"),
    }
    out
}

#[test]
fn stub_answers_in_order_and_records_each_request() {
    let stub = Stub::start(vec![
        Exchange::new(
            "GET",
            "/api/v1/a?x=1",
            Reply::Json {
                status: 200,
                headers: vec![("X-Test".into(), "1".into())],
                body: "{\"a\":1}".into(),
            },
        ),
        Exchange::new(
            "POST",
            "/api/v1/b",
            Reply::Bytes {
                status: 201,
                headers: vec![],
                body: b"ok".to_vec(),
            },
        ),
    ]);

    let first = raw(
        &stub.url(),
        b"GET /api/v1/a?x=1 HTTP/1.1\r\nAuthorization: Bearer ymc_test\r\n\r\n",
    );
    let second = raw(
        &stub.url(),
        b"POST /api/v1/b HTTP/1.1\r\nContent-Length: 7\r\n\r\n{\"b\":2}",
    );

    let first = String::from_utf8(first).expect("first response is text");
    assert!(first.starts_with("HTTP/1.1 200 "), "{first}");
    assert!(
        first.contains("Content-Type: application/json\r\n"),
        "{first}"
    );
    assert!(first.contains("X-Test: 1\r\n"), "{first}");
    assert!(first.contains("Content-Length: 7\r\n"), "{first}");
    assert!(first.contains("Connection: close\r\n"), "{first}");
    assert!(first.ends_with("\r\n\r\n{\"a\":1}"), "{first}");

    let second = String::from_utf8(second).expect("second response is text");
    assert!(second.starts_with("HTTP/1.1 201 "), "{second}");
    assert!(second.ends_with("ok"), "{second}");

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].path_and_query, "/api/v1/a?x=1");
    assert!(
        seen[0]
            .headers
            .contains(&("authorization".to_string(), "Bearer ymc_test".to_string())),
        "{seen:?}"
    );
    assert_eq!(seen[1].method, "POST");
    assert_eq!(seen[1].path_and_query, "/api/v1/b");
    assert_eq!(seen[1].body, b"{\"b\":2}".to_vec());
}

#[test]
fn stub_answers_599_to_an_unexpected_request_and_keeps_its_place() {
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/a",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: "{}".into(),
        },
    )]);

    let unexpected = raw(&stub.url(), b"GET /b HTTP/1.1\r\n\r\n");
    let unexpected = String::from_utf8(unexpected).expect("599 response is text");
    assert!(unexpected.starts_with("HTTP/1.1 599 "), "{unexpected}");

    let expected = raw(&stub.url(), b"GET /a HTTP/1.1\r\n\r\n");
    let expected = String::from_utf8(expected).expect("200 response is text");
    assert!(expected.starts_with("HTTP/1.1 200 "), "{expected}");

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].path_and_query, "/b");
    assert_eq!(seen[1].path_and_query, "/a");
}

#[test]
fn stub_599s_a_transfer_encoded_request_and_keeps_its_place() {
    let stub = Stub::start(vec![Exchange::new(
        "POST",
        "/a",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: "{}".into(),
        },
    )]);

    let refused = raw(
        &stub.url(),
        b"POST /a HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
    );
    let refused = String::from_utf8(refused).expect("599 response is text");
    assert!(refused.starts_with("HTTP/1.1 599 "), "{refused}");
    assert!(
        refused.contains("Transfer-Encoding is not supported"),
        "{refused}"
    );

    // The expected exchange was not consumed: the same request without a
    // transfer encoding gets its answer.
    let expected = raw(&stub.url(), b"POST /a HTTP/1.1\r\n\r\n");
    let expected = String::from_utf8(expected).expect("200 response is text");
    assert!(expected.starts_with("HTTP/1.1 200 "), "{expected}");

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(
        seen[0]
            .headers
            .contains(&("transfer-encoding".to_string(), "chunked".to_string())),
        "{seen:?}"
    );
    assert!(seen[0].body.is_empty(), "{seen:?}");
    assert_eq!(seen[1].path_and_query, "/a");
}

#[test]
fn stub_close_drops_the_connection_without_an_answer() {
    let stub = Stub::start(vec![
        Exchange::new("GET", "/a", Reply::Close),
        Exchange::new(
            "GET",
            "/a",
            Reply::Json {
                status: 200,
                headers: vec![],
                body: "{}".into(),
            },
        ),
    ]);

    let closed = raw(&stub.url(), b"GET /a HTTP/1.1\r\n\r\n");
    assert!(closed.is_empty(), "{closed:?}");

    let answered = raw(&stub.url(), b"GET /a HTTP/1.1\r\n\r\n");
    let answered = String::from_utf8(answered).expect("200 response is text");
    assert!(answered.starts_with("HTTP/1.1 200 "), "{answered}");

    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

#[test]
fn refused_url_refuses_connections() {
    let url = common::stub::refused_url();
    let addr = url.strip_prefix("http://").expect("http:// refused url");
    assert!(
        TcpStream::connect(addr).is_err(),
        "{url} accepted a connection"
    );
}

fn meta_answer() -> Exchange {
    Exchange::new(
        "GET",
        "/api/v1/meta",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: r#"{"server_version":"0.4.0"}"#.into(),
        },
    )
}

fn me_answer() -> Exchange {
    Exchange::new(
        "GET",
        "/api/v1/auth/me",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: concat!(
                r#"{"actor":{"handle":"claude","kind":"agent"},"auth":"token","#,
                r#""token":{"name":"logistic laptop"}}"#
            )
            .into(),
        },
    )
}

fn project_answer() -> Exchange {
    Exchange::new(
        "GET",
        "/api/v1/projects/LGT?counts=true",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: concat!(
                r#"{"key":"LGT","name":"Logistic","statuses":{"list":["#,
                r#"{"name":"todo"},{"name":"doing"},{"name":"blocked"},"#,
                r#"{"name":"done"},{"name":"cancelled"}]},"#,
                r#""task_counts":{"todo":31,"doing":2,"blocked":1,"done":420,"cancelled":12}}"#
            )
            .into(),
        },
    )
}

/// A `429` on `/meta` carrying `retry_after_secs` and the matching header.
fn rate_limited(secs: u64) -> Exchange {
    Exchange::new(
        "GET",
        "/api/v1/meta",
        Reply::Json {
            status: 429,
            headers: vec![("Retry-After".into(), secs.to_string())],
            body: format!(
                r#"{{"error":{{"code":"rate_limited","message":"slow down","details":{{"retry_after_secs":{secs}}}}}}}"#
            ),
        },
    )
}

/// The three answers `yman status` needs, in request order.
fn status_stub() -> Stub {
    Stub::start(vec![meta_answer(), me_answer(), project_answer()])
}

fn status_text(url: &str) -> String {
    format!(
        "backend: cloud  {url}  (server 0.4.0)\n\
         project: LGT  Logistic\n\
         actor:   claude (agent, token \"logistic laptop\")\n\
         tasks:   todo 31  doing 2  blocked 1  done 420  cancelled 12\n"
    )
}

fn status_json(url: &str) -> String {
    format!(
        concat!(
            r#"{{"local":null,"remote":null,"refresh":"manual","autosync":"off","hooks":false,"#,
            r#""worktree":{{"dirty":0}},"merge":{{"in_progress":false,"unmerged":[]}},"#,
            r#""tasks":{{"by_status":{{"todo":31,"doing":2,"blocked":1,"done":420,"cancelled":12}},"#,
            r#""other":0,"broken":0}},"cloud":{{"url":"{}","#,
            r#""project":"LGT","actor":"claude","server_version":"0.4.0"}}}}"#
        ),
        url
    )
}

#[test]
fn cloud_status_prints_the_four_lines() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = status_stub();

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    assert_eq!(stderr(&out), "");

    let seen = stub.seen();
    let paths: Vec<&str> = seen.iter().map(|s| s.path_and_query.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/api/v1/meta",
            "/api/v1/auth/me",
            "/api/v1/projects/LGT?counts=true"
        ],
        "{seen:?}"
    );
    for request in &seen {
        let header = |name: &str| {
            request
                .headers
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(
            header("authorization"),
            Some("Bearer ymc_test"),
            "{request:?}"
        );
        assert_eq!(
            header("user-agent"),
            Some(concat!("yman/", env!("CARGO_PKG_VERSION"))),
            "{request:?}"
        );
        assert_eq!(header("accept"), Some("application/json"), "{request:?}");
    }
}

#[test]
fn cloud_status_json_keeps_the_git_keys() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = status_stub();

    let out = fx
        .cloud(&plain, &stub)
        .args(["status", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), format!("{}\n", status_json(&stub.url())));
    assert_eq!(stderr(&out), "");
}

/// Write `<HOME>/.config/yman/credentials.toml` with `text` and `mode`.
fn write_credentials(fx: &common::Fx, text: &str, mode: u32) {
    let dir = fx.home().join(".config").join("yman");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("credentials.toml");
    std::fs::write(&file, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = mode;
}

fn credentials_path(fx: &common::Fx) -> String {
    fx.home()
        .join(".config")
        .join("yman")
        .join("credentials.toml")
        .display()
        .to_string()
}

fn assert_bearer(stub: &Stub, token: &str) {
    let seen = stub.seen();
    assert!(!seen.is_empty(), "no request recorded");
    for request in &seen {
        assert!(
            request
                .headers
                .contains(&("authorization".to_string(), format!("Bearer {token}"))),
            "{request:?}"
        );
    }
}

#[test]
fn cloud_status_without_token_sends_no_request() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);

    let out = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .arg("status")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: no token for {}; set YMAN_TOKEN or run: yman login\n",
            stub.url()
        )
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[test]
fn cloud_status_rejected_token_is_not_authenticated() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        meta_answer(),
        Exchange::new(
            "GET",
            "/api/v1/auth/me",
            Reply::Json {
                status: 401,
                headers: vec![],
                body: r#"{"error":{"code":"unauthenticated","message":"no token","details":{}}}"#
                    .into(),
            },
        ),
    ]);

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: not authenticated at {}; set YMAN_TOKEN or run: yman login\n",
            stub.url()
        )
    );
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
    assert_bearer(&stub, "ymc_test");
}

#[test]
fn cloud_status_reads_the_credentials_file() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = status_stub();
    write_credentials(
        &fx,
        &format!(
            "[\"https://other.example.test\"]\ntoken = \"ymc_other\"\n\n[\"{}\"]\ntoken = \"ymc_file\"\n",
            stub.url()
        ),
        0o600,
    );

    let out = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .arg("status")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    assert_eq!(stderr(&out), "");
    assert_bearer(&stub, "ymc_file");
}

#[test]
fn cloud_yman_token_wins_over_the_file() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = status_stub();
    write_credentials(
        &fx,
        &format!(
            "[\"https://other.example.test\"]\ntoken = \"ymc_other\"\n\n[\"{}\"]\ntoken = \"ymc_file\"\n",
            stub.url()
        ),
        0o600,
    );

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    assert_eq!(stderr(&out), "");
    assert_bearer(&stub, "ymc_test");
}

#[test]
fn cloud_file_without_this_url_has_no_token() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);
    write_credentials(
        &fx,
        "[\"https://other.example.test\"]\ntoken = \"ymc_other\"\n",
        0o600,
    );

    let out = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .arg("status")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: no token for {}; set YMAN_TOKEN or run: yman login\n",
            stub.url()
        )
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[cfg(unix)]
#[test]
fn cloud_credentials_readable_by_others_are_refused() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let path = credentials_path(&fx);

    for mode in [0o640, 0o604, 0o620, 0o602] {
        let stub = Stub::start(vec![]);
        write_credentials(&fx, "", mode);
        let out = fx
            .cloud(&plain, &stub)
            .env_remove("YMAN_TOKEN")
            .arg("status")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{mode:o} {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{mode:o}");
        assert_eq!(
            stderr(&out),
            format!("error: {path} is readable by others; run: chmod 600 {path}\n"),
            "{mode:o}"
        );
        assert!(stub.seen().is_empty(), "{mode:o}: {:?}", stub.seen());
    }

    // 0600 is accepted and read.
    let stub = status_stub();
    write_credentials(
        &fx,
        &format!("[\"{}\"]\ntoken = \"ymc_file\"\n", stub.url()),
        0o600,
    );
    let out = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .arg("status")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    assert_bearer(&stub, "ymc_file");
}

#[cfg(unix)]
#[test]
fn cloud_yman_token_skips_an_insecure_file() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = status_stub();
    write_credentials(
        &fx,
        &format!("[\"{}\"]\ntoken = \"ymc_file\"\n", stub.url()),
        0o644,
    );

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    assert_eq!(stderr(&out), "");
    assert_bearer(&stub, "ymc_test");
}

#[test]
fn cloud_credentials_that_cannot_be_read_are_refused() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);
    let path = credentials_path(&fx);
    // Passes the mode check on Unix (0700), then fails to read: a directory.
    std::fs::create_dir_all(&path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    let out = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .arg("status")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).starts_with(&format!("error: cannot read {path}: ")),
        "{}",
        stderr(&out)
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[test]
fn cloud_malformed_credentials_do_not_leak_the_token() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);
    let path = credentials_path(&fx);
    write_credentials(
        &fx,
        &format!("[\"{}\"]\ntoken = \"ymc_secret\n", stub.url()),
        0o600,
    );

    let out = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .arg("status")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let err = stderr(&out);
    assert!(
        err.starts_with(&format!("error: invalid {path}: ")),
        "{err}"
    );
    assert!(!err.contains("ymc_secret"), "{err}");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[test]
fn cloud_refused_connection_exits_5() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let url = common::stub::refused_url();

    let out = fx
        .yman(&plain)
        .env("YMAN_URL", &url)
        .env("YMAN_PROJECT", "LGT")
        .env("YMAN_TOKEN", "ymc_test")
        .arg("status")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).starts_with(&format!("error: cannot reach {url}: ")),
        "{}",
        stderr(&out)
    );
}

#[test]
fn cloud_reset_twice_exits_5() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        Exchange::new("GET", "/api/v1/meta", Reply::Close),
        Exchange::new("GET", "/api/v1/meta", Reply::Close),
    ]);

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).starts_with(&format!("error: cannot reach {}: ", stub.url())),
        "{}",
        stderr(&out)
    );
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

#[test]
fn cloud_loopback_ignores_the_proxy() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = status_stub();
    let proxy = common::stub::refused_url();

    let out = fx
        .cloud(&plain, &stub)
        .env("HTTPS_PROXY", &proxy)
        .env("HTTP_PROXY", &proxy)
        .arg("status")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
}

#[test]
fn cloud_5xx_is_not_retried_and_exits_5() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/v1/meta",
        Reply::Json {
            status: 503,
            headers: vec![],
            body: "<html><body>Internal Server Error</body></html>".into(),
        },
    )]);

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!("error: {} failed (503)\n", stub.url())
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_redirect_is_not_followed() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    // The envelope body would map to the server's message if the redirect went
    // to `error_for`; the body of a redirect is not an answer.
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/v1/meta",
        Reply::Json {
            status: 302,
            headers: vec![("Location".into(), "/api/v1/moved".into())],
            body: r#"{"error":{"code":"moved","message":"see elsewhere","details":{}}}"#.into(),
        },
    )]);

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: unexpected answer from {}; the server may be newer than this yman\n",
            stub.url()
        )
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_reset_once_is_retried() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        Exchange::new("GET", "/api/v1/meta", Reply::Close),
        meta_answer(),
        me_answer(),
        project_answer(),
    ]);

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    let seen = stub.seen();
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert_eq!(seen[0].path_and_query, "/api/v1/meta");
    assert_eq!(seen[1].path_and_query, "/api/v1/meta");
}

#[test]
fn cloud_short_429_waits_and_retries_once() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        rate_limited(0),
        meta_answer(),
        me_answer(),
        project_answer(),
    ]);

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    let seen = stub.seen();
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert_eq!(seen[0].path_and_query, "/api/v1/meta");
    assert_eq!(seen[1].path_and_query, "/api/v1/meta");
}

#[test]
fn cloud_second_429_exits_1() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![rate_limited(0), rate_limited(0)]);

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!("error: too many requests to {}; retry in 0 s\n", stub.url())
    );
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

#[test]
fn cloud_long_429_is_not_retried() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![rate_limited(11)]);

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: too many requests to {}; retry in 11 s\n",
            stub.url()
        )
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_unknown_project_exits_1_not_4() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        meta_answer(),
        me_answer(),
        Exchange::new(
            "GET",
            "/api/v1/projects/LGT?counts=true",
            Reply::Json {
                status: 404,
                headers: vec![],
                body: r#"{"error":{"code":"project_not_found","message":"no project LGT","details":{}}}"#
                    .into(),
            },
        ),
    ]);

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: no project LGT at {}; check .yman.toml\n",
            stub.url()
        )
    );
}

#[test]
fn cloud_proxy_failure_names_the_proxy() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let proxy = common::stub::refused_url();
    let proxy_authority = proxy.strip_prefix("http://").expect("http:// proxy");

    let out = fx
        .yman(&plain)
        .env("YMAN_URL", "https://t.example.test")
        .env("YMAN_PROJECT", "LGT")
        .env("YMAN_TOKEN", "ymc_test")
        .env("HTTPS_PROXY", &proxy)
        .arg("status")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out)
            .trim_end()
            .ends_with(&format!(" (proxy {proxy_authority})")),
        "{}",
        stderr(&out)
    );
}

#[test]
fn cloud_login_reads_stdin_and_writes_0600() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![me_answer()]);

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .write_stdin("ymc_new\n")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!("logged in to {} as claude\n", stub.url())
    );
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].path_and_query, "/api/v1/auth/me");
    assert_bearer(&stub, "ymc_new");

    let path = credentials_path(&fx);
    let table: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(table[&stub.url()]["token"].as_str(), Some("ymc_new"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn cloud_login_keeps_other_servers() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![me_answer()]);
    let other = "[\"http://other.example.test\"]\ntoken = \"ymc_other\"\n".to_string();
    write_credentials(
        &fx,
        &format!("{other}\n[\"{}\"]\ntoken = \"ymc_old\"\n", stub.url()),
        0o600,
    );

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .write_stdin("ymc_new\n")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let path = credentials_path(&fx);
    let table: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let other_table: toml::Table = toml::from_str(&other).unwrap();
    assert_eq!(
        table["http://other.example.test"],
        other_table["http://other.example.test"]
    );
    assert_eq!(table[&stub.url()]["token"].as_str(), Some("ymc_new"));
}

#[test]
fn cloud_login_rejected_token_writes_nothing() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/v1/auth/me",
        Reply::Json {
            status: 401,
            headers: vec![],
            body: r#"{"error":{"code":"unauthenticated","message":"no token","details":{}}}"#
                .into(),
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .write_stdin("ymc_new\n")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: not authenticated at {}; set YMAN_TOKEN or run: yman login\n",
            stub.url()
        )
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
    assert!(!std::path::Path::new(&credentials_path(&fx)).exists());
}

#[test]
fn cloud_login_empty_stdin() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .write_stdin("\n")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: empty token\n");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert!(!std::path::Path::new(&credentials_path(&fx)).exists());
}

#[test]
fn cloud_login_reports_a_non_utf8_stdin() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .write_stdin(vec![0xff, 0xfe])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: cannot read the token: stream did not contain valid UTF-8\n"
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert!(!std::path::Path::new(&credentials_path(&fx)).exists());
}

#[test]
fn cloud_login_cannot_locate_the_credentials_file() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .env("HOME", "")
        .env("XDG_CONFIG_HOME", "")
        .write_stdin("ymc_new\n")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: cannot locate the credentials file; set XDG_CONFIG_HOME or HOME\n"
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[test]
fn cloud_login_write_failure_keeps_the_old_file() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![me_answer()]);
    let old = format!("[\"{}\"]\ntoken = \"ymc_old\"\n", stub.url());
    write_credentials(&fx, &old, 0o600);
    // A directory where the temp file goes makes the write fail even as root,
    // and the rename is never reached, so the old file must stay untouched.
    std::fs::create_dir_all(
        fx.home()
            .join(".config")
            .join("yman")
            .join("credentials.toml.tmp"),
    )
    .unwrap();

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .write_stdin("ymc_new\n")
        .output()
        .unwrap();

    let path = credentials_path(&fx);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).starts_with(&format!("error: cannot write {path}: ")),
        "{}",
        stderr(&out)
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
    // The token check ran, so the failure is in the write step, not earlier.
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[cfg(unix)]
#[test]
fn cloud_login_refuses_an_insecure_file_first() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);
    let path = credentials_path(&fx);
    write_credentials(
        &fx,
        &format!("[\"{}\"]\ntoken = \"ymc_old\"\n", stub.url()),
        0o644,
    );

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .write_stdin("ymc_new\n")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!("error: {path} is readable by others; run: chmod 600 {path}\n")
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[test]
fn cloud_logout_removes_only_this_server() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);
    write_credentials(
        &fx,
        &format!(
            "[\"http://other.example.test\"]\ntoken = \"ymc_other\"\n\n[\"{}\"]\ntoken = \"ymc_old\"\n",
            stub.url()
        ),
        0o600,
    );

    let out = fx
        .cloud(&plain, &stub)
        .args(["login", "--logout"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), format!("logged out of {}\n", stub.url()));
    assert_eq!(stderr(&out), "");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    let path = credentials_path(&fx);
    let table: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        table["http://other.example.test"]["token"].as_str(),
        Some("ymc_other")
    );
    assert!(table.get(&stub.url()).is_none());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn cloud_logout_without_a_file_creates_none() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["login", "--logout"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), format!("logged out of {}\n", stub.url()));
    assert_eq!(stderr(&out), "");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert!(!std::path::Path::new(&credentials_path(&fx)).exists());
}

#[test]
fn git_mode_login_refuses() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let invocations: [&[&str]; 2] = [&["login"], &["login", "--logout"]];
    for dir in [fx.a.clone(), plain] {
        for args in invocations {
            let out = fx.yman(&dir).args(args).output().unwrap();
            assert_eq!(
                out.status.code(),
                Some(1),
                "{}: {}",
                dir.display(),
                stderr(&out)
            );
            assert_eq!(stdout(&out), "", "{}", dir.display());
            assert_eq!(
                stderr(&out),
                "error: yman login needs cloud mode; git mode uses no token\n",
                "{}",
                dir.display()
            );
        }
    }
}

#[test]
fn cloud_key_check_logout_keeps_other_servers() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    // Login, then the three `status` requests.
    let other = Stub::start(vec![
        me_answer(),
        meta_answer(),
        me_answer(),
        project_answer(),
    ]);
    let ours = Stub::start(vec![me_answer()]);

    // a. Store a token for the first server.
    let out = fx
        .cloud(&plain, &other)
        .env_remove("YMAN_TOKEN")
        .arg("login")
        .write_stdin("ymc_other\n")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));

    // b. Store one for the second; both tables are kept.
    let out = fx
        .cloud(&plain, &ours)
        .env_remove("YMAN_TOKEN")
        .arg("login")
        .write_stdin("ymc_ours\n")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!("logged in to {} as claude\n", ours.url())
    );

    let path = credentials_path(&fx);
    let table: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(table[&other.url()]["token"].as_str(), Some("ymc_other"));
    assert_eq!(table[&ours.url()]["token"].as_str(), Some("ymc_ours"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // c. Logging out of one server keeps the other's table, and sends nothing.
    let out = fx
        .cloud(&plain, &ours)
        .env_remove("YMAN_TOKEN")
        .args(["login", "--logout"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), format!("logged out of {}\n", ours.url()));
    assert_eq!(stderr(&out), "");
    assert_eq!(ours.seen().len(), 1, "{:?}", ours.seen());
    assert!(
        std::path::Path::new(&path).exists(),
        "logout removed the whole file"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let table: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(table.get(&ours.url()).is_none(), "{table:?}");
    assert_eq!(table[&other.url()]["token"].as_str(), Some("ymc_other"));
    assert!(
        !std::path::Path::new(&path)
            .with_file_name("credentials.toml.tmp")
            .exists(),
        "the temp file is left behind"
    );

    // d. The other server's token is still read and sent.
    let out = fx
        .cloud(&plain, &other)
        .env_remove("YMAN_TOKEN")
        .arg("status")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&other.url()));
    assert_bearer(&other, "ymc_other");

    // e. The logged-out server has no token left, and logout sent nothing.
    let out = fx
        .cloud(&plain, &ours)
        .env_remove("YMAN_TOKEN")
        .arg("status")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: no token for {}; set YMAN_TOKEN or run: yman login\n",
            ours.url()
        )
    );
    assert_eq!(ours.seen().len(), 1, "{:?}", ours.seen());
}

#[cfg(unix)]
#[test]
fn cloud_key_check_insecure_file_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);
    let path = credentials_path(&fx);
    let text = format!(
        "[\"{}\"]\ntoken = \"ymc_ours\"\n\n[\"http://other.example.test\"]\ntoken = \"ymc_other\"\n",
        stub.url()
    );

    // a. Logout over a group-readable file: refused before any write.
    write_credentials(&fx, &text, 0o640);
    let out = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .args(["login", "--logout"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!("error: {path} is readable by others; run: chmod 600 {path}\n")
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640, "the refused file was rewritten");

    // b. Owner-unreadable (the F4 case): refused, whichever layer catches it,
    // and the token text never reaches stderr.
    write_credentials(&fx, &text, 0o044);
    let out = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .arg("status")
        .output()
        .unwrap();
    let err = stderr(&out);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert_eq!(stdout(&out), "");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert!(err.starts_with("error: "), "{err}");
    assert!(err.contains(&path), "{err}");
    assert!(!err.contains("ymc_ours"), "{err}");
    assert!(!err.contains("ymc_other"), "{err}");
    // Restore a readable mode so the tempdir cleans up.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
}
