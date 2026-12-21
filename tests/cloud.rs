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
