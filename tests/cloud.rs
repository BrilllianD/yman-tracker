//! Cloud-mode scenarios. They talk only to the loopback stub in
//! `tests/common/stub.rs`, never to the network.

#![cfg(feature = "cloud")]

mod common;

use common::stub::{Exchange, Reply, Stub};
use common::{stderr, stdout};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;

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

/// What dropping `stub` panics with, empty when it does not.
fn drop_report(stub: Stub) -> String {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(stub))) {
        Ok(()) => String::new(),
        Err(panic) => *panic.downcast::<String>().expect("a text report"),
    }
}

/// A `200` JSON `{}` exchange for `method` and `path`.
fn ok(method: &str, path: &str) -> Exchange {
    Exchange::new(
        method,
        path,
        Reply::Json {
            status: 200,
            headers: vec![],
            body: "{}".into(),
        },
    )
}

/// One HTTP/1.1 request with `headers` and `body`, adding `Content-Length`.
fn request(method: &str, path: &str, headers: &[&str], body: &str) -> Vec<u8> {
    let mut out = format!("{method} {path} HTTP/1.1\r\n");
    for header in headers {
        out.push_str(header);
        out.push_str("\r\n");
    }
    out.push_str(&format!("Content-Length: {}\r\n\r\n{}", body.len(), body));
    out.into_bytes()
}

/// Script `ok(method, path)`, send the request, assert the 200, drop, and
/// return the report without its `stub: <method> <path>: ` prefixes.
fn broken_rules(method: &str, path: &str, headers: &[&str], body: &str) -> String {
    let stub = Stub::start(vec![ok(method, path)]);
    let answer = raw(&stub.url(), &request(method, path, headers, body));
    assert!(
        answer.starts_with(b"HTTP/1.1 200 "),
        "{method} {path}: {}",
        String::from_utf8_lossy(&answer)
    );
    let report = drop_report(stub);
    let prefix = format!("stub: {method} {path}: ");
    report
        .lines()
        .map(|line| line.strip_prefix(&prefix).unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn stub_answers_in_order_and_records_each_request() {
    let stub = Stub::start(vec![
        Exchange::new(
            "GET",
            "/api/tasks/get?task=1",
            Reply::Json {
                status: 200,
                headers: vec![("X-Test".into(), "1".into())],
                body: "{\"a\":1}".into(),
            },
        ),
        Exchange::new(
            "POST",
            "/api/tasks/list",
            Reply::Bytes {
                status: 201,
                headers: vec![],
                body: b"ok".to_vec(),
            },
        ),
    ]);

    let first = raw(
        &stub.url(),
        b"GET /api/tasks/get?task=1 HTTP/1.1\r\nAuthorization: Bearer yms_test\r\n\r\n",
    );
    let second = raw(
        &stub.url(),
        b"POST /api/tasks/list HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 17\r\n\r\n{\"project\":\"LGT\"}",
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
    assert_eq!(seen[0].path_and_query, "/api/tasks/get?task=1");
    assert!(
        seen[0]
            .headers
            .contains(&("authorization".to_string(), "Bearer yms_test".to_string())),
        "{seen:?}"
    );
    assert_eq!(seen[1].method, "POST");
    assert_eq!(seen[1].path_and_query, "/api/tasks/list");
    assert_eq!(seen[1].body, b"{\"project\":\"LGT\"}".to_vec());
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
    )])
    // Breaks the rules on purpose: one request is unexpected, and the
    // invented route is outside the table.
    .allow_bad_requests();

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
    )])
    // Breaks the rules on purpose: the request is chunked, and the invented
    // route is outside the table.
    .allow_bad_requests();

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
        Exchange::new("GET", "/api/auth/me", Reply::Close),
        Exchange::new(
            "GET",
            "/api/auth/me",
            Reply::Json {
                status: 200,
                headers: vec![],
                body: "{}".into(),
            },
        ),
    ]);

    let closed = raw(&stub.url(), b"GET /api/auth/me HTTP/1.1\r\n\r\n");
    assert!(closed.is_empty(), "{closed:?}");

    let answered = raw(&stub.url(), b"GET /api/auth/me HTTP/1.1\r\n\r\n");
    let answered = String::from_utf8(answered).expect("200 response is text");
    assert!(answered.starts_with("HTTP/1.1 200 "), "{answered}");

    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

#[test]
fn stub_reports_an_unexpected_request() {
    let stub = Stub::start(vec![]);
    let answer = raw(&stub.url(), b"GET /api/auth/me HTTP/1.1\r\n\r\n");
    let answer = String::from_utf8(answer).expect("599 response is text");
    assert!(answer.starts_with("HTTP/1.1 599 "), "{answer}");
    assert_eq!(drop_report(stub), "stub: unexpected GET /api/auth/me");

    let stub = Stub::start(vec![]);
    let answer = raw(
        &stub.url(),
        b"POST /api/tasks/list HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
    );
    let answer = String::from_utf8(answer).expect("599 response is text");
    assert!(answer.starts_with("HTTP/1.1 599 "), "{answer}");
    assert!(
        answer.contains("Transfer-Encoding is not supported"),
        "{answer}"
    );
    assert_eq!(
        drop_report(stub),
        "stub: Transfer-Encoding is not supported: POST /api/tasks/list"
    );
}

#[test]
fn stub_reports_a_request_it_cannot_read() {
    let stub = Stub::start(vec![]);
    let answer = raw(&stub.url(), b"GET\r\n\r\n");
    assert!(answer.is_empty(), "{answer:?}");
    assert_eq!(drop_report(stub), "stub: unreadable request");
}

#[test]
fn stub_reports_an_exchange_nobody_asked_for() {
    let stub = Stub::start(vec![
        ok("GET", "/api/server/meta"),
        ok("GET", "/api/auth/me"),
    ]);
    let answer = raw(&stub.url(), b"GET /api/server/meta HTTP/1.1\r\n\r\n");
    assert!(
        String::from_utf8(answer)
            .expect("200 response is text")
            .starts_with("HTTP/1.1 200 "),
        "the first exchange answers"
    );
    assert_eq!(drop_report(stub), "stub: never requested: GET /api/auth/me");
}

#[test]
fn stub_opt_outs_cover_only_their_own_rule() {
    let bad = "stub: unexpected GET /api/server/meta";
    let unused = "stub: never requested: GET /api/auth/me";
    let run = |bad_opt_out: bool, unused_opt_out: bool| -> String {
        // The test sends an unexpected request and leaves an exchange
        // unused on purpose: each opt-out must silence only its own rule.
        let mut stub = Stub::start(vec![ok("GET", "/api/auth/me")]);
        if bad_opt_out {
            stub = stub.allow_bad_requests();
        }
        if unused_opt_out {
            stub = stub.allow_unused();
        }
        let answer = raw(&stub.url(), b"GET /api/server/meta HTTP/1.1\r\n\r\n");
        assert!(
            answer.starts_with(b"HTTP/1.1 599 "),
            "{}",
            String::from_utf8_lossy(&answer)
        );
        drop_report(stub)
    };
    assert_eq!(run(false, false), format!("{bad}\n{unused}"));
    assert_eq!(run(true, false), unused);
    assert_eq!(run(false, true), bad);
    assert_eq!(run(true, true), "");
}

#[test]
fn stub_keeps_the_first_panic_of_a_failing_test() {
    let stub = Stub::start(vec![ok("POST", "/api/tasks/create")]);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _stub = stub;
        let first = "first".to_string();
        panic!("{first}");
    }))
    .expect_err("the test panics first");
    assert_eq!(
        *panic.downcast::<String>().expect("a text payload"),
        "first"
    );
}

#[test]
fn stub_reports_a_panic_of_its_serving_thread() {
    // Both opt-outs are on to show that neither silences the report of a
    // panic in the serving thread.
    let stub = Stub::start(vec![Exchange::new("GET", "/api/server/meta", Reply::Panic)])
        .allow_bad_requests()
        .allow_unused();
    let answer = raw(&stub.url(), b"GET /api/server/meta HTTP/1.1\r\n\r\n");
    assert!(answer.is_empty(), "{answer:?}");
    // Wait for the serving thread to finish unwinding, so the drop finds the
    // port closed and has to join the dead thread.
    stub.wait_for_serving_thread();
    assert_eq!(
        drop_report(stub),
        "stub: the serving thread panicked: reply panicked on purpose"
    );
}

#[test]
fn stub_requires_one_valid_key_on_every_write() {
    let path = "/api/tasks/delete";
    let body = r#"{"task":"1"}"#;
    let json = "Content-Type: application/json";

    assert_eq!(
        broken_rules("POST", path, &[json], body),
        "needs one valid Idempotency-Key, got []"
    );
    assert_eq!(
        broken_rules("POST", path, &[json, "Idempotency-Key: "], body),
        "needs one valid Idempotency-Key, got [\"\"]"
    );
    let long_65 = "a".repeat(65);
    let header = format!("Idempotency-Key: {long_65}");
    assert_eq!(
        broken_rules("POST", path, &[json, &header], body),
        format!("needs one valid Idempotency-Key, got [\"{long_65}\"]")
    );
    assert_eq!(
        broken_rules("POST", path, &[json, "Idempotency-Key: bad key"], body),
        "needs one valid Idempotency-Key, got [\"bad key\"]"
    );
    assert_eq!(
        broken_rules(
            "POST",
            path,
            &[
                json,
                "Idempotency-Key: good_key-1",
                "Idempotency-Key: good_key-2",
            ],
            body,
        ),
        "needs one valid Idempotency-Key, got [\"good_key-1\", \"good_key-2\"]"
    );
    let long_64 = "a".repeat(64);
    let header = format!("Idempotency-Key: {long_64}");
    assert_eq!(broken_rules("POST", path, &[json, &header], body), "");
    assert_eq!(
        broken_rules("POST", path, &[json, "Idempotency-Key: Az_09-x"], body),
        ""
    );

    let list_body = r#"{"project":"LGT"}"#;
    assert_eq!(
        broken_rules("POST", "/api/tasks/list", &[json], list_body),
        ""
    );
    assert_eq!(
        broken_rules(
            "POST",
            "/api/tasks/list",
            &[json, "Idempotency-Key: Az_09-x"],
            list_body,
        ),
        ""
    );
}

#[test]
fn stub_requires_a_json_content_type() {
    let path = "/api/tasks/delete";
    let body = r#"{"task":"1"}"#;
    let key = "Idempotency-Key: key";

    assert_eq!(
        broken_rules("POST", path, &[key], body),
        "needs Content-Type application/json, got []"
    );
    assert_eq!(
        broken_rules("POST", path, &[key, "Content-Type: text/plain"], body),
        "needs Content-Type application/json, got [\"text/plain\"]"
    );
    assert_eq!(
        broken_rules(
            "POST",
            path,
            &[key, "Content-Type: application/jsonp"],
            body
        ),
        "needs Content-Type application/json, got [\"application/jsonp\"]"
    );
    assert_eq!(
        broken_rules(
            "POST",
            path,
            &[
                key,
                "Content-Type: application/json",
                "Content-Type: application/json",
            ],
            body,
        ),
        "needs Content-Type application/json, got [\"application/json\", \"application/json\"]"
    );
    for value in [
        "application/json; charset=utf-8",
        "Application/JSON; charset=utf-8",
        "application/json ; charset=utf-8",
    ] {
        let header = format!("Content-Type: {value}");
        assert_eq!(broken_rules("POST", path, &[key, &header], body), "");
    }

    let list = "/api/tasks/list";
    let list_body = r#"{"project":"LGT"}"#;
    assert_eq!(
        broken_rules("POST", list, &[], list_body),
        "needs Content-Type application/json, got []"
    );
    assert_eq!(
        broken_rules("POST", list, &["Content-Type: application/json"], list_body),
        ""
    );
    assert_eq!(
        broken_rules(
            "POST",
            list,
            &["Content-Type: Application/JSON; charset=UTF-8"],
            list_body,
        ),
        ""
    );
}

#[test]
fn stub_refuses_a_field_its_route_does_not_know() {
    let json = "Content-Type: application/json";
    let key = "Idempotency-Key: key";
    let write =
        |path: &str, body: &str| -> String { broken_rules("POST", path, &[json, key], body) };

    assert_eq!(
        write("/api/tasks/cancel", r#"{"task":"1","status":"done"}"#),
        "unknown field status"
    );
    assert_eq!(write("/api/tasks/cancel", r#"{"task":"1"}"#), "");
    assert_eq!(
        broken_rules(
            "POST",
            "/api/tasks/list",
            &[json],
            r#"{"project":"LGT","status":"todo"}"#,
        ),
        "unknown field status"
    );
    assert_eq!(
        broken_rules("POST", "/api/tasks/list", &[json], r#"{"project":"LGT"}"#),
        ""
    );
    assert_eq!(
        write(
            "/api/tasks/create",
            r##"{"project":"LGT","title":"x","sections":"# A"}"##
        ),
        "unknown field sections"
    );
    assert_eq!(
        write("/api/tasks/create", r#"{"project":"LGT","title":"x"}"#),
        ""
    );
    assert_eq!(
        write(
            "/api/tasks/bulk",
            r#"{"tasks":["1"],"op":"set","set":{"body_md":"x"}}"#
        ),
        "unknown field set.body_md"
    );
    assert_eq!(
        write(
            "/api/tasks/bulk",
            r#"{"tasks":["1"],"op":"set","set":{"title":"x"}}"#
        ),
        ""
    );
    assert_eq!(
        write(
            "/api/tasks/bulk",
            r#"{"tasks":["1"],"op":"start","set":{"title":"x"}}"#
        ),
        "set goes with op set, and only with it"
    );
    assert_eq!(
        write("/api/tasks/bulk", r#"{"tasks":["1"],"op":"set"}"#),
        "set goes with op set, and only with it"
    );
    assert_eq!(
        write(
            "/api/tasks/bulk",
            r#"{"tasks":["1"],"op":"set","set":null}"#
        ),
        "set goes with op set, and only with it"
    );
    assert_eq!(
        write("/api/tasks/bulk", r#"{"tasks":["1"],"op":"set","set":[]}"#),
        "set goes with op set, and only with it"
    );
    assert_eq!(
        write("/api/tasks/bulk", r#"{"tasks":["1"],"op":"start"}"#),
        ""
    );
}

#[test]
fn stub_requires_the_fields_a_route_cannot_do_without() {
    let json = "Content-Type: application/json";
    let key = "Idempotency-Key: key";
    let write =
        |path: &str, body: &str| -> String { broken_rules("POST", path, &[json, key], body) };

    let required = [
        ("/api/tasks/create", r#"{}"#, "missing field project"),
        (
            "/api/tasks/create-from-sections",
            r#"{}"#,
            "missing field project\nmissing field sections",
        ),
        ("/api/tasks/update", r#"{}"#, "missing field task"),
        ("/api/tasks/delete", r#"{}"#, "missing field task"),
        ("/api/tasks/claim", r#"{}"#, "missing field task"),
        ("/api/tasks/start", r#"{}"#, "missing field task"),
        ("/api/tasks/done", r#"{}"#, "missing field task"),
        ("/api/tasks/cancel", r#"{}"#, "missing field task"),
        ("/api/tasks/reopen", r#"{}"#, "missing field task"),
        (
            "/api/tasks/bulk",
            r#"{}"#,
            "missing field tasks\nmissing field op",
        ),
        ("/api/tasks/comments/create", r#"{}"#, "missing field task"),
        ("/api/tasks/decisions/create", r#"{}"#, "missing field task"),
        (
            "/api/projects/state/update",
            r#"{}"#,
            "missing field project",
        ),
        (
            "/api/projects/tags/rename",
            r#"{}"#,
            "missing field project",
        ),
        (
            "/api/projects/tags/remove",
            r#"{}"#,
            "missing field project",
        ),
    ];
    for (path, body, want) in required {
        assert_eq!(write(path, body), want, "{path}");
    }
    assert_eq!(
        write("/api/tasks/delete", r#"{"task":null}"#),
        "missing field task"
    );
    assert_eq!(
        write("/api/tasks/bulk", r#"{"tasks":["1"],"op":null}"#),
        "missing field op"
    );
    assert_eq!(
        broken_rules("POST", "/api/tasks/list", &[json], r#"{}"#),
        "missing field project"
    );
    assert_eq!(
        broken_rules("POST", "/api/tasks/list", &[json], r#"{"project":null}"#,),
        "missing field project"
    );
    for body in ["", "{", "[]", "null"] {
        assert_eq!(
            write("/api/tasks/delete", body),
            "the body is not a JSON object",
            "{body:?}"
        );
    }

    let good = [
        ("/api/tasks/create", r#"{"project":"LGT","title":"x"}"#),
        (
            "/api/tasks/create-from-sections",
            r##"{"project":"LGT","sections":"# A"}"##,
        ),
        ("/api/tasks/update", r#"{"task":"1","status":"done"}"#),
        ("/api/tasks/delete", r#"{"task":"1"}"#),
        ("/api/tasks/claim", r#"{"task":"1"}"#),
        ("/api/tasks/start", r#"{"task":"1"}"#),
        ("/api/tasks/done", r#"{"task":"1"}"#),
        ("/api/tasks/cancel", r#"{"task":"1"}"#),
        ("/api/tasks/reopen", r#"{"task":"1"}"#),
        ("/api/tasks/bulk", r#"{"tasks":["1"],"op":"start"}"#),
        (
            "/api/tasks/comments/create",
            r#"{"task":"1","body_md":"x"}"#,
        ),
        (
            "/api/tasks/decisions/create",
            r#"{"task":"1","decision":"d","why":"w","evidence_class":"measured","evidence":"e"}"#,
        ),
        (
            "/api/projects/state/update",
            r#"{"project":"LGT","state_md":"x"}"#,
        ),
        (
            "/api/projects/tags/rename",
            r#"{"project":"LGT","from":"a","to":"b"}"#,
        ),
        (
            "/api/projects/tags/remove",
            r#"{"project":"LGT","tag":"a"}"#,
        ),
        ("/api/inbox/mark-read", r#"{}"#),
        ("/api/inbox/mark-read", r#"{"all":true}"#),
        ("/api/tasks/attachments/delete", r#"{}"#),
        (
            "/api/tasks/attachments/delete",
            r#"{"task":"1","name":"a"}"#,
        ),
    ];
    for (path, body) in good {
        assert_eq!(write(path, body), "", "{path} {body}");
    }
    assert_eq!(
        broken_rules("POST", "/api/tasks/list", &[json], r#"{"project":"LGT"}"#),
        ""
    );
}

#[test]
fn stub_refuses_an_unknown_route_or_query_parameter() {
    let json = "Content-Type: application/json";
    let key = "Idempotency-Key: key";
    let write_body = r#"{"project":"LGT","title":"x"}"#;

    assert_eq!(
        broken_rules("GET", "/api/tasks/get/x", &[], ""),
        "unknown route"
    );
    assert_eq!(
        broken_rules("GET", "/api/tasks/create", &[], ""),
        "unknown route"
    );
    assert_eq!(
        broken_rules("POST", "/api/mirror/poke", &[], ""),
        "unknown route"
    );
    assert_eq!(
        broken_rules("POST", "/api/mirror/poke/", &[], ""),
        "unknown route"
    );
    assert_eq!(
        broken_rules("GET", "/api/tasks/get?task=1&bogus=2", &[], ""),
        "unknown query parameter bogus"
    );
    assert_eq!(broken_rules("GET", "/api/tasks/get?task=1", &[], ""), "");
    assert_eq!(
        broken_rules("GET", "/api/server/meta?x=1", &[], ""),
        "unknown query parameter x"
    );
    assert_eq!(
        broken_rules("POST", "/api/tasks/create?x=1", &[json, key], write_body,),
        "unknown query parameter x"
    );
    assert_eq!(
        broken_rules("POST", "/api/tasks/create", &[json, key], write_body),
        ""
    );
}

#[test]
fn stub_has_its_own_rules_for_a_poke_and_a_get() {
    let key = "Idempotency-Key: key";
    assert_eq!(
        broken_rules("GET", "/api/server/meta", &[], "x"),
        "takes no body"
    );
    assert_eq!(broken_rules("GET", "/api/server/meta", &[], ""), "");
    assert_eq!(
        broken_rules(
            "GET",
            "/api/server/meta",
            &["Authorization: Bearer yms_test", key],
            "",
        ),
        ""
    );

    let poke = "/api/mirror/poke/abc_123";
    assert_eq!(broken_rules("POST", poke, &[], ""), "");
    assert_eq!(broken_rules("POST", poke, &[], "{}"), "takes no body");
    assert_eq!(
        broken_rules("POST", poke, &["Authorization: Bearer yms_test"], ""),
        "a poke takes no credential"
    );
    assert_eq!(
        broken_rules("POST", poke, &["Cookie: yms_session=secret"], ""),
        "a poke takes no credential"
    );
    assert_eq!(
        broken_rules("POST", poke, &["Content-Type: text/plain"], ""),
        ""
    );
}

#[test]
fn stub_checks_an_upload() {
    let path = "/api/tasks/attachments/upload?task=1&project=LGT";
    let key = "Idempotency-Key: upload-key";
    let boundary = "b0undary";
    let content_type = format!("Content-Type: multipart/form-data; boundary={boundary}");
    let file = |name: &str, content: &str| {
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n{content}\r\n"
        )
    };
    let field = |name: &str, value: &str| {
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        )
    };
    let finish = |parts: Vec<String>| format!("{}--{boundary}--\r\n", parts.concat());

    let good = finish(vec![file("a.txt", "hello"), file("b.bin", "world")]);
    assert_eq!(broken_rules("POST", path, &[key, &content_type], &good), "");
    assert_eq!(
        broken_rules("POST", path, &[&content_type], &good),
        "needs one valid Idempotency-Key, got []"
    );
    assert_eq!(
        broken_rules(
            "POST",
            path,
            &[key, "Content-Type: application/json"],
            &good,
        ),
        "needs Content-Type multipart/form-data, got [\"application/json\"]"
    );
    let other = "Content-Type: multipart/form-data; boundary=other";
    assert_eq!(
        broken_rules("POST", path, &[key, other], &good),
        "the body is not multipart with the boundary of its Content-Type"
    );
    assert_eq!(
        broken_rules(
            "POST",
            path,
            &[key, "Content-Type: multipart/form-data"],
            &good,
        ),
        "the body is not multipart with the boundary of its Content-Type"
    );

    let with_replace = finish(vec![file("a.txt", "hello"), field("replace", "yes")]);
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], &with_replace),
        "unknown part \"replace\""
    );
    let only_name = finish(vec![field("name", "report.txt")]);
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], &only_name),
        "needs a file part and at most one name part, got [\"name\"]"
    );
    let two_names = finish(vec![
        file("a.txt", "hello"),
        field("name", "one"),
        field("name", "two"),
    ]);
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], &two_names),
        "needs a file part and at most one name part, got [\"file\", \"name\", \"name\"]"
    );
    let unnamed = finish(vec![
        file("a.txt", "hello"),
        format!("--{boundary}\r\nContent-Type: text/plain\r\n\r\nno name\r\n"),
    ]);
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], &unnamed),
        "a part has no name"
    );
    let other_header = finish(vec![
        file("a.txt", "hello"),
        format!("--{boundary}\r\nX-Note: form-data; name=\"file\"\r\n\r\nnot a part name\r\n"),
    ]);
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], &other_header),
        "a part has no name"
    );
    let no_blank_line = finish(vec![
        file("a.txt", "hello"),
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"b.txt\"\r\nno blank line\r\n"
        ),
    ]);
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], &no_blank_line),
        "a part has no empty line after its headers"
    );
    let lower_case = finish(vec![format!(
        "--{boundary}\r\ncontent-disposition: form-data; name=\"file\"; filename=\"c.txt\"\r\n\r\nhello\r\n"
    )]);
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], &lower_case),
        ""
    );

    for head in [
        "Content-Disposition: attachment; name=\"file\"\r\n\r\nhello\r\n",
        "Content-Disposition: form-data; name=\"file\r\n\r\nhello\r\n",
        "Content-Disposition: form-data; name=file\r\n\r\nhello\r\n",
        "\r\nplain\r\n",
        "\r\nContent-Disposition: form-data; name=\"file\"\r\n\r\nhello\r\n",
    ] {
        let body = finish(vec![
            file("a.txt", "hello"),
            format!("--{boundary}\r\n{head}"),
        ]);
        assert_eq!(
            broken_rules("POST", path, &[key, &content_type], &body),
            "a part has no name",
            "{head:?}"
        );
    }

    let after = format!("{}other text\r\n", finish(vec![file("a.txt", "hello")]));
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], &after),
        "the body goes on after its closing delimiter"
    );
    let two_messages = format!(
        "{}{}",
        finish(vec![field("name", "report.txt")]),
        finish(vec![file("a.txt", "hello")])
    );
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], &two_messages),
        "the body goes on after its closing delimiter"
    );
    let no_line_end = &good[..good.len() - 2];
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], no_line_end),
        "the body is not multipart with the boundary of its Content-Type"
    );
    let no_closing = good.strip_suffix(&format!("--{boundary}--\r\n")).unwrap();
    assert_eq!(
        broken_rules("POST", path, &[key, &content_type], no_closing),
        "the body is not multipart with the boundary of its Content-Type"
    );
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
        "/api/server/meta",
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
        "/api/auth/me",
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
        "/api/projects/get?project=LGT&counts=true",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: concat!(
                r#"{"key":"LGT","name":"Logistic","statuses":{"list":["#,
                r#"{"name":"todo","category":"open"},{"name":"doing","category":"started"},"#,
                r#"{"name":"blocked","category":"blocked"},{"name":"done","category":"done"},"#,
                r#"{"name":"cancelled","category":"canceled"}]},"#,
                r#""task_counts":{"todo":31,"doing":2,"blocked":1,"done":420,"cancelled":12}}"#
            )
            .into(),
        },
    )
}

fn init_text(url: &str) -> String {
    format!(
        concat!(
            "initialized cloud tracker\n",
            "  server:   {}  (0.4.0)\n",
            "  project:  LGT  Logistic\n",
            "  actor:    claude\n",
            "  tasks:    34 open\n"
        ),
        url
    )
}

/// `yman init --cloud <URL> --project LGT` with a test token. `YMAN_URL` and
/// `YMAN_PROJECT` stay unset: the flags name the target.
fn init_cloud_cmd(fx: &common::Fx, dir: &Path, url: &str) -> assert_cmd::Command {
    let mut cmd = fx.yman(dir);
    cmd.env("YMAN_TOKEN", "yms_test")
        .args(["init", "--cloud", url, "--project", "LGT"]);
    cmd
}

/// A `429` on `/server/meta` carrying `retry_after_secs` and the matching header.
fn rate_limited(secs: u64) -> Exchange {
    Exchange::new(
        "GET",
        "/api/server/meta",
        Reply::Json {
            status: 429,
            headers: vec![("Retry-After".into(), secs.to_string())],
            body: format!(
                r#"{{"code":"request.rate_limited","params":{{"retry_after_secs":{secs}}},"request_id":"r-1"}}"#
            ),
        },
    )
}

/// Every request of this build names it in `Client-Version`.
fn assert_client_version(request: &common::stub::Seen) {
    let values: Vec<&str> = request
        .headers
        .iter()
        .filter(|(name, _)| name == "client-version")
        .map(|(_, value)| value.as_str())
        .collect();
    assert_eq!(
        values,
        [concat!("yman/", env!("CARGO_PKG_VERSION"))],
        "{request:?}"
    );
}

/// The same answer with `Client-Outdated: <current>` on it.
fn outdated(mut exchange: Exchange, current: &str) -> Exchange {
    let Reply::Json { headers, .. } = &mut exchange.reply else {
        panic!("a JSON answer")
    };
    headers.push(("Client-Outdated".into(), current.into()));
    exchange
}

/// A refusal of `GET <path>`.
fn refusal(path: &str, status: u16, body: &str) -> Exchange {
    Exchange::new(
        "GET",
        path,
        Reply::Json {
            status,
            headers: vec![],
            body: body.into(),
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
            "/api/server/meta",
            "/api/auth/me",
            "/api/projects/get?project=LGT&counts=true"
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
            Some("Bearer yms_test"),
            "{request:?}"
        );
        assert_eq!(
            header("user-agent"),
            Some(concat!("yman/", env!("CARGO_PKG_VERSION"))),
            "{request:?}"
        );
        assert_eq!(header("accept"), Some("application/json"), "{request:?}");
    }
    for request in &seen {
        assert_client_version(request);
    }
}

/// The note about a newer `yman` comes once, however many answers carry the
/// header, and leaves stdout alone.
#[test]
fn cloud_outdated_client_is_told_once() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let note = format!(
        "note: yman 99.0.0 is available; this is {}\n",
        env!("CARGO_PKG_VERSION")
    );

    for json in [false, true] {
        let stub = Stub::start(vec![
            outdated(meta_answer(), "99.0.0"),
            outdated(me_answer(), "99.0.0"),
            outdated(project_answer(), "99.0.0"),
        ]);
        let mut cmd = fx.cloud(&plain, &stub);
        cmd.arg("status");
        let want = if json {
            cmd.arg("--json");
            format!("{}\n", status_json(&stub.url()))
        } else {
            status_text(&stub.url())
        };
        let out = cmd.output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
        assert_eq!(stdout(&out), want);
        assert_eq!(stderr(&out), note);
    }

    // On a `429` and then on the `200` that follows it.
    let stub = Stub::start(vec![
        outdated(rate_limited(0), "99.0.0"),
        outdated(meta_answer(), "99.0.0"),
        me_answer(),
        project_answer(),
    ]);
    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    assert_eq!(stderr(&out), note);
}

/// A refusal carries the note too, ahead of its error; a `426` says it all
/// itself.
#[test]
fn cloud_outdated_note_goes_with_a_refusal() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let v = env!("CARGO_PKG_VERSION");

    let body = r#"{"code":"projects.project_not_found","params":{"key":"LGT"},"request_id":"r-1"}"#;
    let stub = Stub::start(vec![outdated(
        refusal("/api/server/meta", 404, body),
        "99.0.0",
    )]);
    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "note: yman 99.0.0 is available; this is {v}\n\
             error: no project LGT at {}; check .yman.toml\n",
            stub.url()
        )
    );

    let body =
        r#"{"code":"request.client_outdated","params":{"minimum":"99.0.0"},"request_id":"r-1"}"#;
    let stub = Stub::start(vec![outdated(
        refusal("/api/server/meta", 426, body),
        "99.0.0",
    )]);
    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: yman {v} is too old for {} (needs 99.0.0 or newer)\n",
            stub.url()
        )
    );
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

#[test]
fn cloud_init_prints_the_summary() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![meta_answer(), me_answer(), project_answer()]);

    let out = fx.cloud(&plain, &stub).arg("init").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), init_text(&stub.url()));
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    let paths: Vec<&str> = seen.iter().map(|s| s.path_and_query.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/api/server/meta",
            "/api/auth/me",
            "/api/projects/get?project=LGT&counts=true"
        ],
        "{seen:?}"
    );
    for request in &seen {
        assert_eq!(request.method, "GET", "{request:?}");
    }
    assert_eq!(std::fs::read_dir(&plain).unwrap().count(), 0);
}

#[test]
fn cloud_init_ignores_git_flags() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![meta_answer(), me_answer(), project_answer()]);

    let out = fx
        .cloud(&plain, &stub)
        .args([
            "init",
            "--remote",
            "https://example.test/r.git",
            "--offline",
            "--hooks",
            "--refresh",
            "manual",
        ])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), init_text(&stub.url()));
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    let paths: Vec<&str> = seen.iter().map(|s| s.path_and_query.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/api/server/meta",
            "/api/auth/me",
            "/api/projects/get?project=LGT&counts=true"
        ],
        "{seen:?}"
    );
    assert_eq!(std::fs::read_dir(&plain).unwrap().count(), 0);
}

#[test]
fn cloud_init_without_token() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);

    let out = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .arg("init")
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
fn cloud_key_check_init_fails_closed_and_writes_nothing() {
    // The cloud-mode key check: `init` reports success only after all three
    // reads succeed, and no run, success or failure, touches the clone it runs
    // in: refs, status, hooks, `.git/config` and `.yman.toml` stay byte for
    // byte, and no `.yman` appears.
    #[derive(Debug, PartialEq, Eq)]
    struct Snapshot {
        refs: String,
        status: String,
        hooks: Vec<String>,
        config: Vec<u8>,
        toml: Vec<u8>,
    }

    let fx = common::Fx::new();
    let toml_path = fx.a.join(".yman.toml");
    let toml_text =
        |url: &str| format!("backend = \"cloud\"\nurl = \"{url}\"\nproject = \"LGT\"\n");
    let snapshot = || {
        let mut hooks: Vec<String> = std::fs::read_dir(fx.a.join(".git/hooks"))
            .expect("read .git/hooks")
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        hooks.sort();
        Snapshot {
            refs: fx.git(&fx.a, &["for-each-ref"]),
            status: fx.git(&fx.a, &["status", "--porcelain", "--ignored"]),
            hooks,
            config: std::fs::read(fx.a.join(".git/config")).expect("read .git/config"),
            toml: std::fs::read(&toml_path).expect("read .yman.toml"),
        }
    };
    let unchanged = |before: &Snapshot| {
        let after = snapshot();
        assert_eq!(after, *before, "the clone changed");
        assert!(!fx.a.join(".yman").exists(), ".yman was created");
        assert!(
            !after.refs.lines().any(|line| line.contains("refs/yman/")),
            "{:?}",
            after.refs
        );
    };
    let paths = |stub: &Stub| -> Vec<String> {
        stub.seen()
            .iter()
            .map(|request| request.path_and_query.clone())
            .collect()
    };

    // (a) All three reads succeed: the summary is the only output, and it
    // comes only once every check passed.
    let stub = Stub::start(vec![meta_answer(), me_answer(), project_answer()]);
    std::fs::write(&toml_path, toml_text(&stub.url())).unwrap();
    let before = snapshot();
    let out = fx.cloud(&fx.a, &stub).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), init_text(&stub.url()));
    assert_eq!(stderr(&out), "");
    assert_eq!(
        paths(&stub),
        [
            "/api/server/meta",
            "/api/auth/me",
            "/api/projects/get?project=LGT&counts=true"
        ],
        "{:?}",
        stub.seen()
    );
    for request in stub.seen() {
        assert_eq!(request.method, "GET", "{request:?}");
    }
    unchanged(&before);

    // (b) A 500 on `/auth/me`: exit 5 and an empty stdout, so no agent takes
    // a dead tracker for a working one.
    let stub = Stub::start(vec![
        meta_answer(),
        Exchange::new(
            "GET",
            "/api/auth/me",
            Reply::Json {
                status: 500,
                headers: vec![],
                body: r#"{"code":"request.internal","params":{},"detail":"d","request_id":"r-1"}"#
                    .into(),
            },
        ),
    ]);
    std::fs::write(&toml_path, toml_text(&stub.url())).unwrap();
    let before = snapshot();
    let out = fx.cloud(&fx.a, &stub).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!("error: {} failed (500)\n  request_id: r-1\n", stub.url())
    );
    assert_eq!(
        paths(&stub),
        ["/api/server/meta", "/api/auth/me"],
        "{:?}",
        stub.seen()
    );
    unchanged(&before);

    // (c) The project does not exist on this server.
    let stub = Stub::start(vec![
        meta_answer(),
        me_answer(),
        Exchange::new(
            "GET",
            "/api/projects/get?project=LGT&counts=true",
            Reply::Json {
                status: 404,
                headers: vec![],
                body: r#"{"code":"projects.project_not_found","params":{"key":"LGT"},"detail":"d","request_id":"r-1"}"#
                    .into(),
            },
        ),
    ]);
    std::fs::write(&toml_path, toml_text(&stub.url())).unwrap();
    let before = snapshot();
    let out = fx.cloud(&fx.a, &stub).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: no project LGT at {}; check .yman.toml\n",
            stub.url()
        )
    );
    assert_eq!(
        paths(&stub),
        [
            "/api/server/meta",
            "/api/auth/me",
            "/api/projects/get?project=LGT&counts=true"
        ],
        "{:?}",
        stub.seen()
    );
    unchanged(&before);

    // (d) The key belongs to a project mirrored from git.
    let stub = Stub::start(vec![
        meta_answer(),
        me_answer(),
        Exchange::new(
            "GET",
            "/api/projects/get?project=LGT&counts=true",
            Reply::Json {
                status: 409,
                headers: vec![],
                body:
                    r#"{"code":"projects.git_project","params":{"key":"LGT","git_url":"g"},"detail":"d","request_id":"r-1"}"#
                        .into(),
            },
        ),
    ]);
    std::fs::write(&toml_path, toml_text(&stub.url())).unwrap();
    let before = snapshot();
    let out = fx.cloud(&fx.a, &stub).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: project LGT is mirrored from git; use git mode in its repository\n"
    );
    assert_eq!(
        paths(&stub),
        [
            "/api/server/meta",
            "/api/auth/me",
            "/api/projects/get?project=LGT&counts=true"
        ],
        "{:?}",
        stub.seen()
    );
    unchanged(&before);
}

#[test]
fn cloud_init_cloud_writes_the_file_and_switches_mode() {
    let fx = common::Fx::new();
    let start = fx.a.join("sub");
    std::fs::create_dir_all(&start).unwrap();
    let root = std::fs::canonicalize(&fx.a).unwrap();
    let toml_path = root.join(".yman.toml");
    let toml_text =
        |url: &str| format!("backend = \"cloud\"\nurl = \"{url}\"\nproject = \"LGT\"\n");

    // One stub serves all three runs: the file pins the URL, so a stub on a
    // new port could not be the one the file names.
    let script = || vec![meta_answer(), me_answer(), project_answer()];
    let stub = Stub::start([script(), script(), script()].concat());

    // (a) From a subdirectory the file goes to the repository root and the
    // note names it; the summary prints only after the reads.
    let out = init_cloud_cmd(&fx, &start, &stub.url()).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), init_text(&stub.url()));
    assert_eq!(
        stderr(&out),
        format!(
            "note: wrote {}; commit it so every clone uses cloud mode\n",
            toml_path.display()
        )
    );
    assert_eq!(
        std::fs::read_to_string(&toml_path).unwrap(),
        toml_text(&stub.url())
    );
    let seen = stub.seen();
    let paths: Vec<&str> = seen.iter().map(|r| r.path_and_query.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/api/server/meta",
            "/api/auth/me",
            "/api/projects/get?project=LGT&counts=true"
        ],
        "{seen:?}"
    );

    // (b) Plain `init` in the root: detection reads the file, so the same
    // summary prints with the token in the environment but no URL or project
    // there.
    let out = fx
        .yman(&root)
        .env("YMAN_TOKEN", "yms_test")
        .arg("init")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), init_text(&stub.url()));
    assert_eq!(stderr(&out), "");
    assert_eq!(stub.seen().len(), 6, "{:?}", stub.seen());

    // (c) `init --cloud` again: an identical file is checked, not rewritten,
    // and prints no note.
    let bytes = std::fs::read(&toml_path).unwrap();
    let out = init_cloud_cmd(&fx, &root, &stub.url()).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), init_text(&stub.url()));
    assert_eq!(stderr(&out), "");
    assert_eq!(std::fs::read(&toml_path).unwrap(), bytes);
    assert_eq!(stub.seen().len(), 9, "{:?}", stub.seen());
}

#[test]
fn cloud_key_check_init_cloud_refuses() {
    // Every case runs against a stub that would answer the whole happy script,
    // so a local check that went missing would succeed and write.
    #[derive(Debug, PartialEq, Eq)]
    struct GitSnapshot {
        refs: String,
        status: String,
        hooks: Vec<String>,
        config: Vec<u8>,
    }

    let fx = common::Fx::new();
    let snapshot = |dir: &Path| {
        let mut hooks: Vec<String> = std::fs::read_dir(dir.join(".git/hooks"))
            .expect("read .git/hooks")
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        hooks.sort();
        GitSnapshot {
            refs: fx.git(dir, &["for-each-ref"]),
            status: fx.git(dir, &["status", "--porcelain", "--ignored"]),
            hooks,
            config: std::fs::read(dir.join(".git/config")).expect("read .git/config"),
        }
    };
    let happy = || {
        Stub::start(vec![meta_answer(), me_answer(), project_answer()])
            // The full script is on purpose: a missing local check would
            // reach the server, so the leftover exchanges are expected.
            .allow_unused()
    };

    // (a) A git-mode tracker in `.yman`: nothing is sent and nothing is
    // written; the tracker's refs stay.
    fx.yman(&fx.a)
        .args(["init", "--offline"])
        .assert()
        .success();
    let toml_path = fx.a.join(".yman.toml");
    let before = snapshot(&fx.a);
    assert!(
        before.refs.lines().any(|line| line.contains("refs/yman/")),
        "{:?}",
        before.refs
    );
    let stub = happy();
    let out = init_cloud_cmd(&fx, &fx.a, &stub.url()).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: .yman holds a git-mode tracker; it is converted on the server, not by init --cloud\n"
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert!(!toml_path.exists(), ".yman.toml was written");
    assert!(fx.a.join(".yman").exists(), ".yman disappeared");
    assert_eq!(snapshot(&fx.a), before, "the clone changed");

    // (b) A file for another project: refused with its path, bytes untouched.
    let root = std::fs::canonicalize(&fx.b).unwrap();
    let toml_path = root.join(".yman.toml");
    let stub = happy();
    let text = format!(
        "backend = \"cloud\"\nurl = \"{}\"\nproject = \"OTHER\"\n",
        stub.url()
    );
    std::fs::write(&toml_path, &text).unwrap();
    let before = snapshot(&fx.b);
    let out = init_cloud_cmd(&fx, &fx.b, &stub.url()).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: {} already exists and selects another backend, url or project; edit or remove it first\n",
            toml_path.display()
        )
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert_eq!(std::fs::read_to_string(&toml_path).unwrap(), text);
    assert_eq!(snapshot(&fx.b), before, "the clone changed");

    // (c) A non-loopback `http` URL: refused before the file is looked at.
    std::fs::remove_file(&toml_path).unwrap();
    let before = snapshot(&fx.b);
    let stub = happy();
    let out = init_cloud_cmd(&fx, &fx.b, "http://example.test")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: invalid --cloud: url \"http://example.test\" is not https://<host>[:<port>] (http is allowed only for localhost and 127.0.0.1)\n"
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert!(!toml_path.exists(), ".yman.toml was written");
    assert_eq!(snapshot(&fx.b), before, "the clone changed");
}

#[test]
fn cloud_key_check_init_cloud_writes_after_the_server() {
    let fx = common::Fx::new();
    let toml_path = fx.b.join(".yman.toml");

    // (a) No token: the reads cannot start, so no file appears.
    let stub = Stub::start(vec![]);
    let out = fx
        .yman(&fx.b)
        .env_remove("YMAN_TOKEN")
        .args(["init", "--cloud", &stub.url(), "--project", "LGT"])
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
    assert!(
        !toml_path.exists(),
        ".yman.toml was written without a token"
    );

    // (b) A 500 on `/auth/me`: exit 5, and still no file.
    let stub = Stub::start(vec![
        meta_answer(),
        Exchange::new(
            "GET",
            "/api/auth/me",
            Reply::Json {
                status: 500,
                headers: vec![],
                body: r#"{"code":"request.internal","params":{},"detail":"d","request_id":"r-1"}"#
                    .into(),
            },
        ),
    ]);
    let out = init_cloud_cmd(&fx, &fx.b, &stub.url()).output().unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!("error: {} failed (500)\n  request_id: r-1\n", stub.url())
    );
    let paths: Vec<String> = stub
        .seen()
        .iter()
        .map(|r| r.path_and_query.clone())
        .collect();
    assert_eq!(
        paths,
        ["/api/server/meta", "/api/auth/me"],
        "{:?}",
        stub.seen()
    );
    assert!(
        !toml_path.exists(),
        ".yman.toml was written after a failed read"
    );

    // (c) The project is missing: exit 1, and still no file.
    let stub = Stub::start(vec![
        meta_answer(),
        me_answer(),
        Exchange::new(
            "GET",
            "/api/projects/get?project=LGT&counts=true",
            Reply::Json {
                status: 404,
                headers: vec![],
                body:
                    r#"{"code":"projects.project_not_found","params":{"key":"LGT"},"detail":"d","request_id":"r-1"}"#
                        .into(),
            },
        ),
    ]);
    let out = init_cloud_cmd(&fx, &fx.b, &stub.url()).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: no project LGT at {}; check .yman.toml\n",
            stub.url()
        )
    );
    let paths: Vec<String> = stub
        .seen()
        .iter()
        .map(|r| r.path_and_query.clone())
        .collect();
    assert_eq!(
        paths,
        [
            "/api/server/meta",
            "/api/auth/me",
            "/api/projects/get?project=LGT&counts=true"
        ],
        "{:?}",
        stub.seen()
    );
    assert!(
        !toml_path.exists(),
        ".yman.toml was written after a failed read"
    );
}

#[test]
fn cloud_init_cloud_flag_rules() {
    let fx = common::Fx::new();
    let toml_path = fx.b.join(".yman.toml");

    // `--project` without `--cloud`: clap rejects it before `main` runs.
    let out = fx
        .yman(&fx.b)
        .args(["init", "--project", "LGT"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");

    // A git-only flag with `--cloud`: also a usage error.
    let out = fx
        .yman(&fx.b)
        .args([
            "init",
            "--cloud",
            "https://t.example.com",
            "--project",
            "LGT",
            "--offline",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");

    assert!(!toml_path.exists(), ".yman.toml was written");
    assert!(!fx.b.join(".yman").exists(), ".yman was created");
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
            "/api/auth/me",
            Reply::Json {
                status: 401,
                headers: vec![],
                body: r#"{"code":"request.unauthenticated","params":{},"detail":"d","request_id":"r-1"}"#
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
    assert_bearer(&stub, "yms_test");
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
            "[\"https://other.example.test\"]\ntoken = \"yms_other\"\n\n[\"{}\"]\ntoken = \"yms_file\"\n",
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
    assert_bearer(&stub, "yms_file");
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
            "[\"https://other.example.test\"]\ntoken = \"yms_other\"\n\n[\"{}\"]\ntoken = \"yms_file\"\n",
            stub.url()
        ),
        0o600,
    );

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    assert_eq!(stderr(&out), "");
    assert_bearer(&stub, "yms_test");
}

#[test]
fn cloud_file_without_this_url_has_no_token() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);
    write_credentials(
        &fx,
        "[\"https://other.example.test\"]\ntoken = \"yms_other\"\n",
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
        &format!("[\"{}\"]\ntoken = \"yms_file\"\n", stub.url()),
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
    assert_bearer(&stub, "yms_file");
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
        &format!("[\"{}\"]\ntoken = \"yms_file\"\n", stub.url()),
        0o644,
    );

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    assert_eq!(stderr(&out), "");
    assert_bearer(&stub, "yms_test");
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
    let path = credentials_path(&fx);

    for body in [
        "token = \"yms_secret\n",
        "token = yms_secret\n",
        "token = \"yms_secret\"\ntoken = \"yms_secret\"\n",
    ] {
        let stub = Stub::start(vec![]);
        write_credentials(&fx, &format!("[\"{}\"]\n{body}", stub.url()), 0o600);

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
        assert!(!err.contains("yms_secret"), "{err}");
        assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    }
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
        .env("YMAN_TOKEN", "yms_test")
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
        Exchange::new("GET", "/api/server/meta", Reply::Close),
        Exchange::new("GET", "/api/server/meta", Reply::Close),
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
        "/api/server/meta",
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
    // The error object would map to its own sentence if the redirect went
    // to the mapper; the body of a redirect is not an answer.
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/server/meta",
        Reply::Json {
            status: 302,
            headers: vec![("Location".into(), "/api/moved".into())],
            body: r#"{"code":"request.csrf_failed","params":{},"detail":"d","request_id":"r-1"}"#
                .into(),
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
        Exchange::new("GET", "/api/server/meta", Reply::Close),
        meta_answer(),
        me_answer(),
        project_answer(),
    ]);

    let out = fx.cloud(&plain, &stub).arg("status").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), status_text(&stub.url()));
    let seen = stub.seen();
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert_eq!(seen[0].path_and_query, "/api/server/meta");
    assert_eq!(seen[1].path_and_query, "/api/server/meta");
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
    assert_eq!(seen[0].path_and_query, "/api/server/meta");
    assert_eq!(seen[1].path_and_query, "/api/server/meta");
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
            "/api/projects/get?project=LGT&counts=true",
            Reply::Json {
                status: 404,
                headers: vec![],
                body: r#"{"code":"projects.project_not_found","params":{"key":"LGT"},"detail":"d","request_id":"r-1"}"#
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
        .env("YMAN_TOKEN", "yms_test")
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
        .write_stdin("yms_new\n")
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
    assert_eq!(seen[0].path_and_query, "/api/auth/me");
    assert_bearer(&stub, "yms_new");

    let path = credentials_path(&fx);
    let table: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(table[&stub.url()]["token"].as_str(), Some("yms_new"));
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
    let other = "[\"http://other.example.test\"]\ntoken = \"yms_other\"\n".to_string();
    write_credentials(
        &fx,
        &format!("{other}\n[\"{}\"]\ntoken = \"yms_old\"\n", stub.url()),
        0o600,
    );

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .write_stdin("yms_new\n")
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
    assert_eq!(table[&stub.url()]["token"].as_str(), Some("yms_new"));
}

#[test]
fn cloud_login_rejected_token_writes_nothing() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/auth/me",
        Reply::Json {
            status: 401,
            headers: vec![],
            body:
                r#"{"code":"request.unauthenticated","params":{},"detail":"d","request_id":"r-1"}"#
                    .into(),
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .write_stdin("yms_new\n")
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

/// The two commands that rewrite the credentials file replace or remove this
/// server's token and keep the tables of other servers.
#[test]
fn cloud_login_replaces_and_logout_removes_a_stored_token() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        me_answer(),
        meta_answer(),
        me_answer(),
        project_answer(),
    ]);
    let path = credentials_path(&fx);
    let other = "http://other.example.test";
    let stored = format!(
        "[\"{}\"]\ntoken = \"yms_stored\"\n\n[\"{other}\"]\ntoken = \"yms_other\"\n",
        stub.url()
    );
    let read_table =
        || -> toml::Table { toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap() };

    write_credentials(&fx, &stored, 0o600);
    let out = fx
        .cloud(&plain, &stub)
        .env("YMAN_TOKEN", "yms_env")
        .arg("login")
        .write_stdin("yms_new\n")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_bearer(&stub, "yms_new");
    let table = read_table();
    assert_eq!(table[&stub.url()]["token"].as_str(), Some("yms_new"));
    assert_eq!(table[other]["token"].as_str(), Some("yms_other"));

    let out = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .arg("status")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_bearer(&stub, "yms_new");

    write_credentials(&fx, &stored, 0o600);
    let sent = stub.seen().len();
    for _ in 0..2 {
        let out = fx
            .cloud(&plain, &stub)
            .env("YMAN_TOKEN", "yms_env")
            .args(["login", "--logout"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
        assert_eq!(stub.seen().len(), sent, "{:?}", stub.seen());
        let table = read_table();
        assert!(!table.contains_key(&stub.url()), "{table:?}");
        assert_eq!(table[other]["token"].as_str(), Some("yms_other"));
    }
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
        .write_stdin("yms_new\n")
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
    let old = format!("[\"{}\"]\ntoken = \"yms_old\"\n", stub.url());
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
        .write_stdin("yms_new\n")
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
        &format!("[\"{}\"]\ntoken = \"yms_old\"\n", stub.url()),
        0o644,
    );

    let out = fx
        .cloud(&plain, &stub)
        .arg("login")
        .write_stdin("yms_new\n")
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
            "[\"http://other.example.test\"]\ntoken = \"yms_other\"\n\n[\"{}\"]\ntoken = \"yms_old\"\n",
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
        Some("yms_other")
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
        .write_stdin("yms_other\n")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));

    // b. Store one for the second; both tables are kept.
    let out = fx
        .cloud(&plain, &ours)
        .env_remove("YMAN_TOKEN")
        .arg("login")
        .write_stdin("yms_ours\n")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!("logged in to {} as claude\n", ours.url())
    );

    let path = credentials_path(&fx);
    let table: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(table[&other.url()]["token"].as_str(), Some("yms_other"));
    assert_eq!(table[&ours.url()]["token"].as_str(), Some("yms_ours"));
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
    assert_eq!(table[&other.url()]["token"].as_str(), Some("yms_other"));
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
    assert_bearer(&other, "yms_other");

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
        "[\"{}\"]\ntoken = \"yms_ours\"\n\n[\"http://other.example.test\"]\ntoken = \"yms_other\"\n",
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
    assert!(!err.contains("yms_ours"), "{err}");
    assert!(!err.contains("yms_other"), "{err}");
}

/// One CLI row (api §16.1) with the fields `wire::Row` reads, the rest left
/// out as unknown fields.
fn server_row(
    local_id: &str,
    project_key: &str,
    title: &str,
    status: &str,
    priority: u8,
    task_type: &str,
    dir: &str,
) -> String {
    format!(
        r#"{{"local_id":"{local_id}","project_key":"{project_key}","title":"{title}","status":"{status}","priority":{priority},"type":"{task_type}","assignee":null,"tags":[],"links":[],"related":[],"created_at":"2026-11-23T20:23:33Z","updated_at":"2026-11-23T20:23:33Z","closed_at":null,"comment_count":0,"attachment_count":0,"dir":"{dir}"}}"#
    )
}

/// [`server_row`] with `extra` (a leading `,`) added inside the object, for
/// `waits_on` and `body_md`.
fn with_extra(mut row: String, extra: &str) -> String {
    row.pop();
    row.push_str(extra);
    row.push('}');
    row
}

fn tasks_answer(body: String) -> Exchange {
    Exchange::new(
        "POST",
        "/api/tasks/list",
        Reply::Json {
            status: 200,
            headers: vec![],
            body,
        },
    )
}

fn plan_exchange(path_and_query: &str, body: String) -> Exchange {
    Exchange::new(
        "GET",
        path_and_query,
        Reply::Json {
            status: 200,
            headers: vec![],
            body,
        },
    )
}

#[test]
fn cloud_ls_prints_the_git_table() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![tasks_answer(
        concat!(
            r#"{"items":["#,
            r#"{"local_id":"14","project_key":"LGT","title":"Fix login","status":"todo","#,
            r#""priority":2,"type":"bug","assignee":null,"tags":["ui"],"#,
            r#""links":[],"related":[],"#,
            r#""created_at":"2026-11-23T20:23:33Z","updated_at":"2026-11-23T20:23:33Z","#,
            r#""closed_at":null,"comment_count":2,"attachment_count":1,"#,
            r#""dir":"2.14.fix-login"},"#,
            r#"{"local_id":"15","project_key":"LGT","title":"Ship sync","status":"doing","#,
            r#""priority":3,"type":"feature","assignee":null,"tags":[],"#,
            r#""links":[],"related":[],"#,
            r#""created_at":"2026-11-24T00:00:00Z","updated_at":"2026-11-24T00:00:00Z","#,
            r#""closed_at":null,"comment_count":0,"attachment_count":0,"#,
            r#""dir":"3.15.ship-sync"}"#,
            r#"]}"#
        )
        .to_string(),
    )]);

    let out = fx.cloud(&plain, &stub).arg("ls").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    // No header: stdout is a pipe. Columns pad by character count, trailing
    // empty columns are dropped, and no count prints as blank.
    assert_eq!(
        stdout(&out),
        "2  14  todo   Fix login  ui  1  2\n\
         3  15  doing  Ship sync\n"
    );
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].path_and_query, "/api/tasks/list");
}

/// The aliases `list` and `close` send what `ls` and `done` send and print
/// what they print.
#[test]
fn cloud_list_and_close_are_aliases_of_ls_and_done() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let listing =
        || {
            Exchange::new(
            "POST",
            "/api/tasks/list",
            ok_json(concat!(
                r#"{"items":[{"local_id":"14","project_key":"LGT","title":"Fix login","#,
                r#""status":"todo","priority":2,"type":"bug","assignee":null,"tags":["ui"],"#,
                r#""links":[],"related":[],"#,
                r#""created_at":"2026-11-23T20:23:33Z","updated_at":"2026-11-23T20:23:33Z","#,
                r#""closed_at":null,"comment_count":2,"attachment_count":1,"#,
                r#""dir":"2.14.fix-login"}]}"#
            )
            .to_string()),
        )
        };
    let closing = || {
        let changes = r#"{"status":["todo","done"]}"#;
        verb_post("done", patched(changes, true, ""))
    };
    let stub = Stub::start(vec![listing(), listing(), closing(), closing()]);
    let run = |args: &[&str]| {
        let out = fx.cloud(&plain, &stub).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{args:?}: {}", stderr(&out));
        (stdout(&out), stderr(&out))
    };

    let ls = run(&["ls", "-t", "ui"]);
    assert_eq!(ls.0, "2  14  todo  Fix login  ui  1  2\n");
    assert_eq!(run(&["list", "-t", "ui"]), ls);
    let done = run(&["done", "14", "-m", "x"]);
    assert_eq!(done.0, "14: status todo -> done\n14: commented\n");
    assert_eq!(run(&["close", "14", "-m", "x"]), done);

    let seen = stub.seen();
    assert_eq!(seen.len(), 4, "{seen:?}");
    for (real, alias) in [(0, 1), (2, 3)] {
        assert_eq!(seen[alias].method, seen[real].method);
        assert_eq!(seen[alias].path_and_query, seen[real].path_and_query);
        assert_eq!(seen[alias].body, seen[real].body);
    }
}

#[test]
fn cloud_ls_sends_every_filter() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "POST",
        "/api/tasks/list",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: concat!(
                r#"{"items":["#,
                r#"{"local_id":"14","project_key":"LGT","title":"Fix login","#,
                r#""status":"todo","priority":2,"type":"bug","assignee":null,"#,
                r#""tags":["ui"],"links":[],"related":[],"#,
                r#""created_at":"2026-11-23T20:23:33Z","updated_at":"2026-11-23T20:23:33Z","#,
                r#""closed_at":null,"comment_count":2,"attachment_count":1,"#,
                r#""dir":"2.14.fix-login","body_md":"line"}"#,
                r#"]}"#
            )
            .into(),
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args([
            "ls",
            "-s",
            "todo",
            "-s",
            "doing",
            "-t",
            "Auth",
            "--type",
            "bug",
            "--assignee",
            " claude ",
            "-p",
            "2",
            "--related",
            "7",
            "-q",
            "login",
            "-a",
            "-n",
            "3",
            "-l",
        ])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "2  14  todo  Fix login  ui  1  2\n    line\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    let body: serde_json::Value = serde_json::from_slice(&seen[0].body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({
            "project": "LGT",
            "statuses": ["todo", "doing"],
            "tags": ["auth"],
            "types": ["bug"],
            "assignee": "claude",
            "priority": 2,
            "related": "7",
            "q": "login",
            "all": true,
            "limit": 3,
            "long": true,
        })
    );
    assert!(
        seen[0]
            .headers
            .contains(&("content-type".into(), "application/json".into())),
        "{seen:?}"
    );
    assert!(
        !seen[0]
            .headers
            .iter()
            .any(|(name, _)| name == "idempotency-key"),
        "{seen:?}"
    );
}

#[test]
fn cloud_ls_json_adds_the_cloud_keys() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub =
        Stub::start(vec![tasks_answer(concat!(
        r#"{"items":["#,
        r#"{"local_id":"14","project_key":"LGT","title":"Fix login","status":"todo","#,
        r#""priority":2,"type":"bug","assignee":null,"tags":["ui"],"#,
        r#""links":["bug/1"],"related":["7"],"#,
        r#""created_at":"2026-11-23T20:23:33.5+03:00","#,
        r#""updated_at":"2026-11-24T01:02:03Z","#,
        r#""closed_at":null,"comment_count":2,"attachment_count":1,"#,
        r#""dir":"2.14.fix-login","due":"2026-12-01","estimate_minutes":90,"#,
        r#""url":"https://t.example.test/14"},"#,
        r#"{"local_id":"15","project_key":"LGT","title":"Ship sync","status":"done","#,
        r#""priority":3,"type":"feature","assignee":"claude","tags":[],"#,
        r#""links":[],"related":[],"#,
        r#""created_at":"2026-11-24T00:00:00Z","updated_at":"2026-11-24T00:00:00Z","#,
        r#""closed_at":"2026-11-25T00:00:00+02:00","comment_count":0,"attachment_count":0,"#,
        r#""dir":"done/3.15.ship-sync"}"#,
        r#"]}"#
    )
    .to_string())]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["ls", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    // git-mode keys in git-mode order: created and updated in Z form from the
    // `+03:00` answer, closed_at from the server; then the cloud keys, with
    // `url` built from the base and the task's own full id, never the server's
    // `url` field.
    let expected = concat!(
        r#"[{"id":"14","priority":2,"status":"todo","title":"Fix login","type":"bug","#,
        r#""tags":["ui"],"assignee":null,"links":["bug/1"],"related":["7"],"#,
        r#""created":"2026-11-23T17:23:33Z","updated":"2026-11-24T01:02:03Z","#,
        r#""closed_at":null,"attachments":1,"comments":2,"dir":"2.14.fix-login","#,
        r#""due":"2026-12-01","estimate_minutes":90,"url":"URL/tasks/LGT-14"},"#,
        r#"{"id":"15","priority":3,"status":"done","title":"Ship sync","type":"feature","#,
        r#""tags":[],"assignee":"claude","links":[],"related":[],"#,
        r#""created":"2026-11-24T00:00:00Z","updated":"2026-11-24T00:00:00Z","#,
        r#""closed_at":"2026-11-24T22:00:00Z","attachments":0,"comments":0,"#,
        r#""dir":"done/3.15.ship-sync","due":null,"estimate_minutes":null,"#,
        r#""url":"URL/tasks/LGT-15"}]"#,
        "\n"
    )
    .replace("URL", &stub.url());
    assert_eq!(stdout(&out), expected);
    assert_eq!(stderr(&out), "");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_ls_long_json_puts_the_cloud_keys_after_the_body() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "POST",
        "/api/tasks/list",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: concat!(
                r#"{"items":["#,
                r#"{"local_id":"14","project_key":"LGT","title":"Fix login","status":"todo","#,
                r#""priority":2,"type":"bug","assignee":null,"tags":["ui"],"#,
                r#""links":[],"related":[],"#,
                r#""created_at":"2026-11-23T20:23:33Z","updated_at":"2026-11-23T20:23:33Z","#,
                r#""closed_at":null,"comment_count":0,"attachment_count":0,"#,
                r#""dir":"2.14.fix-login","body_md":"line"}"#,
                r#"]}"#
            )
            .into(),
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["ls", "-l", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    // With `-l` the body follows `dir`, and the cloud keys follow the body, as
    // on every other task object.
    let expected = concat!(
        r#"[{"id":"14","priority":2,"status":"todo","title":"Fix login","type":"bug","#,
        r#""tags":["ui"],"assignee":null,"links":[],"related":[],"#,
        r#""created":"2026-11-23T20:23:33Z","updated":"2026-11-23T20:23:33Z","#,
        r#""closed_at":null,"attachments":0,"comments":0,"dir":"2.14.fix-login","#,
        r#""body":"line","due":null,"estimate_minutes":null,"#,
        r#""url":"URL/tasks/LGT-14"}]"#,
        "\n"
    )
    .replace("URL", &stub.url());
    assert_eq!(stdout(&out), expected);
    assert_eq!(stderr(&out), "");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_ls_unknown_status_is_the_servers_error() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "POST",
        "/api/tasks/list",
        Reply::Json {
            status: 422,
            headers: vec![],
            body: concat!(
                r#"{"code":"tasks.invalid_status","#,
                r#""params":{"status":"nowhere","allowed":["todo","doing"]},"#,
                r#""errors":[],"detail":"why","request_id":"r-1"}"#
            )
            .into(),
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["ls", "-s", "nowhere"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: unknown status \"nowhere\"; allowed: todo, doing\n"
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

/// A read is a `POST` with the filters in its body and nothing a write needs:
/// no actor check, no warning and no key, whatever `YMAN_ACTOR` says.
#[test]
fn cloud_ls_without_flags_sends_the_project_only() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![tasks_answer(r#"{"items":[]}"#.into())]);

    let out = fx
        .cloud(&plain, &stub)
        .env("YMAN_ACTOR", "nobody")
        .arg("ls")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].body, br#"{"project":"LGT"}"#.to_vec());
    assert_client_version(&seen[0]);
    assert!(
        !seen[0]
            .headers
            .iter()
            .any(|(name, _)| name == "idempotency-key"),
        "{seen:?}"
    );
}

#[test]
fn cloud_ls_is_retried_after_a_lost_answer() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        Exchange::new("POST", "/api/tasks/list", Reply::Close),
        tasks_answer(r#"{"items":[]}"#.into()),
    ]);

    let out = fx.cloud(&plain, &stub).arg("ls").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].body, seen[1].body);
}

/// An answer that still has the old list key is not an empty list.
#[test]
fn cloud_read_answer_with_the_old_key_is_unexpected() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let cases: [(&[&str], &str, &str, &str); 4] = [
        (&["ls"], "POST", "/api/tasks/list", r#"{"tasks":[]}"#),
        (
            &["show", "1", "2"],
            "GET",
            "/api/tasks/get-many?task=1&task=2&project=LGT",
            r#"{"tasks":[],"missing":[]}"#,
        ),
        (
            &["log", "1"],
            "GET",
            "/api/tasks/log?task=1&project=LGT&limit=20",
            r#"{"entries":[]}"#,
        ),
        (
            &["log"],
            "GET",
            "/api/sync/events?project=LGT&limit=20",
            r#"{"events":[],"next":null}"#,
        ),
    ];
    for (args, method, path, body) in cases {
        let stub = Stub::start(vec![Exchange::new(method, path, ok_json(body.into()))]);
        let out = fx.cloud(&plain, &stub).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{args:?}");
        assert_eq!(
            stderr(&out),
            format!(
                "error: unexpected answer from {}; the server may be newer than this yman\n",
                stub.url()
            ),
            "{args:?}"
        );
    }
}

/// An id is one query value, whatever it holds, and the message names it as
/// it was given.
#[test]
fn cloud_show_encodes_the_id() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let id = "a/b&c%d é";
    let sent = "task=a%2Fb%26c%25d%20%C3%A9&project=LGT";
    let cases = [
        ("show", format!("/api/tasks/get?{sent}")),
        ("plan", format!("/api/tasks/plan?{sent}")),
        ("log", format!("/api/tasks/log?{sent}&limit=20")),
    ];
    for (command, path) in cases {
        let stub = Stub::start(vec![Exchange::new("GET", &path, read_not_found(id))]);
        let out = fx
            .cloud(&plain, &stub)
            .args([command, id])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(4), "{command}: {}", stderr(&out));
        assert_eq!(stderr(&out), format!("error: task {id} not found\n"));
        assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
    }
}

#[test]
fn cloud_plan_prints_steps_and_waits_on() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let body = format!(
        r#"{{"task":{},"counts":[{{"status":"todo","tasks":1}},{{"status":"blocked","tasks":1}},{{"status":"done","tasks":1}}],"steps":[{},{}]}}"#,
        server_row(
            "9",
            "LGT",
            "Ship sync v2",
            "doing",
            1,
            "feature",
            "3.9.ship-sync-v2"
        ),
        with_extra(
            server_row(
                "7",
                "LGT",
                "Drop old ref",
                "blocked",
                2,
                "bug",
                "2.7.drop-old-ref"
            ),
            r#","waits_on":["7"]"#,
        ),
        with_extra(
            server_row("3", "OPS", "Deploy", "todo", 3, "chore", "2.3.deploy"),
            r#","waits_on":[]"#,
        ),
    );
    let stub = Stub::start(vec![plan_exchange(
        "/api/tasks/plan?task=9&project=LGT",
        body,
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["plan", "9"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    // total is the sum of counts (3), not the number of rows (2); steps of
    // another project print as `OPS-3`.
    assert_eq!(
        stdout(&out),
        "9  Ship sync v2\n\
         status: doing   steps: 3   todo 1, blocked 1, done 1\n\
         2  7      blocked  Drop old ref  waits on 7\n\
         3  OPS-3  todo     Deploy\n"
    );
    assert_eq!(stderr(&out), "");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_plan_json_sends_all_limit_long() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let body = format!(
        r#"{{"task":{},"counts":[{{"status":"todo","tasks":1}},{{"status":"blocked","tasks":1}}],"steps":[{}]}}"#,
        server_row(
            "9",
            "LGT",
            "Ship sync v2",
            "doing",
            1,
            "feature",
            "3.9.ship-sync-v2"
        ),
        with_extra(
            server_row(
                "7",
                "LGT",
                "Drop old ref",
                "blocked",
                2,
                "bug",
                "2.7.drop-old-ref"
            ),
            r#","waits_on":["7"],"body_md":"body\n""#,
        ),
    );
    let stub = Stub::start(vec![plan_exchange(
        "/api/tasks/plan?task=9&project=LGT&all=true&limit=5&long=true",
        body,
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["plan", "9", "--json", "-a", "-n", "5", "-l"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    // The step ends with the cloud keys after `dir`/`body`; the head carries
    // none.
    let expected = concat!(
        r#"{"id":"9","priority":1,"status":"doing","title":"Ship sync v2","#,
        r#""counts":{"todo":1,"blocked":1},"#,
        r#""steps":[{"id":"7","priority":2,"status":"blocked","title":"Drop old ref","#,
        r#""type":"bug","tags":[],"assignee":null,"waits_on":["7"],"#,
        r#""dir":"2.7.drop-old-ref","body":"body","due":null,"estimate_minutes":null,"#,
        r#""url":"URL/tasks/LGT-7"}]}"#,
        "\n"
    )
    .replace("URL", &stub.url());
    assert_eq!(stdout(&out), expected);
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
}

#[test]
fn cloud_plan_moved_head_prints_the_note() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let body = format!(
        r#"{{"task":{},"counts":[],"steps":[]}}"#,
        server_row(
            "4",
            "OPS",
            "Deployed elsewhere",
            "doing",
            1,
            "feature",
            "3.4.deployed-elsewhere",
        ),
    );
    let stub = Stub::start(vec![plan_exchange(
        "/api/tasks/plan?task=9&project=LGT",
        body,
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["plan", "9"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "note: 9 moved to OPS-4\n");
    assert!(stdout(&out).starts_with("OPS-4  "), "{}", stdout(&out));
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_plan_unknown_id_exits_4() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/tasks/plan?task=9&project=LGT",
        read_not_found("9"),
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["plan", "9"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: task 9 not found\n");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

/// One task detail (api §16.2): [`server_row`] plus the detail-only keys,
/// with no comments or attachments. A scenario that needs them replaces the
/// empty value, so no key is written twice.
fn detail_json(row: String) -> String {
    with_extra(
        row,
        r#","assignee_id":null,"assignee_raw":null,"body_md":"","comments":[],"comment_total":0,"attachments":[],"related_by":[]"#,
    )
}

fn actors_answer() -> Exchange {
    Exchange::new(
        "GET",
        "/api/actors/list?disabled=true",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: concat!(
                r#"{"items":[{"id":"a1","handle":"claude","kind":"agent","#,
                r#""display_name":"Claude","created_at":"2026-11-20T00:00:00Z","disabled_at":null},"#,
                r#"{"id":"c1","handle":"bronnikov","kind":"human","#,
                r#""display_name":"Bronnikov","created_at":"2026-11-20T00:00:00Z","disabled_at":null}]}"#
            )
            .into(),
        },
    )
}

#[test]
fn cloud_show_prints_the_git_text_block() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let row = server_row(
        "14",
        "LGT",
        "Fix login",
        "done",
        2,
        "bug",
        "done/2.14.fix-login",
    )
    .replace(r#""tags":[]"#, r#""tags":["ui"]"#)
    .replace(r#""links":[]"#, r#""links":["bug/1"]"#)
    .replace(r#""related":[]"#, r#""related":["7"]"#)
    .replace(r#""attachment_count":0"#, r#""attachment_count":1"#)
    .replace(
        r#""closed_at":null"#,
        r#""closed_at":"2026-11-25T00:00:00Z""#,
    );
    let comment = concat!(
        r#"{"author_id":"c1","author_raw":null,"body_md":"one line","#,
        r#""created_at":"2026-11-24T10:00:00Z"}"#
    );
    let attachment = concat!(
        r#"{"name":"shot.png","added_at":"2026-11-24T09:00:00Z","#,
        r#""added_by":"a1","added_by_raw":null}"#
    );
    let body = detail_json(row)
        .replace(r#""assignee_id":null"#, r#""assignee_id":"a1""#)
        .replace(r#""body_md":"""#, r#""body_md":"Body line""#)
        .replace(r#""comments":[]"#, &format!(r#""comments":[{comment}]"#))
        .replace(r#""comment_total":0"#, r#""comment_total":3"#)
        .replace(
            r#""attachments":[]"#,
            &format!(r#""attachments":[{attachment}]"#),
        )
        .replace(r#""related_by":[]"#, r#""related_by":["9"]"#);
    let stub = Stub::start(vec![
        Exchange::new(
            "GET",
            "/api/tasks/get?task=14&project=LGT&comments_last=1",
            Reply::Json {
                status: 200,
                headers: vec![],
                body,
            },
        ),
        actors_answer(),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["show", "14", "-n", "1"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "14  Fix login\n\
         priority: 2   status: done   type: bug   assignee: claude   tags: ui\n\
         created: 2026-11-23T20:23:33Z   updated: 2026-11-23T20:23:33Z   closed: 2026-11-25T00:00:00Z\n\
         links:    bug/1\n\
         related:  7\n\
         related by: 9\n\
         folder:   done/2.14.fix-login\n\
         \n\
         Body line\n\
         \n\
         attachments:\n\
         \x20 shot.png   (added 2026-11-24T09:00:00Z by claude)\n\
         \n\
         discussion (last 1 of 3):\n\
         \x20 2026-11-24T10:00:00Z — bronnikov\n\
         \x20   one line\n"
    );
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(
        seen[0].path_and_query,
        "/api/tasks/get?task=14&project=LGT&comments_last=1"
    );
    assert_eq!(seen[1].path_and_query, "/api/actors/list?disabled=true");
}

#[test]
fn cloud_show_several_ids_stop_at_the_first_missing() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let attachment = r#"[{"name":"f.png","added_at":"2026-11-24T09:00:00Z","added_by":null,"added_by_raw":"bob"}]"#;
    let task14 = detail_json(server_row(
        "14",
        "LGT",
        "Fix login",
        "todo",
        2,
        "bug",
        "2.14.fix-login",
    ))
    .replace(r#""assignee_raw":null"#, r#""assignee_raw":"old-name""#)
    .replace(
        r#""attachments":[]"#,
        &format!(r#""attachments":{attachment}"#),
    );
    let task4 = detail_json(server_row(
        "4",
        "OPS",
        "Deploy",
        "doing",
        1,
        "chore",
        "3.4.deploy",
    ))
    .replace(
        r#""attachments":[]"#,
        &format!(r#""attachments":{attachment}"#),
    );
    let task21 = detail_json(server_row(
        "21",
        "LGT",
        "Last",
        "todo",
        3,
        "feature",
        "2.21.last",
    ));
    let body = format!(r#"{{"items":[{task14},{task4},{task21}],"missing":["20"]}}"#);
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/tasks/get-many?task=14&task=9&task=20&task=21&project=LGT",
        Reply::Json {
            status: 200,
            headers: vec![],
            body,
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["show", "14", "9", "14", "20", "21", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let objects = json.as_array().expect("an array");
    assert_eq!(objects.len(), 2, "{}", stdout(&out));
    assert_eq!(objects[0]["id"], "14");
    assert_eq!(objects[0]["assignee"], "old-name");
    assert_eq!(objects[1]["id"], "OPS-4");
    assert_eq!(objects[1]["assignee"], serde_json::Value::Null);
    for object in objects {
        assert_eq!(object["decisions"], 0);
        let attachments = object["attachments"].as_array().unwrap();
        assert_eq!(attachments.len(), 1, "{object}");
        assert_eq!(attachments[0]["missing"], false);
        assert_eq!(attachments[0]["by"], "bob");
    }
    assert_eq!(
        stderr(&out),
        "note: 9 moved to OPS-4\nerror: task 20 not found\n"
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        seen[0].path_and_query,
        "/api/tasks/get-many?task=14&task=9&task=20&task=21&project=LGT"
    );
}

#[test]
fn cloud_show_one_found_of_two_still_prints_an_array() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let task14 = detail_json(server_row(
        "14",
        "LGT",
        "Fix login",
        "todo",
        2,
        "bug",
        "2.14.fix-login",
    ));
    let body = format!(r#"{{"items":[{task14}],"missing":["20"]}}"#);
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/tasks/get-many?task=14&task=20&project=LGT",
        Reply::Json {
            status: 200,
            headers: vec![],
            body,
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["show", "14", "20", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let objects = json.as_array().expect("an array");
    assert_eq!(objects.len(), 1, "{}", stdout(&out));
    assert_eq!(objects[0]["id"], "14");
    assert_eq!(stderr(&out), "error: task 20 not found\n");
}

#[test]
fn cloud_show_counts_decisions() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let task = |id: &str, total: usize| {
        let row = server_row(
            id,
            "LGT",
            "Fix login",
            "todo",
            2,
            "bug",
            &format!("2.{id}.fix-login"),
        );
        with_extra(detail_json(row), &format!(r#","decision_total":{total}"#))
    };
    let one = |id: &str, total: usize| {
        Exchange::new(
            "GET",
            &format!("/api/tasks/get?task={id}&project=LGT"),
            detail_reply(task(id, total)),
        )
    };
    let many = || {
        Exchange::new(
            "GET",
            "/api/tasks/get-many?task=1&task=2&project=LGT",
            ok_json(format!(
                r#"{{"items":[{},{}],"missing":[]}}"#,
                task("1", 2),
                task("2", 0)
            )),
        )
    };
    let stub = Stub::start(vec![
        one("1", 2),
        one("1", 2),
        one("2", 0),
        one("2", 0),
        many(),
        many(),
    ]);
    let show = |args: &[&str]| {
        let out = fx
            .cloud(&plain, &stub)
            .arg("show")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
        stdout(&out)
    };
    let json = |args: &[&str]| -> serde_json::Value { serde_json::from_str(&show(args)).unwrap() };

    let text = show(&["1"]);
    assert!(text.contains("\ndecisions: 2\nfolder: "), "{text}");
    assert_eq!(json(&["1", "--json"])["decisions"], 2);
    let text = show(&["2"]);
    assert!(text.contains("\nfolder: "), "{text}");
    assert!(!text.contains("decisions:"), "{text}");
    assert_eq!(json(&["2", "--json"])["decisions"], 0);
    let text = show(&["1", "2"]);
    assert_eq!(text.matches("decisions:").count(), 1, "{text}");
    assert!(
        text.contains("\ndecisions: 2\nfolder:   2.1.fix-login\n"),
        "{text}"
    );
    let both = json(&["1", "2", "--json"]);
    assert_eq!(both[0]["decisions"], 2);
    assert_eq!(both[1]["decisions"], 0);
    assert_eq!(stub.seen().len(), 6, "{:?}", stub.seen());
}

#[test]
fn cloud_show_json_ends_with_the_cloud_keys() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let detail = detail_json(server_row(
        "4",
        "OPS",
        "Deploy",
        "doing",
        1,
        "chore",
        "3.4.deploy",
    ))
    .replace(
        r#""dir":"3.4.deploy""#,
        r#""dir":"3.4.deploy","due":"2026-12-01","estimate_minutes":30"#,
    );
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/tasks/get?task=9&project=LGT",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: detail,
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["show", "9", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let tail = format!(
        r#""decisions":0,"due":"2026-12-01","estimate_minutes":30,"url":"{}/tasks/OPS-4"}}"#,
        stub.url()
    );
    assert!(
        stdout(&out).ends_with(&format!("{tail}\n")),
        "{}",
        stdout(&out)
    );
    assert_eq!(stderr(&out), "note: 9 moved to OPS-4\n");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_show_pairs_ids_by_id_not_position() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let task14 = detail_json(server_row(
        "14",
        "LGT",
        "Fix login",
        "todo",
        2,
        "bug",
        "2.14.fix-login",
    ));
    let task4 = detail_json(server_row(
        "4",
        "OPS",
        "Deploy",
        "doing",
        1,
        "chore",
        "3.4.deploy",
    ));
    let body = format!(r#"{{"items":[{task14},{task4}],"missing":[]}}"#);
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/tasks/get-many?task=LGT-14&task=14&task=9&project=LGT",
        Reply::Json {
            status: 200,
            headers: vec![],
            body,
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["show", "LGT-14", "14", "9", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let objects = json.as_array().expect("an array");
    assert_eq!(objects.len(), 2, "{}", stdout(&out));
    assert_eq!(objects[0]["id"], "14");
    assert_eq!(objects[1]["id"], "OPS-4");
    assert_eq!(stderr(&out), "note: 9 moved to OPS-4\n");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        seen[0].path_and_query,
        "/api/tasks/get-many?task=LGT-14&task=14&task=9&project=LGT"
    );
}

#[test]
fn cloud_show_sends_101_ids_in_two_requests() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let answer = |from: usize, to: usize| {
        let tasks: Vec<String> = (from..=to)
            .map(|n| {
                let id = n.to_string();
                detail_json(server_row(
                    &id,
                    "LGT",
                    &format!("Task {id}"),
                    "todo",
                    3,
                    "feature",
                    &format!("3.{id}.task-{id}"),
                ))
            })
            .collect();
        format!(r#"{{"items":[{}],"missing":[]}}"#, tasks.join(","))
    };
    let path = |from: usize, to: usize| {
        let ids: String = (from..=to).map(|n| format!("task={n}&")).collect();
        format!("/api/tasks/get-many?{ids}project=LGT")
    };
    let stub = Stub::start(vec![
        Exchange::new(
            "GET",
            &path(1, 100),
            Reply::Json {
                status: 200,
                headers: vec![],
                body: answer(1, 100),
            },
        ),
        Exchange::new(
            "GET",
            &path(101, 101),
            Reply::Json {
                status: 200,
                headers: vec![],
                body: answer(101, 101),
            },
        ),
    ]);

    let args: Vec<String> = std::iter::once("show".to_string())
        .chain((1..=101).map(|n| n.to_string()))
        .collect();
    let out = fx.cloud(&plain, &stub).args(&args).output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let blocks = stdout(&out)
        .lines()
        .filter(|line| {
            line.split_once("  ")
                .is_some_and(|(id, _)| id.parse::<usize>().is_ok())
        })
        .count();
    assert_eq!(blocks, 101);
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].path_and_query, path(1, 100));
    assert_eq!(seen[1].path_and_query, path(101, 101));
}

#[test]
fn cloud_show_unknown_single_id_exits_4() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/tasks/get?task=99&project=LGT",
        read_not_found("99"),
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["show", "99"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: task 99 not found\n");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_show_a_reported_missing_survives_a_short_task_list() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let task14 = detail_json(server_row(
        "14",
        "LGT",
        "Fix login",
        "todo",
        2,
        "bug",
        "2.14.fix-login",
    ));
    let body = format!(r#"{{"items":[{task14}],"missing":["20"]}}"#);
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/tasks/get-many?task=14&task=LGT-14&task=20&project=LGT",
        Reply::Json {
            status: 200,
            headers: vec![],
            body,
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["show", "14", "LGT-14", "20", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let objects = json.as_array().expect("an array");
    assert_eq!(objects.len(), 1, "{}", stdout(&out));
    assert_eq!(objects[0]["id"], "14");
    assert_eq!(stderr(&out), "error: task 20 not found\n");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        seen[0].path_and_query,
        "/api/tasks/get-many?task=14&task=LGT-14&task=20&project=LGT"
    );
}

#[test]
fn cloud_show_an_empty_id_is_not_sent() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let task5 = detail_json(server_row(
        "5", "LGT", "Five", "todo", 3, "feature", "3.5.five",
    ));
    let body = format!(r#"{{"items":[{task5}],"missing":[]}}"#);
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/tasks/get-many?task=5&project=LGT",
        Reply::Json {
            status: 200,
            headers: vec![],
            body,
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["show", "5", "", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let objects = json.as_array().expect("an array");
    assert_eq!(objects.len(), 1, "{}", stdout(&out));
    assert_eq!(objects[0]["id"], "5");
    assert_eq!(stderr(&out), "error: task  not found\n");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        seen[0].path_and_query,
        "/api/tasks/get-many?task=5&project=LGT"
    );
}

/// A git-mode `--json` answer with the three cloud keys added to its last
/// task object, `due` and `estimate_minutes` null and `url` built from the
/// stub base.
fn with_cloud_keys(git: &str, url: &str) -> String {
    let trimmed = git.trim_end_matches('\n');
    let at = trimmed.rfind('}').expect("a task object");
    let (head, tail) = trimmed.split_at(at);
    format!("{head},\"due\":null,\"estimate_minutes\":null,\"url\":\"{url}/tasks/LGT-1\"{tail}\n")
}

/// [`with_cloud_keys`] on every object of an `ls --json` array, each keyed by
/// the object's own id.
fn with_cloud_keys_each(git: &str, url: &str) -> String {
    let trimmed = git.trim_end_matches('\n');
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .expect("a JSON array");
    let mut out = String::from("[");
    let mut rest = inner;
    loop {
        let cut = rest.find("},{").map_or(rest.len(), |at| at + 1);
        let obj = &rest[..cut];
        let id = obj
            .split_once("\"id\":\"")
            .and_then(|(_, tail)| tail.split_once('"'))
            .expect("an id")
            .0;
        let at = obj.rfind('}').expect("a task object");
        let (head, tail) = obj.split_at(at);
        out.push_str(head);
        out.push_str(&format!(
            ",\"due\":null,\"estimate_minutes\":null,\"url\":\"{url}/tasks/LGT-{id}\"{tail}"
        ));
        if cut == rest.len() {
            break;
        }
        out.push(',');
        rest = &rest[cut + 1..];
    }
    out.push_str("]\n");
    out
}

/// The same insertion as [`with_cloud_keys`], for `plan --json`: the keys go
/// on the last step object, which ends where `}]}` closes it, and the head
/// object keeps none.
fn with_cloud_keys_on_the_last_plan_step(git: &str, url: &str) -> String {
    let trimmed = git.trim_end_matches('\n');
    let at = trimmed.rfind("}]}").expect("the steps array");
    let (head, tail) = trimmed.split_at(at);
    format!("{head},\"due\":null,\"estimate_minutes\":null,\"url\":\"{url}/tasks/LGT-2\"{tail}\n")
}

#[test]
fn cloud_read_parity_with_git_mode_for_one_task() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args([
            "add",
            "Fix login",
            "-p",
            "2",
            "-t",
            "ui",
            "--type",
            "bug",
            "-m",
            "Body line",
            "-a",
            "claude",
            "--link",
            "bug/1",
        ])
        .assert()
        .success();
    // One step, so `plan` compares too: task 2 relates to task 1.
    fx.yman(&fx.a)
        .args([
            "add",
            "Add login guard",
            "-p",
            "3",
            "-s",
            "doing",
            "--relate",
            "1",
        ])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["done", "1", "-m", "one line"])
        .assert()
        .success();

    // A real run leaves created, updated and closed within the same second,
    // so the timestamps are rewritten apart by at least a minute and
    // committed by hand before the parity run. Both tasks are rewritten:
    // the stub below mirrors these exact values.
    let rewrite = |id: &str, created: &str, updated: &str, closed: Option<&str>| {
        let path = fx.task_dir(&fx.a, id).join("m.yml");
        let text: Vec<String> = fx
            .read(&path)
            .lines()
            .map(|l| {
                if l.starts_with("created:") {
                    format!("created: {created}")
                } else if l.starts_with("updated:") {
                    format!("updated: {updated}")
                } else if l.starts_with("closed:") {
                    closed.map_or_else(|| l.to_string(), |c| format!("closed: {c}"))
                } else {
                    l.to_string()
                }
            })
            .collect();
        fx.write(&path, &(text.join("\n") + "\n"));
    };
    rewrite(
        "1",
        "2026-11-23T20:23:33Z",
        "2026-11-24T01:02:03Z",
        Some("2026-11-25T00:00:00Z"),
    );
    rewrite("2", "2026-11-23T20:23:33Z", "2026-11-23T20:23:33Z", None);
    let ydir = fx.a.join(".yman");
    fx.git(&ydir, &["add", "-A"]);
    fx.git(
        &ydir,
        &["commit", "-q", "--no-verify", "-m", "rewrite times"],
    );

    let git = |args: &[&str]| {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
        out
    };
    let git_ls = git(&["ls", "-a", "--json"]);
    let git_ls_long = git(&["ls", "-a", "-l", "--json"]);
    let git_ls_text = git(&["ls", "-a"]);
    let git_show = git(&["show", "1", "--json"]);
    let git_show_text = git(&["show", "1"]);
    let git_plan = git(&["plan", "1", "--json"]);
    let git_plan_text = git(&["plan", "1"]);

    // The server's answers are built from git mode's own values, so the only
    // difference left between the two outputs is the cloud keys. The task
    // times go back out with a non-zero offset, and so does the comment's
    // time: a time not normalised to UTC differs.
    let shown: serde_json::Value = serde_json::from_str(&stdout(&git_show)).unwrap();
    let text = |key: &str| shown[key].as_str().expect(key).to_string();
    let offset = |hours: i32, ts: &str| {
        chrono::DateTime::parse_from_rfc3339(ts)
            .unwrap()
            .with_timezone(&chrono::FixedOffset::east_opt(hours * 3600).unwrap())
            .to_rfc3339()
    };
    let created = offset(3, &text("created"));
    let updated = offset(3, &text("updated"));
    let closed = offset(2, &text("closed_at"));
    let dir = text("dir");
    let body = serde_json::to_string(&text("body")).unwrap();
    let attachments = shown["attachments"].as_array().unwrap().len();
    let comments = shown["discussion"].as_array().unwrap().len();
    let comment_ts = shown["discussion"][0]["ts"]
        .as_str()
        .expect("a comment")
        .to_string();
    let comment_at = offset(5, &comment_ts);
    let comment = format!(
        r#"{{"author_id":null,"author_raw":"Test A","body_md":"one line","created_at":"{comment_at}"}}"#
    );

    let row = server_row("1", "LGT", "Fix login", "done", 2, "bug", &dir)
        .replace(r#""assignee":null"#, r#""assignee":"claude""#)
        .replace(r#""tags":[]"#, r#""tags":["ui"]"#)
        .replace(r#""links":[]"#, r#""links":["bug/1"]"#)
        .replace(
            r#""created_at":"2026-11-23T20:23:33Z""#,
            &format!(r#""created_at":"{created}""#),
        )
        .replace(
            r#""updated_at":"2026-11-23T20:23:33Z""#,
            &format!(r#""updated_at":"{updated}""#),
        )
        .replace(r#""closed_at":null"#, &format!(r#""closed_at":"{closed}""#))
        .replace(
            r#""comment_count":0"#,
            &format!(r#""comment_count":{comments}"#),
        )
        .replace(
            r#""attachment_count":0"#,
            &format!(r#""attachment_count":{attachments}"#),
        );
    let dir2 = fx.task_rel(&fx.a, "2");
    let row2 = server_row("2", "LGT", "Add login guard", "doing", 3, "feature", &dir2)
        .replace(r#""related":[]"#, r#""related":["1"]"#);
    let ls_body = format!(
        r#"{{"items":[{},{}]}}"#,
        with_extra(row.clone(), &format!(r#","body_md":{body}"#)),
        row2
    );
    let detail = detail_json(row.clone())
        .replace(
            r#""assignee_id":null,"assignee_raw":null"#,
            r#""assignee_id":null,"assignee_raw":"claude""#,
        )
        .replace(r#""body_md":"""#, &format!(r#""body_md":{body}"#))
        .replace(r#""comments":[]"#, &format!(r#""comments":[{comment}]"#))
        .replace(
            r#""comment_total":0"#,
            &format!(r#""comment_total":{comments}"#),
        )
        .replace(r#""related_by":[]"#, r#""related_by":["2"]"#);
    let plan_body = format!(
        r#"{{"task":{row},"counts":[{{"status":"doing","tasks":1}}],"steps":[{}]}}"#,
        with_extra(row2, r#","waits_on":[]"#)
    );
    let answer = |method: &str, path_and_query: &str, body: String| {
        Exchange::new(
            method,
            path_and_query,
            Reply::Json {
                status: 200,
                headers: vec![],
                body,
            },
        )
    };
    let stub = Stub::start(vec![
        answer("POST", "/api/tasks/list", ls_body.clone()),
        answer("POST", "/api/tasks/list", ls_body.clone()),
        answer("POST", "/api/tasks/list", ls_body),
        answer("GET", "/api/tasks/get?task=1&project=LGT", detail.clone()),
        answer("GET", "/api/tasks/get?task=1&project=LGT", detail),
        answer(
            "GET",
            "/api/tasks/plan?task=1&project=LGT",
            plan_body.clone(),
        ),
        answer("GET", "/api/tasks/plan?task=1&project=LGT", plan_body),
    ]);

    let cloud = |args: &[&str]| {
        let out = fx.cloud(&plain, &stub).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{args:?} {}", stderr(&out));
        assert_eq!(stderr(&out), "", "{args:?}");
        out
    };
    let cloud_ls = cloud(&["ls", "-a", "--json"]);
    let cloud_ls_long = cloud(&["ls", "-a", "-l", "--json"]);
    let cloud_ls_text = cloud(&["ls", "-a"]);
    let cloud_show = cloud(&["show", "1", "--json"]);
    let cloud_show_text = cloud(&["show", "1"]);
    let cloud_plan = cloud(&["plan", "1", "--json"]);
    let cloud_plan_text = cloud(&["plan", "1"]);

    assert_eq!(
        stdout(&cloud_ls),
        with_cloud_keys_each(&stdout(&git_ls), &stub.url())
    );
    assert_eq!(
        stdout(&cloud_ls_long),
        with_cloud_keys_each(&stdout(&git_ls_long), &stub.url())
    );
    assert_eq!(stdout(&cloud_ls_text), stdout(&git_ls_text));
    assert_eq!(
        stdout(&cloud_show),
        with_cloud_keys(&stdout(&git_show), &stub.url())
    );
    assert_eq!(stdout(&cloud_show_text), stdout(&git_show_text));
    assert_eq!(
        stdout(&cloud_plan),
        with_cloud_keys_on_the_last_plan_step(&stdout(&git_plan), &stub.url())
    );
    assert_eq!(stdout(&cloud_plan_text), stdout(&git_plan_text));
    assert_eq!(stub.seen().len(), 7, "{:?}", stub.seen());
}

#[test]
fn cloud_show_task_server_error_exits_5() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/tasks/get?task=14&project=LGT",
        Reply::Json {
            status: 503,
            headers: vec![],
            body: "<html><body>Internal Server Error</body></html>".into(),
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["show", "14"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!("error: {} failed (503)\n", stub.url())
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_show_actors_server_error_exits_5() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let task14 = detail_json(server_row(
        "14",
        "LGT",
        "Fix login",
        "todo",
        2,
        "bug",
        "2.14.fix-login",
    ))
    .replace(r#""assignee_id":null"#, r#""assignee_id":"a1""#);
    let stub = Stub::start(vec![
        Exchange::new(
            "GET",
            "/api/tasks/get?task=14&project=LGT",
            Reply::Json {
                status: 200,
                headers: vec![],
                body: task14,
            },
        ),
        Exchange::new(
            "GET",
            "/api/actors/list?disabled=true",
            Reply::Json {
                status: 503,
                headers: vec![],
                body: "<html><body>Internal Server Error</body></html>".into(),
            },
        ),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["show", "14"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!("error: {} failed (503)\n", stub.url())
    );
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

#[test]
fn a_sync_that_pushed_pokes_the_mirror_once() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let stub = Stub::start(vec![Exchange::new(
        "POST",
        "/api/mirror/poke/k",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: "{}".into(),
        },
    )]);
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(
        &fx.a,
        &format!(
            "{text}\n[mirror]\npoke_url = \"{}/api/mirror/poke/k\"\n",
            stub.url()
        ),
    );

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert!(
        stdout(&out).starts_with("synced  pulled "),
        "{}",
        stdout(&out)
    );

    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/mirror/poke/k");
    assert!(seen[0].body.is_empty(), "{seen:?}");
    assert_client_version(&seen[0]);
    assert!(
        !seen[0]
            .headers
            .iter()
            .any(|(name, _)| name == "authorization"),
        "{seen:?}"
    );
}

#[test]
fn a_sync_that_pushed_nothing_does_not_poke() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let stub = Stub::start(vec![Exchange::new(
        "POST",
        "/api/mirror/poke/k",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: "{}".into(),
        },
    )]);
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(
        &fx.a,
        &format!(
            "{text}\n[mirror]\npoke_url = \"{}/api/mirror/poke/k\"\n",
            stub.url()
        ),
    );

    let first = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    let second = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(second.status.code(), Some(0), "{}", stderr(&second));
    assert_eq!(stderr(&second), "");
    // The one scripted exchange is consumed by the first sync. A second
    // request would be answered 599 and recorded, so this counts pokes.
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn sync_no_push_does_not_poke() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    // A commit to push exists: `set_config` commits the new key.
    let stub = Stub::start(vec![]);
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(
        &fx.a,
        &format!(
            "{text}\n[mirror]\npoke_url = \"{}/api/mirror/poke/k\"\n",
            stub.url()
        ),
    );

    let out = fx.yman(&fx.a).args(["sync", "--no-push"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[test]
fn a_poke_answered_500_warns_and_sync_exits_0() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let stub = Stub::start(vec![Exchange::new(
        "POST",
        "/api/mirror/poke/k",
        Reply::Bytes {
            status: 500,
            headers: vec![],
            body: vec![],
        },
    )]);
    let url = format!("{}/api/mirror/poke/k", stub.url());
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(&fx.a, &format!("{text}\n[mirror]\npoke_url = \"{url}\"\n"));

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stdout(&out).starts_with("synced  pulled "),
        "{}",
        stdout(&out)
    );
    assert_eq!(
        stderr(&out),
        format!("warning: cannot poke {url}: unexpected status 500\n")
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn a_poke_answered_202_warns() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let stub = Stub::start(vec![Exchange::new(
        "POST",
        "/api/mirror/poke/k",
        Reply::Bytes {
            status: 202,
            headers: vec![],
            body: vec![],
        },
    )]);
    let url = format!("{}/api/mirror/poke/k", stub.url());
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(&fx.a, &format!("{text}\n[mirror]\npoke_url = \"{url}\"\n"));

    // Only 200 is success: any other 2xx is a wrong URL or an intermediary.
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stdout(&out).starts_with("synced  pulled "),
        "{}",
        stdout(&out)
    );
    assert_eq!(
        stderr(&out),
        format!("warning: cannot poke {url}: unexpected status 202\n")
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn a_failed_poke_warns_and_sync_still_exits_0() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let url = format!("{}/api/mirror/poke/k", common::stub::refused_url());
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(&fx.a, &format!("{text}\n[mirror]\npoke_url = \"{url}\"\n"));

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stdout(&out).starts_with("synced  pulled "),
        "{}",
        stdout(&out)
    );
    let err = stderr(&out);
    assert!(
        err.starts_with(&format!("warning: cannot poke {url}: ")),
        "{err:?}"
    );
    assert!(err.ends_with('\n'), "{err:?}");
    assert_eq!(err.lines().count(), 1, "{err:?}");
}

fn tags_answer(body: &str) -> Exchange {
    Exchange::new(
        "GET",
        "/api/projects/tags/list?project=LGT",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: format!(r#"{{"items":{body}}}"#),
        },
    )
}

fn state_answer(body: &str) -> Exchange {
    Exchange::new(
        "GET",
        "/api/projects/state/get?project=LGT",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: body.to_string(),
        },
    )
}

#[test]
fn cloud_tags_prints_the_git_table() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![tags_answer(
        r#"[{"tag":"auth","tasks":1},{"tag":"ui","tasks":3}]"#,
    )]);

    let out = fx.cloud(&plain, &stub).arg("tags").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    // No header: stdout is a pipe. The server's order is kept.
    assert_eq!(stdout(&out), "auth  1\nui    3\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        seen[0].path_and_query,
        "/api/projects/tags/list?project=LGT"
    );
}

#[test]
fn cloud_tags_json_prints_the_array() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![tags_answer(
        r#"[{"tag":"auth","tasks":1},{"tag":"ui","tasks":3}]"#,
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["tags", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "[{\"tag\":\"auth\",\"tasks\":1},{\"tag\":\"ui\",\"tasks\":3}]\n"
    );
    assert_eq!(stderr(&out), "");
}

#[test]
fn cloud_tags_empty_json_is_an_empty_array() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![tags_answer("[]"), tags_answer("[]")]);

    let json = fx
        .cloud(&plain, &stub)
        .args(["tags", "--json"])
        .output()
        .unwrap();
    let table = fx.cloud(&plain, &stub).arg("tags").output().unwrap();

    assert_eq!(json.status.code(), Some(0), "{}", stderr(&json));
    assert_eq!(stdout(&json), "[]\n");
    assert_eq!(table.status.code(), Some(0), "{}", stderr(&table));
    assert_eq!(stdout(&table), "");
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

#[test]
fn cloud_state_prints_the_text_verbatim() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        state_answer(
            r##"{"state_md":"# Now\nshipping\n","state_updated_at":"2026-12-21T10:00:00Z","state_updated_by":null}"##,
        ),
        state_answer(
            r##"{"state_md":"# Now\nshipping","state_updated_at":"2026-12-21T10:00:00Z","state_updated_by":null}"##,
        ),
    ]);

    let with_newline = fx.cloud(&plain, &stub).arg("state").output().unwrap();
    let without_newline = fx.cloud(&plain, &stub).arg("state").output().unwrap();

    assert_eq!(
        with_newline.status.code(),
        Some(0),
        "{}",
        stderr(&with_newline)
    );
    assert_eq!(stdout(&with_newline), "# Now\nshipping\n");
    assert_eq!(stderr(&with_newline), "");
    // The file `state set` writes always ends in one newline; the server's
    // text may not, so cloud mode adds exactly one.
    assert_eq!(
        without_newline.status.code(),
        Some(0),
        "{}",
        stderr(&without_newline)
    );
    assert_eq!(stdout(&without_newline), "# Now\nshipping\n");
    assert_eq!(stderr(&without_newline), "");
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

#[test]
fn cloud_state_empty_prints_the_git_note() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![state_answer(
        r#"{"state_md":"","state_updated_at":null,"state_updated_by":null}"#,
    )]);

    let out = fx.cloud(&plain, &stub).arg("state").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "note: no project state yet; write one with yman state set -m <text>\n"
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_tags_server_error_exits_5() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/projects/tags/list?project=LGT",
        Reply::Json {
            status: 503,
            headers: vec![],
            body: "<html><body>Internal Server Error</body></html>".into(),
        },
    )]);

    let out = fx.cloud(&plain, &stub).arg("tags").output().unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!("error: {} failed (503)\n", stub.url())
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_state_server_error_exits_5() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/projects/state/get?project=LGT",
        Reply::Json {
            status: 503,
            headers: vec![],
            body: "<html><body>Internal Server Error</body></html>".into(),
        },
    )]);

    let out = fx.cloud(&plain, &stub).arg("state").output().unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!("error: {} failed (503)\n", stub.url())
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

/// One no-op row: argv, exit code, and the stdout and stderr it prints, each
/// built from the stub URL where the line carries it.
type NoOp = (
    &'static [&'static str],
    i32,
    fn(&str) -> String,
    fn(&str) -> String,
);

#[test]
fn cloud_no_ops_send_no_request() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let rows: &[NoOp] = &[
        (
            &["sync"],
            0,
            |url| format!("synced  pulled 0, pushed 0, renumbered 0   cloud {url} LGT\n"),
            |_| String::new(),
        ),
        (
            &["sync", "--no-push"],
            0,
            |url| format!("synced  pulled 0, pushed 0, renumbered 0   cloud {url} LGT\n"),
            |_| String::new(),
        ),
        (
            &["sync", "--continue"],
            1,
            |_| String::new(),
            |_| "error: no merge in progress\n".to_string(),
        ),
        (
            &["sync", "--abort"],
            1,
            |_| String::new(),
            |_| "error: no merge in progress\n".to_string(),
        ),
        (
            &["refresh"],
            0,
            |_| String::new(),
            |_| "note: cloud mode, nothing to refresh\n".to_string(),
        ),
        (
            &["refresh", "--quiet"],
            0,
            |_| String::new(),
            |_| String::new(),
        ),
        (
            &["hooks", "status"],
            0,
            |_| "hooks: not used (cloud mode)\n".to_string(),
            |_| String::new(),
        ),
        (
            &["hooks", "install"],
            1,
            |_| String::new(),
            |_| "error: hooks are not used in cloud mode\n".to_string(),
        ),
        (
            &["hooks", "remove"],
            1,
            |_| String::new(),
            |_| "error: hooks are not used in cloud mode\n".to_string(),
        ),
        (
            &["git", "status"],
            1,
            |_| String::new(),
            |_| "error: no task history in git in cloud mode\n".to_string(),
        ),
        (
            &["path", "14"],
            1,
            |_| String::new(),
            |url| {
                format!("error: no task folder in cloud mode (LGT-14 is at {url}/tasks/LGT-14)\n")
            },
        ),
        (
            &["path", "OPS-3"],
            1,
            |_| String::new(),
            |url| format!("error: no task folder in cloud mode (OPS-3 is at {url}/tasks/OPS-3)\n"),
        ),
        (
            &["claim", "1", "-a", "ann"],
            1,
            |_| String::new(),
            |_| {
                "error: claim takes no -a in cloud mode, the task goes to the token's actor; run: yman claim 1\n".to_string()
            },
        ),
        (
            &["claim", "1", "-a", ""],
            1,
            |_| String::new(),
            |_| {
                "error: claim takes no -a in cloud mode, the task goes to the token's actor; run: yman claim 1\n".to_string()
            },
        ),
        (
            &["claim", "1", "--assignee", "-"],
            1,
            |_| String::new(),
            |_| {
                "error: claim takes no -a in cloud mode, the task goes to the token's actor; run: yman claim 1\n".to_string()
            },
        ),
        (
            &["claim", "1", "-a", "ann", "-m", " "],
            1,
            |_| String::new(),
            |_| {
                "error: claim takes no -a in cloud mode, the task goes to the token's actor; run: yman claim 1\n".to_string()
            },
        ),
        (
            &["claim", ""],
            4,
            |_| String::new(),
            |_| "error: task  not found\n".to_string(),
        ),
        (
            &["claim", "1", "-m", " "],
            1,
            |_| String::new(),
            |_| "error: empty comment\n".to_string(),
        ),
    ];

    for (argv, code, want_stdout, want_stderr) in rows {
        let stub = Stub::start(vec![]);
        let out = fx.cloud(&plain, &stub).args(*argv).output().unwrap();
        assert_eq!(out.status.code(), Some(*code), "{argv:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), want_stdout(&stub.url()), "{argv:?}");
        assert_eq!(stderr(&out), want_stderr(&stub.url()), "{argv:?}");
        assert!(stub.seen().is_empty(), "{argv:?}: {:?}", stub.seen());
    }
}

/// One `POST /api/tasks/create` with `reply`.
fn post_add(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/tasks/create", reply)
}

/// One `POST /api/tasks/create-from-sections` with `reply`.
fn post_add_sections(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/tasks/create-from-sections", reply)
}

/// A refusal in the error object of `/api`.
fn problem(status: u16, code: &str, params: &str) -> Reply {
    Reply::Json {
        status,
        headers: vec![],
        body: problem_body(code, params),
    }
}

fn problem_body(code: &str, params: &str) -> String {
    format!(
        r#"{{"code":"{code}","params":{params},"errors":[],"detail":"why","request_id":"r-1"}}"#
    )
}

/// The `422` of one refused field.
fn invalid(field: &str, reason: &str) -> Reply {
    Reply::Json {
        status: 422,
        headers: vec![],
        body: format!(
            r#"{{"code":"request.validation_failed","params":{{}},"errors":[{{"field":"{field}","code":"{reason}","params":{{}}}}],"detail":"why","request_id":"r-1"}}"#
        ),
    }
}

/// The lines of a `5xx` refusal: the server's text is never shown.
fn failed_line(url: &str, status: u16) -> String {
    format!("error: {url} failed ({status})\n  request_id: r-1\n")
}

/// A `200 {task, notes}` answer carrying one created task. The fixture leaves
/// out the `project_key` of the server's write row, so the id is the target
/// project's.
fn created(local_id: &str, dir: &str) -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body: format!(r#"{{"task":{{"local_id":"{local_id}","dir":"{dir}"}}}}"#),
    }
}

/// The server's write row (`TaskOut`): every list-row field of
/// `server/src/model/task.rs` in order, plus `dir`. The fixture leaves out the
/// row's `project_key`.
const SERVER_ROW: &str = concat!(
    r#"{"id":"0190f0a0-0000-7000-8000-000000000015","#,
    r#""project_id":"0190f0a0-0000-7000-8000-000000000001","#,
    r#""local_id":"15","title":"Fix login","status":"todo","category":"todo","#,
    r#""priority":2,"assignee_id":null,"created_by":null,"assignee_raw":null,"#,
    r#""due":null,"type":"bug","tags":["ui"],"links":[],"#,
    r#""created_at":"2026-12-21T10:00:00Z","updated_at":"2026-12-21T10:00:00Z","#,
    r#""closed_at":null,"comment_count":0,"attachment_count":0,"rev":1,"#,
    r#""pending":false,"parent_id":null,"blocked_by":[],"estimate_minutes":null,"#,
    r#""steps_total":0,"steps_closed":0,"dir":"todo/2.15.fix-login"}"#,
);

/// The `Idempotency-Key` the stub recorded for `request`.
fn sent_key(request: &common::stub::Seen) -> String {
    request
        .headers
        .iter()
        .find(|(name, _)| name == "idempotency-key")
        .map(|(_, value)| value.clone())
        .expect("Idempotency-Key header")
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
fn cloud_add_reads_the_real_server_row() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let bare = SERVER_ROW
        .replace(r#""local_id":"15""#, r#""local_id":null"#)
        .replace(r#""dir":"todo/2.15.fix-login""#, r#""dir":null"#);
    let stub = Stub::start(vec![
        post_add(Reply::Json {
            status: 201,
            headers: vec![],
            body: format!(r#"{{"task":{SERVER_ROW},"notes":[]}}"#),
        }),
        post_add(Reply::Json {
            status: 201,
            headers: vec![],
            body: format!(r#"{{"task":{bare},"notes":[]}}"#),
        }),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["add", "Fix login"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "added 15  todo/2.15.fix-login\n");
    assert_eq!(stderr(&out), "");

    // A task created without a local id or a folder prints the uuid alone.
    let bare_out = fx
        .cloud(&plain, &stub)
        .args(["add", "Fix login"])
        .output()
        .unwrap();
    assert_eq!(bare_out.status.code(), Some(0), "{}", stderr(&bare_out));
    assert_eq!(
        stdout(&bare_out),
        "added 0190f0a0-0000-7000-8000-000000000015\n"
    );
    assert_eq!(stderr(&bare_out), "");
}

#[test]
fn cloud_add_retry_keeps_the_idempotency_key() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        post_add(Reply::Close),
        post_add(created("15", "todo/2.15.fix-login")),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["add", "Fix login"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "added 15  todo/2.15.fix-login\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let first = sent_key(&seen[0]);
    assert_key_format(&first);
    assert_eq!(sent_key(&seen[1]), first);
    assert_bearer(&stub, "yms_test");
}

#[test]
fn cloud_add_429_keeps_the_key() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        post_add(Reply::Json {
            status: 429,
            headers: vec![("Retry-After".into(), "0".into())],
            body: problem_body("request.rate_limited", r#"{"retry_after_secs":0}"#),
        }),
        post_add(created("15", "todo/5.15.fix-login")),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["add", "Fix login"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "added 15  todo/5.15.fix-login\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let first = sent_key(&seen[0]);
    assert_key_format(&first);
    assert_eq!(sent_key(&seen[1]), first);
    seen.iter().for_each(assert_client_version);
}

#[test]
fn cloud_add_posts_the_task_and_prints_added() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![post_add(Reply::Json {
        status: 201,
        headers: vec![],
        body: concat!(
            r#"{"task":{"local_id":"15","dir":"todo/2.15.fix-login"},"#,
            r#""notes":[{"level":"warning","code":"c","message":"m","tasks":[]}]}"#
        )
        .into(),
    })]);

    let out = fx
        .cloud(&plain, &stub)
        .args([
            "add",
            "Fix login",
            "-p",
            "2",
            "-t",
            "UI",
            "--type",
            "bug",
            "-m",
            "body",
            "-a",
            "bob",
            "--link",
            "https://x.example",
            "--relate",
            "3",
        ])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "added 15  todo/2.15.fix-login\n");
    assert_eq!(stderr(&out), "warning: m\n");
    let seen = stub.seen();
    // No YMAN_ACTOR: the one-entry script proves no `/auth/me` is sent.
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/tasks/create");
    assert_eq!(
        String::from_utf8_lossy(&seen[0].body),
        r#"{"project":"LGT","title":"Fix login","body_md":"body","priority":2,"type":"bug","assignee":"bob","tags":["ui"],"links":["https://x.example"],"relate":["3"]}"#
    );
    assert!(
        seen[0]
            .headers
            .contains(&("content-type".to_string(), "application/json".to_string())),
        "{seen:?}"
    );
    assert_bearer(&stub, "yms_test");
}

#[test]
fn cloud_add_sections_creates_all_in_one_request() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let plan = fx.tmp.path().join("plan.md");
    fx.write(&plan, "# First\nbody one\n\n# Second\nbody two\n");
    let stub = Stub::start(vec![post_add_sections(Reply::Json {
        status: 200,
        headers: vec![],
        body: concat!(
            r#"{"items":[{"local_id":"15","dir":"todo/5.15.first"},"#,
            r#"{"local_id":"16","dir":"todo/5.16.second"}]}"#
        )
        .into(),
    })]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["add", "--sections"])
        .arg(&plan)
        .args(["-t", "x"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "added 15  todo/5.15.first\nadded 16  todo/5.16.second\n"
    );
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    let text = fx.read(&plan);
    assert_eq!(
        String::from_utf8_lossy(&seen[0].body),
        format!(
            r#"{{"project":"LGT","sections":"{}","tags":["x"]}}"#,
            text.replace('\n', "\\n")
        )
    );
}

#[test]
fn cloud_add_pure_refusals_send_no_request() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let bad = fx.tmp.path().join("bad.md");
    fx.write(&bad, "intro\n# One\n");
    let stub = Stub::start(vec![]);

    let tag = fx
        .cloud(&plain, &stub)
        .args(["add", "T", "-t", "a b"])
        .output()
        .unwrap();
    assert_eq!(tag.status.code(), Some(1), "{}", stderr(&tag));
    assert_eq!(stdout(&tag), "");
    assert_eq!(
        stderr(&tag),
        "error: invalid tag \"a b\"; tags must not contain whitespace, commas or control characters\n"
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());

    // No token: the tag error still comes first, so no client is built.
    let no_token = fx
        .cloud(&plain, &stub)
        .env_remove("YMAN_TOKEN")
        .args(["add", "T", "-t", "a b"])
        .output()
        .unwrap();
    assert_eq!(no_token.status.code(), Some(1), "{}", stderr(&no_token));
    assert_eq!(stdout(&no_token), "");
    assert_eq!(
        stderr(&no_token),
        "error: invalid tag \"a b\"; tags must not contain whitespace, commas or control characters\n"
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());

    let sections = fx
        .cloud(&plain, &stub)
        .args(["add", "--sections"])
        .arg(&bad)
        .output()
        .unwrap();
    assert_eq!(sections.status.code(), Some(1), "{}", stderr(&sections));
    assert_eq!(stdout(&sections), "");
    assert_eq!(
        stderr(&sections),
        format!(
            "error: {}: line 1: text before the first \"# \" heading\n",
            bad.display()
        )
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());

    let tmpdir = fx.tmp.path().join("add-refusal-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let edit = fx
        .cloud(&plain, &stub)
        .env("VISUAL", "")
        .env("EDITOR", "")
        .env("TMPDIR", &tmpdir)
        .args(["add", "-e", "T"])
        .output()
        .unwrap();
    assert_eq!(edit.status.code(), Some(1), "{}", stderr(&edit));
    assert_eq!(stdout(&edit), "");
    assert_eq!(
        stderr(&edit),
        "error: no terminal for vi; set $EDITOR, or use -m / --body-file\n"
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_add_edit_posts_the_edited_text() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("add-edit-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let editor = fx.editor_writing("add-edit", "# Fix logout\n\nnew body\n");
    let stub = Stub::start(vec![post_add(created("15", "todo/2.15.fix-logout"))]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["add", "-e", "T", "-t", "ui", "-p", "2"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "added 15  todo/2.15.fix-logout\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/tasks/create");
    assert_eq!(
        seen[0].body,
        br#"{"project":"LGT","title":"Fix logout","body_md":"new body","priority":2,"tags":["ui"]}"#
            .to_vec()
    );
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_add_edit_keeps_title_and_message() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("add-message-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![post_add(created("15", "todo/2.15.t"))]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", "true")
        .env("TMPDIR", &tmpdir)
        .args(["add", "-e", "T", "-m", "body"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "added 15  todo/2.15.t\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        seen[0].body,
        br#"{"project":"LGT","title":"T","body_md":"body"}"#.to_vec()
    );
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_add_edit_editor_failure_matches_git() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("add-editor-fail-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", "false")
        .env("TMPDIR", &tmpdir)
        .args(["add", "-e", "T"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: editor exited with status 1; task not added\n"
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert!(temp_files(&tmpdir).is_empty());

    fx.yman(&fx.a).arg("init").assert().success();
    let git = fx
        .yman(&fx.a)
        .env("EDITOR", "false")
        .args(["add", "-e", "T"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(1), "{}", stderr(&git));
    assert_eq!(stderr(&git), stderr(&out));
}

#[test]
fn cloud_add_edit_invalid_text_keeps_it() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("add-invalid-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let editor = fx.editor_writing("add-invalid", "no heading\n");
    let stub = Stub::start(vec![]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["add", "-e", "T"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let kept = temp_files(&tmpdir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(kept[0].starts_with("yman-add-"), "{}", kept[0]);
    let path = tmpdir.join(&kept[0]);
    assert_eq!(std::fs::read(&path).unwrap(), b"no heading\n");
    assert_eq!(
        stderr(&out),
        format!(
            "note: your text is kept in {}\nerror: t.md invalid after edit: t.md must start with \"# Title\"; task not added\n",
            path.display()
        )
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

/// `/auth/me` for `claude` with the alias `cl`.
fn me_with_aliases() -> Exchange {
    Exchange::new(
        "GET",
        "/api/auth/me",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: concat!(
                r#"{"actor":{"handle":"claude","kind":"agent","aliases":["cl"]},"#,
                r#""auth":"token","token":{"name":"t"}}"#
            )
            .into(),
        },
    )
}

#[test]
fn cloud_add_actor_warning_once() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let bob_stub = Stub::start(vec![
        me_with_aliases(),
        post_add(created("15", "todo/5.15.t")),
    ]);
    let bob = fx
        .cloud(&plain, &bob_stub)
        .env("YMAN_ACTOR", "bob")
        .args(["add", "T"])
        .output()
        .unwrap();
    assert_eq!(bob.status.code(), Some(0), "{}", stderr(&bob));
    assert_eq!(
        stderr(&bob),
        "warning: YMAN_ACTOR \"bob\" ignored in cloud mode; acting as claude\n"
    );
    let seen = bob_stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].path_and_query, "/api/auth/me");
    assert_eq!(seen[1].path_and_query, "/api/tasks/create");

    for who in ["Claude", "CL"] {
        let stub = Stub::start(vec![
            me_with_aliases(),
            post_add(created("15", "todo/5.15.t")),
        ]);
        let out = fx
            .cloud(&plain, &stub)
            .env("YMAN_ACTOR", who)
            .args(["add", "T"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{who}: {}", stderr(&out));
        assert_eq!(stderr(&out), "", "{who}");
        assert_eq!(stub.seen().len(), 2, "{who}: {:?}", stub.seen());
    }
}

/// A failed `YMAN_ACTOR` check aborts the write before the POST: nothing was
/// written, so the failed check's exit code is all the user loses.
#[test]
fn cloud_add_actor_check_5xx_aborts_before_the_post() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/auth/me",
        Reply::Json {
            status: 503,
            headers: vec![],
            body: problem_body("request.internal", "{}"),
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .env("YMAN_ACTOR", "bob")
        .args(["add", "T"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].path_and_query, "/api/auth/me");
}

#[test]
fn cloud_add_5xx_exits_5_and_prints_nothing() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![post_add(Reply::Json {
        status: 503,
        headers: vec![],
        body: problem_body("request.internal", "{}"),
    })]);

    let out = fx.cloud(&plain, &stub).args(["add", "T"]).output().unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), failed_line(&stub.url(), 503));
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_add_unreachable_exits_5_after_one_retry() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![post_add(Reply::Close), post_add(Reply::Close)]);

    let out = fx.cloud(&plain, &stub).args(["add", "T"]).output().unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).starts_with(&format!("error: cannot reach {}: ", stub.url())),
        "{}",
        stderr(&out)
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(sent_key(&seen[0]), sent_key(&seen[1]));
}

/// One `POST /api/tasks/update` with `reply`.
fn patch(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/tasks/update", reply)
}

/// The server's `TaskOut` row for task `local_id`, its folder in `todo`.
fn set_row(local_id: &str) -> String {
    SERVER_ROW
        .replace(r#""local_id":"15""#, &format!(r#""local_id":"{local_id}""#))
        .replace(
            r#""dir":"todo/2.15.fix-login""#,
            &format!(r#""dir":"todo/2.{local_id}.t""#),
        )
}

/// A `200 {task, changes, commented, notes}` answer carrying `row`.
fn patched_with(row: &str, changes: &str, commented: bool, notes: &str) -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body: format!(
            r#"{{"task":{row},"changes":{changes},"commented":{commented},"notes":[{notes}]}}"#
        ),
    }
}

/// The `200` of `/api/tasks/claim`: [`patched_with`] plus the caller's handle,
/// `assignee` being JSON text.
fn claimed(row: &str, changes: &str, commented: bool, assignee: &str) -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body: format!(
            r#"{{"task":{row},"changes":{changes},"commented":{commented},"notes":[],"assignee":{assignee}}}"#
        ),
    }
}

/// A `200` answer for task 14: `changes` and `commented`, then `notes`.
fn patched(changes: &str, commented: bool, notes: &str) -> Reply {
    patched_with(&set_row("14"), changes, commented, notes)
}

/// `GET /api/actors/list?disabled=true` with one actor, `UUID_A` / `alice`.
const UUID_A: &str = "0190f0a0-0000-7000-8000-0000000000aa";

fn actors_alice() -> Exchange {
    Exchange::new(
        "GET",
        "/api/actors/list?disabled=true",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: format!(r#"{{"items":[{{"id":"{UUID_A}","handle":"alice"}}]}}"#),
        },
    )
}

/// The answer's `changes` for the parity run: the same pairs in alphabetical
/// key order, plus keys git mode has no line for.
const PARITY_CHANGES: &str = r#"{"body_md":[null,null],"category":["open","started"],
    "links":[[],["L"]],"priority":[2,1],"related":[[],["2"]],"related_raw":[[],["2"]],
    "status":["todo","doing"],"tags":[["old"],["ui"]],"title":["Old","New"],
    "type":["feature","bug"]}"#;

#[test]
fn cloud_set_write_parity() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Old", "-p", "2", "-t", "old"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();
    let flags = [
        "set",
        "1",
        "--status",
        "doing",
        "--priority",
        "1",
        "--title",
        "New",
        "--type",
        "bug",
        "--tag",
        "ui",
        "--untag",
        "old",
        "--link",
        "L",
        "--relate",
        "2",
        "--body",
        "b",
        "-m",
        "note",
    ];
    let git = fx.yman(&fx.a).args(flags).output().unwrap();
    assert_eq!(git.status.code(), Some(0), "{}", stderr(&git));

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![patch(patched_with(
        &set_row("1"),
        PARITY_CHANGES,
        true,
        "",
    ))]);
    let cloud = fx.cloud(&plain, &stub).args(flags).output().unwrap();

    assert_eq!(cloud.status.code(), Some(0), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(stderr(&cloud), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/tasks/update");
    assert_eq!(
        String::from_utf8_lossy(&seen[0].body),
        concat!(
            r#"{"task":"1","project":"LGT","title":"New","body_md":"b","status":"doing","priority":1,"type":"bug","#,
            r#""tags_add":["ui"],"tags_remove":["old"],"links_add":["L"],"relate":["2"],"#,
            r#""comment":"note"}"#
        )
    );
}

#[test]
fn cloud_set_waits_on_sends_no_status() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![patch(patched("{}", false, ""))]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["set", "14", "--waits-on", "2"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "no changes\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    let body = String::from_utf8_lossy(&seen[0].body);
    assert_eq!(body, r#"{"task":"14","project":"LGT","waits_on":["2"]}"#);
    assert!(!body.contains("status"), "{body}");
}

#[test]
fn cloud_set_no_changes_and_a_comment() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        patch(patched("{}", false, "")),
        patch(patched("{}", true, "")),
    ]);

    let none = fx
        .cloud(&plain, &stub)
        .args(["set", "14", "--title", "New"])
        .output()
        .unwrap();
    assert_eq!(none.status.code(), Some(0), "{}", stderr(&none));
    assert_eq!(stdout(&none), "no changes\n");
    assert_eq!(stderr(&none), "");

    let comment = fx
        .cloud(&plain, &stub)
        .args(["set", "14", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(comment.status.code(), Some(0), "{}", stderr(&comment));
    assert_eq!(stdout(&comment), "14: commented\n");
    assert_eq!(stderr(&comment), "");
}

#[test]
fn cloud_set_assignee_reads_actors_and_clears() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let changes = format!(r#"{{"assignee_id":["{UUID_A}",null]}}"#);

    for argv in [
        &["set", "14", "--no-assignee"][..],
        &["set", "14", "-a", ""][..],
    ] {
        let stub = Stub::start(vec![actors_alice(), patch(patched(&changes, false, ""))]);
        let out = fx.cloud(&plain, &stub).args(argv).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{argv:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "14: assignee alice -> -\n", "{argv:?}");
        assert_eq!(stderr(&out), "", "{argv:?}");
        let seen = stub.seen();
        assert_eq!(seen.len(), 2, "{argv:?}: {seen:?}");
        assert_eq!(seen[0].method, "GET");
        assert_eq!(seen[0].path_and_query, "/api/actors/list?disabled=true");
        assert_eq!(seen[1].method, "POST");
        assert_eq!(
            String::from_utf8_lossy(&seen[1].body),
            r#"{"task":"14","project":"LGT","assignee":null}"#,
            "{argv:?}"
        );
    }

    let stub = Stub::start(vec![actors_alice(), patch(patched("{}", false, ""))]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["set", "14", "-a", "bob"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "no changes\n");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[1].method, "POST");
    assert_eq!(
        String::from_utf8_lossy(&seen[1].body),
        r#"{"task":"14","project":"LGT","assignee":"bob"}"#
    );
}

#[test]
fn cloud_set_actors_read_fails_before_the_patch() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/actors/list?disabled=true",
        Reply::Json {
            status: 503,
            headers: vec![],
            body: problem_body("request.internal", "{}"),
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["set", "14", "--no-assignee"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), failed_line(&stub.url(), 503));
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].path_and_query, "/api/actors/list?disabled=true");
}

#[test]
fn cloud_set_prints_the_server_notes_after_the_lines() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let notes = concat!(
        r#"{"level":"note","code":"folder_moved","message":"task folder is now done/1.14.x"},"#,
        r#"{"level":"warning","code":"epic_closed_with_open_steps","#,
        r#""message":"14 closed with open tasks relating to it: 3"}"#
    );
    let stub = Stub::start(vec![patch(patched(
        r#"{"status":["doing","done"]}"#,
        false,
        notes,
    ))]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["set", "14", "--status", "done"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "14: status doing -> done\n");
    assert_eq!(
        stderr(&out),
        "note: task folder is now done/1.14.x\n\
         warning: 14 closed with open tasks relating to it: 3\n"
    );
}

#[test]
fn cloud_set_names_a_task_the_server_moved() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let moved_row = set_row("4").replace(
        r#""title":"Fix login""#,
        r#""project_key":"OPS","title":"Fix login""#,
    );
    let stub = Stub::start(vec![patch(patched_with(
        &moved_row,
        r#"{"title":["Old","New"]}"#,
        false,
        "",
    ))]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["set", "14", "--title", "New"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "OPS-4: title Old -> New\n");
    assert_eq!(stderr(&out), "note: 14 moved to OPS-4\n");

    // An absent project key is the target project: no move, no note.
    let stub = Stub::start(vec![patch(patched(
        r#"{"title":["Old","New"]}"#,
        false,
        "",
    ))]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["set", "14", "--title", "New"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "14: title Old -> New\n");
    assert_eq!(stderr(&out), "");
}

fn not_found(reference: &str) -> Reply {
    problem(
        404,
        "tasks.task_not_found",
        &format!(r#"{{"ref":"{reference}"}}"#),
    )
}

#[test]
fn cloud_set_not_found_exits_4_like_git() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "T"]).assert().success();

    let git = fx
        .yman(&fx.a)
        .args(["set", "99", "--title", "x"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(4), "{}", stderr(&git));
    assert_eq!(stdout(&git), "");
    assert_eq!(stderr(&git), "error: task 99 not found\n");

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![patch(not_found("99")), patch(not_found("99"))]);
    // The relation names a missing task: the id is the server's, not the one
    // this command was given.
    for argv in [
        &["set", "1", "--relate", "99"][..],
        &["set", "99", "--title", "x"][..],
    ] {
        let out = fx.cloud(&plain, &stub).args(argv).output().unwrap();
        assert_eq!(out.status.code(), Some(4), "{argv:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{argv:?}");
        assert_eq!(stderr(&out), "error: task 99 not found\n", "{argv:?}");
    }
}

#[test]
fn cloud_set_retry_keeps_the_key_and_a_503_prints_nothing() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let changes = r#"{"title":["Old","New"]}"#;
    let stub = Stub::start(vec![
        patch(Reply::Close),
        patch(patched(changes, false, "")),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["set", "14", "--title", "New"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "14: title Old -> New\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let first = sent_key(&seen[0]);
    assert_key_format(&first);
    assert_eq!(sent_key(&seen[1]), first);

    let stub = Stub::start(vec![patch(Reply::Json {
        status: 503,
        headers: vec![],
        body: problem_body("request.internal", "{}"),
    })]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["set", "14", "--title", "New"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), failed_line(&stub.url(), 503));
}

#[test]
fn cloud_set_pure_refusals_match_git_and_send_nothing() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    // `--waits-on` needs the blocked status in git mode before its own checks.
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "T"]).assert().success();
    let missing = fx.tmp.path().join("missing.md");
    let missing = missing.to_str().unwrap().to_string();
    let rows: &[&[&str]] = &[
        &["set", "", "--title", "x"],
        &["set", "1", "--title", "  "],
        &["set", "1", "--tag", "a b"],
        &["set", "1", "--untag", "a b"],
        &["set", "1", "--link", "x\ny"],
        &["set", "1", "-a", "x\ny"],
        &["set", "1", "--relate", "1"],
        &["set", "1", "--relate", " "],
        &["set", "1", "--waits-on", "1"],
        &["set", "1", "-m", "  "],
        &["set", "1", "--body-file", &missing],
    ];
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    for argv in rows {
        let stub = Stub::start(vec![]);
        let cloud = fx.cloud(&plain, &stub).args(*argv).output().unwrap();
        let git = fx.yman(&fx.a).args(*argv).output().unwrap();
        assert_eq!(
            cloud.status.code(),
            git.status.code(),
            "{argv:?}: cloud {:?} vs git {:?}",
            stderr(&cloud),
            stderr(&git)
        );
        assert_eq!(stderr(&cloud), stderr(&git), "{argv:?}");
        assert_eq!(stdout(&cloud), "", "{argv:?}");
        assert!(stub.seen().is_empty(), "{argv:?}: {:?}", stub.seen());
    }
}

/// One `POST /api/tasks/<verb>` with `reply`.
fn verb_post(verb: &str, reply: Reply) -> Exchange {
    Exchange::new("POST", &format!("/api/tasks/{verb}"), reply)
}

/// One `POST /api/tasks/bulk` with `reply`.
fn bulk_post(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/tasks/bulk", reply)
}

/// A `200 {items, changes, notes, failed}` bulk answer, keys in the server's
/// order; `failed` is `null` unless given.
fn bulk_answer(tasks: &[String], changes: &[String], notes: &str, failed: Option<&str>) -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body: format!(
            r#"{{"items":[{}],"changes":[{}],"notes":[{}],"failed":{}}}"#,
            tasks.join(","),
            changes.join(","),
            notes,
            failed.unwrap_or("null")
        ),
    }
}

/// The `changes` row the server sends for a task moved to `done`.
const DONE_CHANGES: &str = r#"{"category":["open","done"],"closed_at":[null,"2026-12-21T10:00:00Z"],
    "status":["todo","done"]}"#;

/// The `notes` entry the server sends for a git folder note: git prints
/// `note: <message>`, the server sends `{"level":"note",...,"message":<message>}`.
fn folder_note(line: &str) -> String {
    let message = line.strip_prefix("note: ").expect("a folder note");
    format!(r#"{{"level":"note","code":"folder_moved","message":"{message}"}}"#)
}

#[test]
fn cloud_verbs_single_id_sends_one_request() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        verb_post(
            "start",
            patched(r#"{"status":["todo","doing"]}"#, false, ""),
        ),
        verb_post(
            "done",
            patched(
                r#"{"category":["open","done"],"closed_at":[null,"2026-12-21T10:00:00Z"],
                    "status":["todo","done"]}"#,
                true,
                r#"{"level":"note","code":"folder_moved","message":"task folder is now done/2.14.t"}"#,
            ),
        ),
    ]);

    let start = fx
        .cloud(&plain, &stub)
        .args(["start", "14"])
        .output()
        .unwrap();
    assert_eq!(start.status.code(), Some(0), "{}", stderr(&start));
    assert_eq!(stdout(&start), "14: status todo -> doing\n");
    assert_eq!(stderr(&start), "");

    let done = fx
        .cloud(&plain, &stub)
        .args(["done", "14", "-m", " x "])
        .output()
        .unwrap();
    assert_eq!(done.status.code(), Some(0), "{}", stderr(&done));
    assert_eq!(stdout(&done), "14: status todo -> done\n14: commented\n");
    assert_eq!(stderr(&done), "note: task folder is now done/2.14.t\n");

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/tasks/start");
    assert_eq!(
        String::from_utf8_lossy(&seen[0].body),
        r#"{"task":"14","project":"LGT"}"#
    );
    assert_eq!(seen[1].method, "POST");
    assert_eq!(seen[1].path_and_query, "/api/tasks/done");
    assert_eq!(
        String::from_utf8_lossy(&seen[1].body),
        r#"{"task":"14","project":"LGT","comment":"x"}"#
    );
}

#[test]
fn cloud_verbs_move_and_prio_are_patches() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        patch(patched(r#"{"status":["todo","doing"]}"#, true, "")),
        patch(patched(r#"{"priority":[2,3]}"#, false, "")),
    ]);

    let moved = fx
        .cloud(&plain, &stub)
        .args(["move", "14", "doing", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(moved.status.code(), Some(0), "{}", stderr(&moved));
    assert_eq!(stdout(&moved), "14: status todo -> doing\n14: commented\n");
    assert_eq!(stderr(&moved), "");

    let prio = fx
        .cloud(&plain, &stub)
        .args(["prio", "14", "3"])
        .output()
        .unwrap();
    assert_eq!(prio.status.code(), Some(0), "{}", stderr(&prio));
    assert_eq!(stdout(&prio), "14: priority 2 -> 3\n");
    assert_eq!(stderr(&prio), "");

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(
        String::from_utf8_lossy(&seen[0].body),
        r#"{"task":"14","project":"LGT","status":"doing","comment":"x"}"#
    );
    assert_eq!(seen[1].method, "POST");
    assert_eq!(
        String::from_utf8_lossy(&seen[1].body),
        r#"{"task":"14","project":"LGT","priority":3}"#
    );
}

#[test]
fn cloud_verbs_print_the_server_refusals() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        verb_post("cancel", problem(422, "tasks.no_cancel_status", "{}")),
        verb_post(
            "reopen",
            problem(
                422,
                "tasks.not_closed",
                r#"{"status":"todo","closed":["done","cancelled"]}"#,
            ),
        ),
    ]);

    let cancel = fx
        .cloud(&plain, &stub)
        .args(["cancel", "14"])
        .output()
        .unwrap();
    assert_eq!(cancel.status.code(), Some(1), "{}", stderr(&cancel));
    assert_eq!(stdout(&cancel), "");
    assert_eq!(stderr(&cancel), "error: the project has no cancel status\n");

    let reopen = fx
        .cloud(&plain, &stub)
        .args(["reopen", "14"])
        .output()
        .unwrap();
    assert_eq!(reopen.status.code(), Some(1), "{}", stderr(&reopen));
    assert_eq!(stdout(&reopen), "");
    assert_eq!(stderr(&reopen), "error: task status todo is not closed\n");
}

#[test]
fn cloud_verbs_bulk_parity() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "A"]).assert().success();
    fx.yman(&fx.a).args(["add", "B"]).assert().success();

    let git = fx
        .yman(&fx.a)
        .args(["done", "1", "2", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(0), "{}", stderr(&git));
    let notes: Vec<String> = stderr(&git).lines().map(folder_note).collect();
    assert_eq!(notes.len(), 2, "{}", stderr(&git));

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![bulk_post(bulk_answer(
        &[set_row("1"), set_row("2")],
        &[DONE_CHANGES.to_string(), DONE_CHANGES.to_string()],
        &notes.join(","),
        None,
    ))]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["done", "1", "2", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(cloud.status.code(), Some(0), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(stderr(&cloud), stderr(&git));
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/tasks/bulk");
    assert_eq!(
        String::from_utf8_lossy(&seen[0].body),
        r#"{"project":"LGT","tasks":["1","2"],"op":"done","comment":"x","atomic":false}"#
    );

    let moved_changes = r#"{"category":["open","started"],"status":["todo","doing"]}"#;
    let stub = Stub::start(vec![bulk_post(bulk_answer(
        &[set_row("1"), set_row("2")],
        &[moved_changes.to_string(), moved_changes.to_string()],
        "",
        None,
    ))]);
    let moved = fx
        .cloud(&plain, &stub)
        .args(["move", "1", "2", "doing"])
        .output()
        .unwrap();
    assert_eq!(moved.status.code(), Some(0), "{}", stderr(&moved));
    assert_eq!(
        stdout(&moved),
        "1: status todo -> doing\n2: status todo -> doing\n"
    );
    assert_eq!(stderr(&moved), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        String::from_utf8_lossy(&seen[0].body),
        r#"{"project":"LGT","tasks":["1","2"],"op":"set","set":{"status":"doing"},"atomic":false}"#
    );

    let stub = Stub::start(vec![bulk_post(bulk_answer(
        &[set_row("1"), set_row("2")],
        &[
            r#"{"priority":[2,3]}"#.to_string(),
            r#"{"priority":[2,3]}"#.to_string(),
        ],
        "",
        None,
    ))]);
    let prio = fx
        .cloud(&plain, &stub)
        .args(["prio", "1", "2", "3"])
        .output()
        .unwrap();
    assert_eq!(prio.status.code(), Some(0), "{}", stderr(&prio));
    assert_eq!(stdout(&prio), "1: priority 2 -> 3\n2: priority 2 -> 3\n");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        String::from_utf8_lossy(&seen[0].body),
        r#"{"project":"LGT","tasks":["1","2"],"op":"set","set":{"priority":3},"atomic":false}"#
    );
}

#[test]
fn cloud_verbs_bulk_partial_failure_matches_git() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "A"]).assert().success();
    fx.yman(&fx.a).args(["add", "B"]).assert().success();

    let git = fx
        .yman(&fx.a)
        .args(["done", "1", "99", "2"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(4), "{}", stderr(&git));
    assert_eq!(stdout(&git), "1: status todo -> done\n");
    assert!(
        stderr(&git).ends_with("error: task 99 not found\n"),
        "{}",
        stderr(&git)
    );
    let note = folder_note(stderr(&git).lines().next().unwrap());

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let failed = r#"{"task":"99","error":{"code":"tasks.task_not_found",
        "params":{"ref":"99"},"errors":[],"detail":"why","request_id":"r-1"}}"#;
    let stub = Stub::start(vec![bulk_post(bulk_answer(
        &[set_row("1")],
        &[
            r#"{"category":["open","done"],"closed_at":[null,"2026-12-21T10:00:00Z"],
            "status":["todo","done"]}"#
                .to_string(),
        ],
        &note,
        Some(failed),
    ))]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["done", "1", "99", "2"])
        .output()
        .unwrap();
    assert_eq!(cloud.status.code(), Some(4), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(stderr(&cloud), stderr(&git));
}

#[test]
fn cloud_verbs_bulk_failure_without_a_token_exits_1() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let failed = r#"{"task":"2","error":{"code":"request.unauthenticated",
        "params":{},"errors":[],"detail":"why","request_id":"r-1"}}"#;
    let stub = Stub::start(vec![bulk_post(bulk_answer(
        &[set_row("1")],
        &[r#"{"status":["todo","done"]}"#.to_string()],
        "",
        Some(failed),
    ))]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["done", "1", "2"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "1: status todo -> done\n");
    assert_eq!(
        stderr(&out),
        format!(
            "error: not authenticated at {}; set YMAN_TOKEN or run: yman login\n",
            stub.url()
        )
    );
}

#[test]
fn cloud_verbs_bulk_retry_keeps_the_key_and_prints_once() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let changes = r#"{"status":["todo","done"]}"#;
    let stub = Stub::start(vec![
        bulk_post(Reply::Close),
        bulk_post(bulk_answer(
            &[set_row("1"), set_row("2")],
            &[changes.to_string(), changes.to_string()],
            "",
            None,
        )),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["done", "1", "2"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "1: status todo -> done\n2: status todo -> done\n"
    );
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[1].method, "POST");
    assert_eq!(seen[0].path_and_query, seen[1].path_and_query);
    assert_eq!(sent_key(&seen[0]), sent_key(&seen[1]));
}

#[test]
fn cloud_verbs_bulk_failures_print_nothing() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let stub = Stub::start(vec![bulk_post(Reply::Json {
        status: 503,
        headers: vec![],
        body: problem_body("request.unavailable", "{}"),
    })]);
    let unreachable = fx
        .cloud(&plain, &stub)
        .args(["done", "1", "2"])
        .output()
        .unwrap();
    assert_eq!(
        unreachable.status.code(),
        Some(5),
        "{}",
        stderr(&unreachable)
    );
    assert_eq!(stdout(&unreachable), "");
    assert_eq!(stderr(&unreachable), failed_line(&stub.url(), 503));

    let stub = Stub::start(vec![bulk_post(invalid("tasks", "required"))]);
    let refused = fx
        .cloud(&plain, &stub)
        .args(["done", "1", "2"])
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(1), "{}", stderr(&refused));
    assert_eq!(stdout(&refused), "");
    assert_eq!(stderr(&refused), "error: tasks: required\n");
}

/// A bulk answer under the old list key is not one with nothing applied.
#[test]
fn cloud_verbs_bulk_answer_with_the_old_key_is_unexpected() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![bulk_post(ok_json(
        r#"{"tasks":[],"changes":[],"notes":[],"failed":null}"#.into(),
    ))]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["done", "1", "2"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: unexpected answer from {}; the server may be newer than this yman\n",
            stub.url()
        )
    );
}

#[test]
fn cloud_verbs_bulk_mismatched_answer_is_refused() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![bulk_post(bulk_answer(
        &[set_row("1")],
        &["{}".to_string()],
        "",
        None,
    ))]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["done", "1", "2"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: unexpected answer from {}; the server may be newer than this yman\n",
            stub.url()
        )
    );
}

#[test]
fn cloud_verbs_bulk_failure_after_every_id_applied_is_refused() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    // A failure means at least one id was not processed, so `failed` with
    // every id applied cannot happen. The row is the server's real `InTask`
    // shape for a `done` that could not find its task.
    let failed = r#"{"task":"2","error":{"code":"tasks.task_not_found",
        "params":{"ref":"2"},"errors":[],"detail":"why","request_id":"r-1"}}"#;
    let stub = Stub::start(vec![bulk_post(bulk_answer(
        &[set_row("1"), set_row("2")],
        &[DONE_CHANGES.to_string(), DONE_CHANGES.to_string()],
        "",
        Some(failed),
    ))]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["done", "1", "2"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: unexpected answer from {}; the server may be newer than this yman\n",
            stub.url()
        )
    );
}

#[test]
fn cloud_verbs_pure_refusals_match_git_and_send_nothing() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "T"]).assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    for argv in [
        &["done", "1", "-m", "  "][..],
        &["start", ""][..],
        &["move", "", "done"][..],
        &["prio", "", "3"][..],
    ] {
        let stub = Stub::start(vec![]);
        let cloud = fx.cloud(&plain, &stub).args(argv).output().unwrap();
        let git = fx.yman(&fx.a).args(argv).output().unwrap();
        assert_eq!(
            cloud.status.code(),
            git.status.code(),
            "{argv:?}: cloud {:?} vs git {:?}",
            stderr(&cloud),
            stderr(&git)
        );
        assert_eq!(stderr(&cloud), stderr(&git), "{argv:?}");
        assert_eq!(stdout(&cloud), "", "{argv:?}");
        assert!(stub.seen().is_empty(), "{argv:?}: {:?}", stub.seen());
    }

    // Git would commit task 1 and then fail on the empty id; cloud refuses
    // the whole call before any request.
    let stub = Stub::start(vec![]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["done", "1", ""])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: task  not found\n");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

/// One `POST /api/tasks/comments/create` with `reply`.
fn comment_post(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/tasks/comments/create", reply)
}

/// One `POST /api/tasks/delete` with `reply`.
fn task_delete(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/tasks/delete", reply)
}

/// One `GET /api/tasks/get` of task `id` with `reply`.
fn task_get(id: &str, reply: Reply) -> Exchange {
    Exchange::new(
        "GET",
        &format!("/api/tasks/get?task={id}&project=LGT"),
        reply,
    )
}

/// A `200` comment answer: every field of `server/src/model/task.rs`'s
/// `Comment`.
fn comment_created(body: &str) -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body: format!(
            r#"{{"id":"0190f0a0-0000-7000-8000-0000000000cc","task_id":"0190f0a0-0000-7000-8000-000000000014","author_id":null,"author_raw":"alice","body_md":"{body}","created_at":"2026-12-21T10:00:00Z","edited_at":null}}"#
        ),
    }
}

/// A `200 {notes}` answer for one delete; `notes` is the array's contents.
fn removed(notes: &str) -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body: format!(r#"{{"notes":[{notes}]}}"#),
    }
}

/// One `POST /api/projects/tags/rename` with `reply`.
fn tags_rename_post(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/projects/tags/rename", reply)
}

/// One `POST /api/projects/tags/remove` with `reply`.
fn tags_remove_post(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/projects/tags/remove", reply)
}

/// One `GET /api/projects/tags/list` with `reply`.
fn tags_get(reply: Reply) -> Exchange {
    Exchange::new("GET", "/api/projects/tags/list?project=LGT", reply)
}

/// One `POST /api/projects/state/update` with `reply`.
fn state_put(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/projects/state/update", reply)
}

/// The answer of a tag edit that changed the tasks `items`, of which
/// `already` carried the new tag of a rename; a removal does not read that
/// list.
fn tags_edited(items: &[&str], already: &[&str]) -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body: serde_json::json!({
            "tasks": items.len(),
            "items": items,
            "already_tagged": already,
        })
        .to_string(),
    }
}

/// A `200` state answer carrying `text`.
fn state_view(text: &str) -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body: format!(
            r#"{{"state_md":"{text}","state_updated_at":"2026-12-21T10:00:00Z","state_updated_by":null}}"#
        ),
    }
}

/// A `200` detail answer for `body`.
fn detail_reply(body: String) -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body,
    }
}

/// A `200` detail for task `id`: title `title`, the body whose raw JSON text
/// is `body_json`, folder `5.<id>.fix-login`, at revision `rev`.
fn edit_detail(id: &str, title: &str, body_json: &str, rev: i64) -> Reply {
    let row = server_row(
        id,
        "LGT",
        title,
        "todo",
        5,
        "feature",
        &format!("5.{id}.fix-login"),
    );
    let body = detail_json(row).replace(r#""body_md":"""#, &format!(r#""body_md":"{body_json}""#));
    detail_reply(with_extra(body, &format!(r#","rev":{rev}"#)))
}

/// The server's `409 tasks.body_conflict` answer: the body changed after the
/// `base_rev` an edit read, and nothing was applied.
fn body_conflict() -> Reply {
    problem(
        409,
        "tasks.body_conflict",
        r#"{"rev":8,"body_md":"theirs","changed_by":null,"changed_at":"2026-12-21T10:05:00Z"}"#,
    )
}

/// The names of the editor temp files in `dir`, sorted.
fn temp_files(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("yman-"))
        .collect();
    names.sort();
    names
}

/// Check a failed cloud editor command that must keep the user's text: stdout
/// is empty, the one editor temp file in `dir` holds `text` byte for byte, and
/// stderr is the note naming that file followed by one error, whose lines are
/// returned.
fn assert_kept_edit_text(dir: &std::path::Path, out: &std::process::Output, text: &str) -> String {
    assert_eq!(stdout(out), "");
    let kept = temp_files(dir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let path = dir.join(&kept[0]);
    assert_eq!(std::fs::read(&path).unwrap(), text.as_bytes());
    let err = stderr(out);
    let lines: Vec<&str> = err.lines().collect();
    assert!(lines.len() >= 2, "{err:?}");
    assert_eq!(
        lines[0],
        format!("note: your text is kept in {}", path.display())
    );
    lines[1..].join("\n")
}

/// One `GET /api/tasks/log` of task `id` with `reply`.
fn log_get(id: &str, limit: usize, reply: Reply) -> Exchange {
    Exchange::new(
        "GET",
        &format!("/api/tasks/log?task={id}&project=LGT&limit={limit}"),
        reply,
    )
}

/// The detail read `log` makes for a task's title.
fn title_get(id: &str, reply: Reply) -> Exchange {
    Exchange::new(
        "GET",
        &format!("/api/tasks/get?task={id}&project=LGT"),
        reply,
    )
}

/// The refusal of a read for a task the server does not have.
fn read_not_found(reference: &str) -> Reply {
    Reply::Json {
        status: 404,
        headers: vec![],
        body: format!(
            r#"{{"code":"tasks.task_not_found","params":{{"ref":"{reference}"}},"errors":[],"detail":"why","request_id":"r-1"}}"#
        ),
    }
}

/// One `GET /api/sync/events?<query>` with `reply`.
fn events_get(query: &str, reply: Reply) -> Exchange {
    Exchange::new("GET", &format!("/api/sync/events?{query}"), reply)
}

/// A `200` JSON answer with `body`, for the log and feed routes.
fn ok_json(body: String) -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body,
    }
}

/// One task-log entry with every server key: `actor_id` is the JSON value (a
/// quoted uuid or `null`) and `actor_raw` is `null`.
fn entry(at: &str, actor_id: &str, kind: &str, changes: &str) -> String {
    entry_raw(at, actor_id, "null", kind, changes)
}

/// [`entry`] with an explicit `actor_raw` JSON value, for an entry the
/// server kept by name.
fn entry_raw(at: &str, actor_id: &str, actor_raw: &str, kind: &str, changes: &str) -> String {
    format!(
        r#"{{"at":"{at}","actor_id":{actor_id},"actor_raw":{actor_raw},"source":"cli","kind":{kind},"changes":{changes},"seq":7,"commit":null,"subject":null}}"#
    )
}

/// One feed event with every server key; `row` is the row's JSON or `null`.
fn event(seq: i64, at: &str, actor_id: &str, kind: &str, changes: &str, row: &str) -> String {
    format!(
        r#"{{"seq":{seq},"at":"{at}","actor_id":{actor_id},"actor_raw":null,"source":"cli","project_id":"p1","task_id":null,"kind":"{kind}","changes":{changes},"row":{row},"request_id":null}}"#
    )
}

/// The `{"items":[...]}` body of a task-log answer.
fn log_body(entries: &[String]) -> String {
    format!(r#"{{"items":[{}]}}"#, entries.join(","))
}

/// The `{"items":[...],"next":...}` body of a feed answer.
fn events_body(events: &[String], next: Option<i64>) -> String {
    let next = next.map_or_else(|| "null".to_string(), |n| n.to_string());
    format!(r#"{{"items":[{}],"next":{next}}}"#, events.join(","))
}

#[test]
fn cloud_log_task_matches_git_subjects() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).args(["start", "1"]).assert().success();
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "hi"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["set", "1", "--title", "Fix logout"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["set", "1", "--tag", "ui"])
        .assert()
        .success();

    let git = fx.yman(&fx.a).args(["log", "1"]).output().unwrap();
    assert_eq!(git.status.code(), Some(0), "{}", stderr(&git));
    let subjects: Vec<String> = stdout(&git)
        .lines()
        .map(|line| {
            line.split_once(' ')
                .expect("hash and subject")
                .1
                .to_string()
        })
        .collect();
    assert_eq!(subjects.len(), 5, "{subjects:?}");

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let entries = [
        entry(
            "2026-12-21T10:04:00Z",
            r#""a1""#,
            r#""task.updated""#,
            r#"{"tags":[[],["ui"]]}"#,
        ),
        entry(
            "2026-12-21T10:03:00Z",
            r#""a1""#,
            r#""task.updated""#,
            r#"{"title":["Fix login","Fix logout"]}"#,
        ),
        entry(
            "2026-12-21T10:02:00Z",
            r#""a1""#,
            r#""comment.added""#,
            "{}",
        ),
        entry(
            "2026-12-21T10:01:00Z",
            r#""a1""#,
            r#""task.updated""#,
            r#"{"status":["todo","doing"]}"#,
        ),
        entry(
            "2026-12-21T10:00:00Z",
            r#""a1""#,
            r#""task.created""#,
            r#"{"relations":{"added":[{"kind":"related","to":"0190f0a0-0000-7000-8000-000000000007","project_key":"LGT","local_id":"7","own":true}]}}"#,
        ),
    ];
    let stub = Stub::start(vec![
        log_get("1", 20, ok_json(log_body(&entries))),
        actors_answer(),
    ]);

    let out = fx.cloud(&plain, &stub).args(["log", "1"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    let printed = stdout(&out);
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), 5);
    assert_eq!(
        lines[0],
        "2026-12-21T10:04:00Z  claude  task(1): set tags=+ui"
    );
    let cloud: Vec<String> = lines
        .iter()
        .map(|line| {
            line.splitn(3, "  ")
                .nth(2)
                .expect("time, actor and subject")
                .to_string()
        })
        .collect();
    assert_eq!(cloud, subjects);
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

#[test]
fn cloud_log_reads_the_detail_for_an_unchanged_title() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let entries = [
        entry_raw(
            "2026-12-21T10:00:00Z",
            "null",
            r#""alice""#,
            r#""comment.added""#,
            "{}",
        ),
        entry_raw(
            "2026-12-21T09:00:00Z",
            "null",
            r#""alice""#,
            r#""task.created""#,
            "{}",
        ),
    ];
    let detail = detail_json(server_row(
        "1",
        "LGT",
        "Fix login",
        "todo",
        2,
        "bug",
        "2.1.fix-login",
    ));
    let stub = Stub::start(vec![
        log_get("1", 20, ok_json(log_body(&entries))),
        title_get("1", detail_reply(detail)),
    ]);

    let out = fx.cloud(&plain, &stub).args(["log", "1"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert_eq!(
        stdout(&out),
        "2026-12-21T10:00:00Z  alice  task(1): comment\n\
         2026-12-21T09:00:00Z  alice  task(1): add \"Fix login\"\n"
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[1].path_and_query, "/api/tasks/get?task=1&project=LGT");
}

#[test]
fn cloud_log_unknown_task_exits_4() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![log_get("9", 20, read_not_found("9"))]);

    let out = fx.cloud(&plain, &stub).args(["log", "9"]).output().unwrap();

    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: task 9 not found\n");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_log_deleted_task_exits_0() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let entries = [
        entry(
            "2026-12-21T10:01:00Z",
            "null",
            r#""task.deleted""#,
            r#"{"local_id":"3","title":"Gone"}"#,
        ),
        entry(
            "2026-12-21T10:00:30Z",
            "null",
            r#""task.updated""#,
            r#"{"relations":{"added":[{"kind":"relates","to":"0190f0a0-0000-7000-8000-000000000007","project_key":"LGT","local_id":"7","own":true}]}}"#,
        ),
        entry("2026-12-21T10:00:00Z", "null", r#""task.created""#, "{}"),
    ];
    let stub = Stub::start(vec![log_get("3", 20, ok_json(log_body(&entries)))]);

    let out = fx.cloud(&plain, &stub).args(["log", "3"]).output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert_eq!(
        stdout(&out),
        "2026-12-21T10:01:00Z  -  task(3): remove \"Gone\"\n\
         2026-12-21T10:00:30Z  -  task(3): set related=+7\n\
         2026-12-21T10:00:00Z  -  task(3): add \"Gone\"\n"
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_log_n_counts_printed_lines() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let derived = entry(
        "2026-12-21T10:03:00Z",
        "null",
        r#""task.updated""#,
        r#"{"steps_total":[0,1]}"#,
    );
    let status = entry(
        "2026-12-21T10:02:00Z",
        "null",
        r#""task.updated""#,
        r#"{"status":["todo","doing"]}"#,
    );
    let comment = entry("2026-12-21T10:01:00Z", "null", r#""comment.added""#, "{}");
    let created = entry("2026-12-21T10:00:00Z", "null", r#""task.created""#, "{}");
    let stub = Stub::start(vec![
        log_get(
            "1",
            2,
            ok_json(log_body(&[derived.clone(), status.clone()])),
        ),
        log_get(
            "1",
            4,
            ok_json(log_body(&[derived, status, comment, created])),
        ),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["log", "1", "-n", "2"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert_eq!(
        stdout(&out),
        "2026-12-21T10:02:00Z  -  task(1): set status=todo->doing\n\
         2026-12-21T10:01:00Z  -  task(1): comment\n"
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(
        seen[1].path_and_query,
        "/api/tasks/log?task=1&project=LGT&limit=4"
    );
}

#[test]
fn cloud_log_prints_decisions() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let deleted = entry(
        "2026-12-21T10:02:00Z",
        "null",
        r#""decision.deleted""#,
        r#"{"id":"d1"}"#,
    );
    let added = entry(
        "2026-12-21T10:01:00Z",
        "null",
        r#""decision.added""#,
        r#"{"id":"d2","evidence_class":"guess","result":"open","phase":null}"#,
    );
    let feed_event = |seq: i64, at: &str, kind: &str, row: &str| {
        event(seq, at, "null", kind, r#"{"id":"d"}"#, row)
            .replace(r#""task_id":null"#, r#""task_id":"t1""#)
    };
    let row = r#"{"local_id":"1","title":"Fix login"}"#;
    let feed_deleted = feed_event(42, "2026-12-21T10:02:00Z", "decision.deleted", row);
    let feed_added = feed_event(41, "2026-12-21T10:01:00Z", "decision.added", row);
    let rowless = feed_event(40, "2026-12-21T10:00:00Z", "decision.added", "null");
    let stub = Stub::start(vec![
        log_get("1", 1, ok_json(log_body(std::slice::from_ref(&deleted)))),
        log_get("1", 2, ok_json(log_body(&[deleted.clone(), added.clone()]))),
        events_get(
            "project=LGT&limit=1",
            ok_json(events_body(std::slice::from_ref(&feed_deleted), Some(42))),
        ),
        events_get(
            "project=LGT&limit=1&before=42",
            ok_json(events_body(std::slice::from_ref(&feed_added), Some(41))),
        ),
        log_get("1", 20, ok_json(log_body(&[deleted, added]))),
        events_get(
            "project=LGT&limit=20",
            ok_json(events_body(&[feed_deleted, feed_added, rowless], None)),
        ),
    ]);
    let log = |args: &[&str]| {
        let out = fx
            .cloud(&plain, &stub)
            .arg("log")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
        assert_eq!(stderr(&out), "");
        stdout(&out)
    };
    let line = "2026-12-21T10:01:00Z  -  task(1): decide\n";

    assert_eq!(log(&["1", "-n", "1"]), line);
    assert_eq!(log(&["-n", "1"]), line);
    assert_eq!(log(&["1"]), line);
    assert_eq!(
        log(&[]),
        format!("{line}2026-12-21T10:00:00Z  -  task(-): decide\n")
    );
    assert_eq!(stub.seen().len(), 6, "{:?}", stub.seen());
}

#[test]
fn cloud_log_project_pages_with_before() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let first = [
        event(
            45,
            "2026-12-21T10:03:00Z",
            "null",
            "project.state_updated",
            "{}",
            "null",
        ),
        event(
            44,
            "2026-12-21T10:02:00Z",
            "null",
            "task.updated",
            r#"{"steps_total":[0,1]}"#,
            "null",
        ),
    ];
    let comment = event(
        40,
        "2026-12-21T10:01:00Z",
        "null",
        "comment.added",
        r#"{"relations":{"added":[{"kind":"related","to":"0190f0a0-0000-7000-8000-000000000007","project_key":"LGT","local_id":"7","own":true}]}}"#,
        r#"{"local_id":"1","title":"Fix login"}"#,
    );
    // The purge event names its task but carries no row.
    let purged = event(
        39,
        "2026-12-21T10:00:00Z",
        "null",
        "history.purged",
        r#"{"target":"body","comment_id":null,"seqs":[]}"#,
        "null",
    )
    .replace(r#""task_id":null"#, r#""task_id":"t1""#);
    let related = event(
        38,
        "2026-12-21T09:59:00Z",
        "null",
        "task.updated",
        r#"{"relations":{"added":[{"kind":"relates","to":"0190f0a0-0000-7000-8000-000000000007","project_key":"LGT","local_id":"7","own":true}]}}"#,
        r#"{"local_id":"1","title":"Fix login"}"#,
    );
    let stub = Stub::start(vec![
        events_get(
            "project=LGT&limit=4",
            ok_json(events_body(&first, Some(41))),
        ),
        events_get(
            "project=LGT&limit=4&before=41",
            ok_json(events_body(&[comment, purged, related], None)),
        ),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["log", "-n", "4"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert_eq!(
        stdout(&out),
        "2026-12-21T10:03:00Z  -  yman: state\n\
         2026-12-21T10:01:00Z  -  task(1): comment\n\
         2026-12-21T10:00:00Z  -  task(-): history.purged\n\
         2026-12-21T09:59:00Z  -  task(1): set related=+7\n"
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(
        seen[0].path_and_query,
        "/api/sync/events?project=LGT&limit=4"
    );
    assert_eq!(
        seen[1].path_and_query,
        "/api/sync/events?project=LGT&limit=4&before=41"
    );
}

#[test]
fn cloud_log_project_zero_sends_nothing() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["log", "-n", "0"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[test]
fn cloud_log_prints_a_commit_entry_like_git() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let commit_entry = r#"{"at":"2026-12-21T09:00:00Z","actor_id":null,"actor_raw":null,"source":"git","kind":null,"changes":null,"seq":null,"commit":"2ce4b20aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","subject":"task(1): add \"X\""}"#;
    let stub = Stub::start(vec![log_get(
        "1",
        20,
        ok_json(log_body(&[commit_entry.to_string()])),
    )]);

    let out = fx.cloud(&plain, &stub).args(["log", "1"]).output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert_eq!(stdout(&out), "2ce4b20 task(1): add \"X\"\n");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

/// The time, the actor and the subject of a log line, split on the two
/// spaces the format puts between them.
fn log_fields(line: &str) -> (&str, &str, &str) {
    let (time, rest) = line.split_once("  ").expect("a time and the rest");
    let (actor, subject) = rest.split_once("  ").expect("an actor and a subject");
    (time, actor, subject)
}

/// Whether `line` begins `<YYYY-MM-DDTHH:MM:SSZ>  <actor>  `: the time at a
/// UTC second and an actor without whitespace. Checked byte by byte; the
/// tests carry no regex crate.
fn date_prefix_ok(line: &str) -> bool {
    let bytes = line.as_bytes();
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let fixed = bytes.len() > 22
        && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
            .into_iter()
            .all(digit)
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'Z'
        && bytes[20] == b' '
        && bytes[21] == b' ';
    if !fixed {
        return false;
    }
    // `\S+` then two spaces: the actor is the first run after byte 21.
    let rest = &bytes[22..];
    let Some(end) = rest.iter().position(u8::is_ascii_whitespace) else {
        return false;
    };
    end > 0 && rest.get(end) == Some(&b' ') && rest.get(end + 1) == Some(&b' ')
}

#[test]
fn cloud_key_check_log_order_and_dates() {
    // The log's key check: the task log and the feed keep the server's
    // newest-first order, across pages too, the task log's order is git
    // mode's for the same history, and every time prints in UTC at second
    // precision: truncated, never rounded, whatever offset the server sent.
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "A"]).assert().success();
    fx.yman(&fx.a).args(["start", "1"]).assert().success();
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    let git = fx.yman(&fx.a).args(["log", "1"]).output().unwrap();
    assert_eq!(git.status.code(), Some(0), "{}", stderr(&git));
    let git_subjects: Vec<String> = stdout(&git)
        .lines()
        .map(|line| {
            line.split_once(' ')
                .expect("hash and subject")
                .1
                .to_string()
        })
        .collect();
    assert_eq!(git_subjects.len(), 3, "{git_subjects:?}");

    // (a) The task log: the same three writes, newest first, each `at` in a
    // different offset or with a fraction, so only a UTC conversion at second
    // precision gives the times asserted below.
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let entries = [
        entry_raw(
            "2026-12-21T12:00:02.900+03:00",
            "null",
            r#""claude""#,
            r#""task.updated""#,
            r#"{"status":["doing","done"]}"#,
        ),
        entry_raw(
            "2026-12-21T09:00:01Z",
            "null",
            r#""claude""#,
            r#""task.updated""#,
            r#"{"status":["todo","doing"]}"#,
        ),
        entry_raw(
            "2026-12-20T23:30:00-01:00",
            "null",
            r#""claude""#,
            r#""task.created""#,
            "{}",
        ),
    ];
    let detail = detail_json(server_row("1", "LGT", "A", "done", 2, "feature", "2.1.a"));
    let stub = Stub::start(vec![
        log_get("1", 20, ok_json(log_body(&entries))),
        title_get("1", detail_reply(detail)),
    ]);

    let out = fx.cloud(&plain, &stub).args(["log", "1"]).output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    let printed = stdout(&out);
    let task_lines: Vec<&str> = printed.lines().collect();
    assert_eq!(task_lines.len(), 3, "{task_lines:?}");
    let times: Vec<&str> = task_lines.iter().map(|line| log_fields(line).0).collect();
    assert_eq!(
        times,
        [
            "2026-12-21T09:00:02Z",
            "2026-12-21T09:00:01Z",
            "2026-12-21T00:30:00Z"
        ],
        "{task_lines:?}"
    );
    let subjects: Vec<String> = task_lines
        .iter()
        .map(|line| log_fields(line).2.to_string())
        .collect();
    assert_eq!(subjects, git_subjects);
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[1].path_and_query, "/api/tasks/get?task=1&project=LGT");

    // (b) The feed: two pages of two events, each event a distinct time in
    // its seq's order, so the four lines must follow seqs 50, 49, 48, 47.
    let item = |seq: i64, at: &str| {
        event(
            seq,
            at,
            "null",
            "comment.added",
            "{}",
            r#"{"local_id":"1","title":"T"}"#,
        )
    };
    let first = [
        item(50, "2026-12-21T08:04:00Z"),
        item(49, "2026-12-21T08:03:00Z"),
    ];
    let second = [
        item(48, "2026-12-21T08:02:00Z"),
        item(47, "2026-12-21T08:01:00Z"),
    ];
    let stub = Stub::start(vec![
        events_get(
            "project=LGT&limit=4",
            ok_json(events_body(&first, Some(41))),
        ),
        events_get(
            "project=LGT&limit=4&before=41",
            ok_json(events_body(&second, None)),
        ),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["log", "-n", "4"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    let printed = stdout(&out);
    let feed_lines: Vec<&str> = printed.lines().collect();
    assert_eq!(feed_lines.len(), 4, "{feed_lines:?}");
    let times: Vec<&str> = feed_lines.iter().map(|line| log_fields(line).0).collect();
    assert_eq!(
        times,
        [
            "2026-12-21T08:04:00Z",
            "2026-12-21T08:03:00Z",
            "2026-12-21T08:02:00Z",
            "2026-12-21T08:01:00Z"
        ],
        "{feed_lines:?}"
    );
    assert!(times.windows(2).all(|pair| pair[0] > pair[1]), "{times:?}");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(
        seen[0].path_and_query,
        "/api/sync/events?project=LGT&limit=4"
    );
    assert_eq!(
        seen[1].path_and_query,
        "/api/sync/events?project=LGT&limit=4&before=41"
    );

    // (c) Every line of both parts: a UTC second, an actor, two spaces.
    for line in task_lines.iter().chain(&feed_lines) {
        assert!(date_prefix_ok(line), "{line}");
    }
}

/// One `POST /api/tasks/attachments/upload` to task `id`; `more` is what
/// follows the task and the project in the query.
fn attach_post(id: &str, more: &str, reply: Reply) -> Exchange {
    Exchange::new(
        "POST",
        &format!("/api/tasks/attachments/upload?task={id}&project=LGT{more}"),
        reply,
    )
}

/// One `POST /api/tasks/attachments/delete` with `reply`.
fn attachment_delete(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/tasks/attachments/delete", reply)
}

/// One `GET /api/tasks/attachments/download` of the attachment whose name is
/// `encoded` in the query.
fn attachment_get(id: &str, encoded: &str, reply: Reply) -> Exchange {
    Exchange::new(
        "GET",
        &format!("/api/tasks/attachments/download?task={id}&project=LGT&name={encoded}"),
        reply,
    )
}

/// A `200` raw file answer, served with its content type.
fn file_reply(body: Vec<u8>) -> Reply {
    Reply::Bytes {
        status: 200,
        headers: vec![(
            "Content-Type".to_string(),
            "application/octet-stream".to_string(),
        )],
        body,
    }
}

/// A `200 {items, notes}` answer: one full attachment object per name,
/// in that order; `notes` is the array's contents.
fn uploaded(names: &[&str], notes: &str) -> Reply {
    let attachments: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            format!(
                r#"{{"id":"0190f0a0-0000-7000-8000-0000000000{i:02}","task_id":"0190f0a0-0000-7000-8000-000000000001","name":"{name}","size":1,"mime":"application/octet-stream","sha256":"00","added_at":"2026-12-21T10:00:00Z","added_by":null,"added_by_raw":null}}"#
            )
        })
        .collect();
    Reply::Json {
        status: 200,
        headers: vec![],
        body: format!(
            r#"{{"items":[{}],"notes":[{notes}]}}"#,
            attachments.join(",")
        ),
    }
}

/// The `200 {}` answer of a write with nothing to report.
fn no_content() -> Reply {
    Reply::Json {
        status: 200,
        headers: vec![],
        body: "{}".to_string(),
    }
}

/// `GET /api/server/meta` naming the server's upload limit.
fn meta_limit(max: u64) -> Exchange {
    Exchange::new(
        "GET",
        "/api/server/meta",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: format!(r#"{{"server_version":"0.4.0","max_upload_bytes":{max}}}"#),
        },
    )
}

/// A `200` detail for task 1 `Fix login` in folder `5.1.fix-login`, holding
/// `names` as its attachments in that order.
fn detail_with(names: &[&str]) -> Reply {
    let row = server_row(
        "1",
        "LGT",
        "Fix login",
        "todo",
        5,
        "feature",
        "5.1.fix-login",
    );
    let mut body = detail_json(row);
    if !names.is_empty() {
        let attachments: Vec<String> = names
            .iter()
            .map(|name| {
                format!(
                    r#"{{"id":"a1","task_id":"t","name":"{name}","size":1,"mime":"application/octet-stream","sha256":"00","added_at":"2026-12-21T10:00:00Z","added_by":null,"added_by_raw":null}}"#
                )
            })
            .collect();
        body = body.replace(
            r#""attachments":[]"#,
            &format!(r#""attachments":[{}]"#, attachments.join(",")),
        );
    }
    detail_reply(body)
}

/// The multipart body the client must send, written independently of
/// `src/cloud/attach.rs`.
fn expected_multipart(boundary: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, bytes) in files {
        out.extend_from_slice(b"--");
        out.extend_from_slice(boundary.as_bytes());
        out.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"file\"; filename=\"");
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(b"\"\r\nContent-Type: application/octet-stream\r\n\r\n");
        out.extend_from_slice(bytes);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"--");
    out.extend_from_slice(boundary.as_bytes());
    out.extend_from_slice(b"--\r\n");
    out
}

/// The `boundary=` parameter of a multipart `Content-Type` header.
fn multipart_boundary(content_type: &str) -> &str {
    content_type
        .strip_prefix("multipart/form-data; boundary=")
        .unwrap_or_else(|| panic!("content type {content_type}"))
}

/// The `content-type` header the stub recorded.
fn sent_content_type(request: &common::stub::Seen) -> String {
    request
        .headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .map(|(_, value)| value.clone())
        .expect("Content-Type header")
}

/// The first index of `needle` in `haystack`.
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The bytes of the `file` part for `name` in a multipart body: between the
/// first `\r\n\r\n` after its `filename` and the closing delimiter. Parsed
/// from the body alone, independently of `src/cloud/attach.rs`.
fn multipart_part(body: &[u8], boundary: &str, name: &str) -> Vec<u8> {
    let filename = format!("filename=\"{name}\"");
    let at = find_bytes(body, filename.as_bytes()).expect("filename in the body");
    let after = at + filename.len();
    let start = after + find_bytes(&body[after..], b"\r\n\r\n").expect("part headers end") + 4;
    let close = format!("\r\n--{boundary}--\r\n");
    let len = find_bytes(&body[start..], close.as_bytes()).expect("closing delimiter");
    body[start..start + len].to_vec()
}

#[test]
fn cloud_comment_parity() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let git = fx
        .yman(&fx.a)
        .args(["comment", "1", "-m", " first "])
        .output()
        .unwrap();
    let stub = Stub::start(vec![comment_post(comment_created("first"))]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["comment", "1", "-m", " first "])
        .output()
        .unwrap();

    assert_eq!(cloud.status.code(), Some(0), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(stdout(&cloud), "commented on 1\n");
    assert_eq!(stderr(&cloud), stderr(&git));
    assert_eq!(stderr(&cloud), "");

    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/tasks/comments/create");
    assert_eq!(
        seen[0].body,
        br#"{"task":"1","project":"LGT","body_md":"first"}"#.to_vec()
    );
    assert_key_format(&sent_key(&seen[0]));
}

#[test]
fn cloud_comment_reads_stdin() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![comment_post(comment_created("from stdin"))]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["comment", "14"])
        .write_stdin("from stdin\n")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "commented on 14\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        seen[0].body,
        br#"{"task":"14","project":"LGT","body_md":"from stdin"}"#.to_vec()
    );
}

#[test]
fn cloud_comment_pure_refusals_send_nothing() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    for argv in [
        &["comment", "1", "-m", "  "][..],
        &["comment", "1"][..],
        &["comment", "", "-m", "x"][..],
    ] {
        let stub = Stub::start(vec![]);
        let cloud = fx
            .cloud(&plain, &stub)
            .args(argv)
            .write_stdin("")
            .output()
            .unwrap();
        let git = fx.yman(&fx.a).args(argv).write_stdin("").output().unwrap();
        assert_eq!(
            cloud.status.code(),
            git.status.code(),
            "{argv:?}: cloud {:?} vs git {:?}",
            stderr(&cloud),
            stderr(&git)
        );
        assert_eq!(stderr(&cloud), stderr(&git), "{argv:?}");
        assert_eq!(stdout(&cloud), "", "{argv:?}");
        assert!(stub.seen().is_empty(), "{argv:?}: {:?}", stub.seen());
    }

    // Cloud-only: no editor and no terminal is git's refusal, before any
    // request and before any temp file.
    let tmpdir = fx.tmp.path().join("comment-refusal-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![]);
    let out = fx
        .cloud(&plain, &stub)
        .env("VISUAL", "")
        .env("EDITOR", "")
        .env("TMPDIR", &tmpdir)
        .args(["comment", "1", "-e"])
        .write_stdin("")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: no terminal for vi; set $EDITOR, or use -m\n"
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_comment_edit_posts_the_text() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("comment-edit-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let editor = fx.editor_writing("comment-edit", "  my comment\n");
    let stub = Stub::start(vec![
        task_get("14", edit_detail("14", "Fix login", "old", 7)),
        comment_post(comment_created("my comment")),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["comment", "14", "-e"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "commented on 14\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].path_and_query, "/api/tasks/get?task=14&project=LGT");
    assert_eq!(seen[1].method, "POST");
    assert_eq!(
        seen[1].body,
        br#"{"task":"14","project":"LGT","body_md":"my comment"}"#.to_vec()
    );
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_comment_edit_unknown_id_exits_4() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("comment-unknown-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![task_get("9", not_found("9"))]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", "true")
        .env("TMPDIR", &tmpdir)
        .args(["comment", "9", "-e"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: task 9 not found\n");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_comment_edit_editor_failure_matches_git() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("comment-editor-fail-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![task_get(
        "14",
        edit_detail("14", "Fix login", "old", 7),
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", "false")
        .env("TMPDIR", &tmpdir)
        .args(["comment", "14", "-e"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: editor exited with status 1; comment not added\n"
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
    assert!(temp_files(&tmpdir).is_empty());

    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let git = fx
        .yman(&fx.a)
        .env("EDITOR", "false")
        .args(["comment", "1", "-e"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(1), "{}", stderr(&git));
    assert_eq!(stderr(&git), stderr(&out));
}

#[test]
fn cloud_comment_edit_empty_text() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("comment-empty-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let removed = fx.script("comment-remove", "rm \"$1\"\n");

    for editor in [None, Some(removed)] {
        let stub = Stub::start(vec![task_get(
            "14",
            edit_detail("14", "Fix login", "old", 7),
        )]);
        let mut cmd = fx.cloud(&plain, &stub);
        cmd.env("TMPDIR", &tmpdir).args(["comment", "14", "-e"]);
        match editor {
            Some(ref script) => {
                cmd.env("EDITOR", script);
            }
            None => {
                cmd.env("EDITOR", "true");
            }
        }
        let out = cmd.output().unwrap();

        assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
        assert_eq!(stdout(&out), "");
        assert_eq!(stderr(&out), "error: empty comment\n");
        assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
        assert!(temp_files(&tmpdir).is_empty());
    }
}

#[test]
fn cloud_comment_edit_unreadable_text_is_kept() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("comment-unreadable-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let editor = fx.script("comment-unreadable", "printf '\\377' > \"$1\"\n");
    let stub = Stub::start(vec![task_get(
        "14",
        edit_detail("14", "Fix login", "old", 7),
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["comment", "14", "-e"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let kept = temp_files(&tmpdir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(kept[0].starts_with("yman-comment-14-"), "{}", kept[0]);
    let path = tmpdir.join(&kept[0]);
    assert_eq!(std::fs::read(&path).unwrap(), vec![0xff]);
    assert_eq!(
        stderr(&out),
        format!(
            "error: cannot read the comment from {}: stream did not contain valid UTF-8; the file is kept\n",
            path.display()
        )
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_comment_server_refusals() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        comment_post(not_found("99")),
        comment_post(invalid("body_md", "too_long")),
    ]);

    let git = fx
        .yman(&fx.a)
        .args(["comment", "99", "-m", "x"])
        .output()
        .unwrap();
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["comment", "99", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(cloud.status.code(), git.status.code(), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), "");
    assert_eq!(stderr(&cloud), stderr(&git));
    assert_eq!(stderr(&cloud), "error: task 99 not found\n");

    let long = fx
        .cloud(&plain, &stub)
        .args(["comment", "14", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(long.status.code(), Some(1), "{}", stderr(&long));
    assert_eq!(stdout(&long), "");
    assert_eq!(stderr(&long), "error: comment is longer than 256 KB\n");
}

#[test]
fn cloud_comment_retry_and_exit_5() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let stub = Stub::start(vec![
        comment_post(Reply::Close),
        comment_post(comment_created("x")),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["comment", "14", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "commented on 14\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let first = sent_key(&seen[0]);
    assert_key_format(&first);
    assert_eq!(sent_key(&seen[1]), first);

    let stub = Stub::start(vec![comment_post(Reply::Close), comment_post(Reply::Close)]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["comment", "14", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).starts_with("error: cannot reach "),
        "{}",
        stderr(&out)
    );

    let stub = Stub::start(vec![comment_post(Reply::Json {
        status: 503,
        headers: vec![],
        body: problem_body("request.unavailable", "{}"),
    })]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["comment", "14", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), failed_line(&stub.url(), 503));
}

#[test]
fn cloud_rm_force_parity() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .args(["add", "B", "--relate", "1"])
        .assert()
        .success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let git = fx.yman(&fx.a).args(["rm", "1", "-f"]).output().unwrap();
    let stub = Stub::start(vec![task_delete(removed(&format!(
        r#"{{"level":"note","code":"references_dropped","message":"dropped 1 reference(s) to 1","tasks":["{UUID_A}"]}}"#
    )))]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["rm", "1", "-f"])
        .output()
        .unwrap();

    assert_eq!(cloud.status.code(), Some(0), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(stdout(&cloud), "removed 1\n");
    assert_eq!(stderr(&cloud), stderr(&git));
    assert_eq!(stderr(&cloud), "note: dropped 1 reference(s) to 1\n");

    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/tasks/delete");
    assert_eq!(seen[0].body, br#"{"task":"1","project":"LGT"}"#.to_vec());
    assert_key_format(&sent_key(&seen[0]));
}

/// Cloud `rm` prints the server's notes before `removed <id>`, git mode's
/// order. The other scenarios capture the streams separately, so this one
/// merges them with `2>&1` to pin the order.
#[cfg(unix)]
#[test]
fn cloud_rm_prints_notes_before_removed() {
    use std::process::Command;

    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![task_delete(removed(&format!(
        r#"{{"level":"note","code":"references_dropped","message":"dropped 1 reference(s) to 14","tasks":["{UUID_A}"]}}"#
    )))]);

    let mut cmd = Command::new("sh");
    cmd.current_dir(&plain)
        .arg("-c")
        .arg("exec \"$0\" \"$@\" 2>&1")
        .arg(env!("CARGO_BIN_EXE_yman"))
        .args(["rm", "14", "-f"]);
    fx.sandbox(&mut cmd);
    cmd.env("YMAN_URL", stub.url())
        .env("YMAN_PROJECT", "LGT")
        .env("YMAN_TOKEN", "yms_test");
    let out = cmd.output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "note: dropped 1 reference(s) to 14\nremoved 14\n"
    );
}

#[test]
fn cloud_rm_missing_task_exits_4_like_git() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "T"]).assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let git_read = fx.yman(&fx.a).args(["rm", "99"]).output().unwrap();
    let git_force = fx.yman(&fx.a).args(["rm", "99", "-f"]).output().unwrap();
    for git in [&git_read, &git_force] {
        assert_eq!(git.status.code(), Some(4), "{}", stderr(git));
        assert_eq!(stdout(git), "");
        assert_eq!(stderr(git), "error: task 99 not found\n");
    }

    let stub = Stub::start(vec![
        task_get("99", not_found("99")),
        task_delete(not_found("99")),
    ]);
    let read = fx
        .cloud(&plain, &stub)
        .args(["rm", "99"])
        .write_stdin("")
        .output()
        .unwrap();
    assert_eq!(read.status.code(), Some(4), "{}", stderr(&read));
    assert_eq!(stdout(&read), "");
    assert_eq!(stderr(&read), stderr(&git_read));

    let force = fx
        .cloud(&plain, &stub)
        .args(["rm", "99", "-f"])
        .output()
        .unwrap();
    assert_eq!(force.status.code(), Some(4), "{}", stderr(&force));
    assert_eq!(stdout(&force), "");
    assert_eq!(stderr(&force), stderr(&git_force));

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[1].method, "POST");
}

#[test]
fn cloud_rm_without_force_off_a_terminal_refuses_after_the_read() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let git = fx
        .yman(&fx.a)
        .args(["rm", "1"])
        .write_stdin("")
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(1), "{}", stderr(&git));
    assert_eq!(stderr(&git), "error: refusing to remove without -f\n");

    let detail = detail_json(server_row(
        "14",
        "LGT",
        "Fix login",
        "todo",
        2,
        "bug",
        "todo/2.14.fix-login",
    ));
    let stub = Stub::start(vec![task_get("14", detail_reply(detail))]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["rm", "14"])
        .write_stdin("")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), git.status.code(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), stderr(&git));
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
}

#[test]
fn cloud_rm_names_a_moved_task() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let detail = detail_json(server_row(
        "3",
        "OPS",
        "Fix login",
        "todo",
        2,
        "bug",
        "todo/2.3.t",
    ));
    let stub = Stub::start(vec![task_get("14", detail_reply(detail))]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["rm", "14"])
        .write_stdin("")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "note: 14 moved to OPS-3\nerror: refusing to remove without -f\n"
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
}

#[test]
fn cloud_rm_retry_keeps_the_key() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let stub = Stub::start(vec![task_delete(Reply::Close), task_delete(removed(""))]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["rm", "14", "-f"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "removed 14\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let first = sent_key(&seen[0]);
    assert_key_format(&first);
    assert_eq!(sent_key(&seen[1]), first);

    let stub = Stub::start(vec![task_delete(Reply::Json {
        status: 503,
        headers: vec![],
        body: problem_body("request.unavailable", "{}"),
    })]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["rm", "14", "-f"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), failed_line(&stub.url(), 503));
}

#[test]
fn cloud_rm_empty_id_sends_nothing() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    for argv in [&["rm", ""][..], &["rm", "", "-f"][..]] {
        let stub = Stub::start(vec![]);
        let cloud = fx
            .cloud(&plain, &stub)
            .args(argv)
            .write_stdin("")
            .output()
            .unwrap();
        let git = fx.yman(&fx.a).args(argv).write_stdin("").output().unwrap();
        assert_eq!(
            cloud.status.code(),
            git.status.code(),
            "{argv:?}: cloud {:?} vs git {:?}",
            stderr(&cloud),
            stderr(&git)
        );
        assert_eq!(stderr(&cloud), stderr(&git), "{argv:?}");
        assert_eq!(stderr(&cloud), "error: task  not found\n", "{argv:?}");
        assert_eq!(stdout(&cloud), "", "{argv:?}");
        assert!(stub.seen().is_empty(), "{argv:?}: {:?}", stub.seen());
    }
}

#[test]
fn cloud_tags_rename_prints_a_line_per_task() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        tags_rename_post(tags_edited(&["2", "10", "1"], &["10"])),
        tags_rename_post(tags_edited(&["4"], &[])),
        tags_rename_post(tags_edited(&[], &[])),
    ]);

    let many = fx
        .cloud(&plain, &stub)
        .args(["tags", "rename", "UI", "Frontend"])
        .output()
        .unwrap();
    assert_eq!(many.status.code(), Some(0), "{}", stderr(&many));
    // The server's order; task 10 carried `frontend` before the rename.
    assert_eq!(
        stdout(&many),
        "2: tags +frontend -ui\n10: tags -ui\n1: tags +frontend -ui\n"
    );
    assert_eq!(stderr(&many), "");

    let one = fx
        .cloud(&plain, &stub)
        .args(["tags", "rename", "UI", "Frontend"])
        .output()
        .unwrap();
    assert_eq!(one.status.code(), Some(0), "{}", stderr(&one));
    assert_eq!(stdout(&one), "4: tags +frontend -ui\n");
    assert_eq!(stderr(&one), "");

    let none = fx
        .cloud(&plain, &stub)
        .args(["tags", "rename", "UI", "Frontend"])
        .output()
        .unwrap();
    assert_eq!(none.status.code(), Some(0), "{}", stderr(&none));
    assert_eq!(stdout(&none), "no changes\n");
    assert_eq!(stderr(&none), "");

    let seen = stub.seen();
    assert_eq!(seen.len(), 3, "{seen:?}");
    for request in &seen {
        assert_eq!(request.method, "POST");
        assert_eq!(request.path_and_query, "/api/projects/tags/rename");
        assert_eq!(
            request.body,
            br#"{"project":"LGT","from":"ui","to":"frontend"}"#.to_vec()
        );
    }
    assert_key_format(&sent_key(&seen[0]));
}

#[test]
fn cloud_tags_edit_answer_without_a_field_is_unexpected() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let rename: &[&str] = &["tags", "rename", "ui", "frontend"];
    let remove: &[&str] = &["tags", "rm", "ui", "-f"];
    for (argv, body) in [
        (rename, r#"{"items":["1"],"already_tagged":[]}"#),
        (rename, r#"{"tasks":1,"already_tagged":[]}"#),
        (rename, r#"{"tasks":1,"items":["1"]}"#),
        (remove, r#"{"items":["1"]}"#),
        (remove, r#"{"tasks":1}"#),
    ] {
        let post = if argv == rename {
            tags_rename_post
        } else {
            tags_remove_post
        };
        let stub = Stub::start(vec![post(ok_json(body.into()))]);
        let out = fx.cloud(&plain, &stub).args(argv).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{body}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{body}");
        assert_eq!(
            stderr(&out),
            format!(
                "error: unexpected answer from {}; the server may be newer than this yman\n",
                stub.url()
            ),
            "{body}"
        );
    }
}

#[test]
fn cloud_tags_pure_refusals_send_nothing() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    for argv in [
        &["tags", "rename", "UI", "ui"][..],
        &["tags", "rename", "a b", "c"][..],
        &["tags", "rm", ""][..],
    ] {
        let stub = Stub::start(vec![]);
        let cloud = fx.cloud(&plain, &stub).args(argv).output().unwrap();
        let git = fx.yman(&fx.a).args(argv).output().unwrap();
        assert_eq!(
            cloud.status.code(),
            git.status.code(),
            "{argv:?}: cloud {:?} vs git {:?}",
            stderr(&cloud),
            stderr(&git)
        );
        assert_eq!(stdout(&cloud), stdout(&git), "{argv:?}");
        assert_eq!(stderr(&cloud), stderr(&git), "{argv:?}");
        assert!(stub.seen().is_empty(), "{argv:?}: {:?}", stub.seen());
    }

    let stub = Stub::start(vec![]);
    let equal = fx
        .cloud(&plain, &stub)
        .args(["tags", "rename", "UI", "ui"])
        .output()
        .unwrap();
    assert_eq!(equal.status.code(), Some(0), "{}", stderr(&equal));
    assert_eq!(stdout(&equal), "no changes\n");
    assert_eq!(stderr(&equal), "");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[test]
fn cloud_tags_rm_force_prints_a_line_per_task() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![tags_remove_post(tags_edited(&["3", "1"], &[]))]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["tags", "rm", "UI", "-f"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "3: tags -ui\n1: tags -ui\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/projects/tags/remove");
    assert_eq!(seen[0].body, br#"{"project":"LGT","tag":"ui"}"#.to_vec());
    assert_key_format(&sent_key(&seen[0]));
}

#[test]
fn cloud_tags_rm_without_force_off_a_terminal_refuses_after_the_read() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "A", "-t", "ui"])
        .assert()
        .success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![tags_get(Reply::Json {
        status: 200,
        headers: vec![],
        body: r#"{"items":[{"tag":"ui","tasks":1}]}"#.into(),
    })]);

    let cloud = fx
        .cloud(&plain, &stub)
        .args(["tags", "rm", "ui"])
        .write_stdin("")
        .output()
        .unwrap();
    let git = fx
        .yman(&fx.a)
        .args(["tags", "rm", "ui"])
        .write_stdin("")
        .output()
        .unwrap();

    assert_eq!(cloud.status.code(), git.status.code(), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), "");
    assert_eq!(stderr(&cloud), stderr(&git));
    assert_eq!(stderr(&cloud), "error: refusing to remove without -f\n");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(
        seen[0].path_and_query,
        "/api/projects/tags/list?project=LGT"
    );
}

#[test]
fn cloud_tags_rm_absent_tag_is_no_changes() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "A", "-t", "api"])
        .assert()
        .success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![tags_get(Reply::Json {
        status: 200,
        headers: vec![],
        body: r#"{"items":[{"tag":"api","tasks":2}]}"#.into(),
    })]);

    let cloud = fx
        .cloud(&plain, &stub)
        .args(["tags", "rm", "ui"])
        .write_stdin("")
        .output()
        .unwrap();
    let git = fx
        .yman(&fx.a)
        .args(["tags", "rm", "ui"])
        .write_stdin("")
        .output()
        .unwrap();

    assert_eq!(cloud.status.code(), Some(0), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(stdout(&cloud), "no changes\n");
    assert_eq!(stderr(&cloud), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
}

#[test]
fn cloud_state_set_parity() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        state_put(state_view("x")),
        state_put(state_view("from stdin")),
    ]);

    let git = fx
        .yman(&fx.a)
        .args(["state", "set", "-m", " x "])
        .output()
        .unwrap();
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["state", "set", "-m", " x "])
        .output()
        .unwrap();
    assert_eq!(cloud.status.code(), Some(0), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(stdout(&cloud), "state updated\n");
    assert_eq!(stderr(&cloud), "");

    let stdin = fx
        .cloud(&plain, &stub)
        .args(["state", "set", "--body-file", "-"])
        .write_stdin("from stdin\n")
        .output()
        .unwrap();
    assert_eq!(stdin.status.code(), Some(0), "{}", stderr(&stdin));
    assert_eq!(stdout(&stdin), "state updated\n");
    assert_eq!(stderr(&stdin), "");

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/projects/state/update");
    assert_eq!(
        seen[0].body,
        br#"{"project":"LGT","state_md":"x"}"#.to_vec()
    );
    assert_eq!(
        seen[1].body,
        br#"{"project":"LGT","state_md":"from stdin"}"#.to_vec()
    );
    assert_key_format(&sent_key(&seen[0]));
}

#[test]
fn cloud_state_set_refusals() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let stub = Stub::start(vec![]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["state", "set", "-m", "  "])
        .output()
        .unwrap();
    let git = fx
        .yman(&fx.a)
        .args(["state", "set", "-m", "  "])
        .output()
        .unwrap();
    assert_eq!(cloud.status.code(), git.status.code(), "{}", stderr(&cloud));
    assert_eq!(cloud.status.code(), Some(1));
    assert_eq!(stdout(&cloud), "");
    assert_eq!(stderr(&cloud), stderr(&git));
    assert_eq!(stderr(&cloud), "error: empty state\n");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());

    let stub = Stub::start(vec![state_put(invalid("state_md", "too_long"))]);
    let long = fx
        .cloud(&plain, &stub)
        .args(["state", "set", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(long.status.code(), Some(1), "{}", stderr(&long));
    assert_eq!(stdout(&long), "");
    assert_eq!(stderr(&long), "error: state_md: too_long\n");
}

#[test]
fn cloud_tags_and_state_retry_and_exit_5() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let stub = Stub::start(vec![
        tags_rename_post(Reply::Close),
        tags_rename_post(tags_edited(&["1"], &[])),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["tags", "rename", "a", "b"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "1: tags +b -a\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let first = sent_key(&seen[0]);
    assert_key_format(&first);
    assert_eq!(sent_key(&seen[1]), first);

    let stub = Stub::start(vec![state_put(Reply::Json {
        status: 503,
        headers: vec![],
        body: problem_body("request.unavailable", "{}"),
    })]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["state", "set", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), failed_line(&stub.url(), 503));
}

#[test]
fn cloud_key_check_every_write_keeps_one_key_per_call() {
    // The shared write scope's key check. A write whose first attempt dies
    // before any response is retried once with the same Idempotency-Key, so
    // the server sees one logical write; a second call mints a new key, so a
    // replay is never answered with the previous write. Every cloud write of
    // slices 16-20 is a row; a row's reads run once, before the write.
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("shot.png"), b"png\n").unwrap();
    let edit_tmp = fx.tmp.path().join("edit-key-tmp");
    std::fs::create_dir_all(&edit_tmp).unwrap();
    let edit_editor = fx.editor_writing("ed-key", "# x\n\nbody\n");
    let bulk_changes = [DONE_CHANGES.to_string(), DONE_CHANGES.to_string()];
    let rows: Vec<(&[&str], Vec<Exchange>, Exchange)> = vec![
        (
            &["add", "T"],
            vec![],
            post_add(created("15", "todo/2.15.fix-login")),
        ),
        (
            &["add", "-e", "T"],
            vec![],
            post_add(created("15", "todo/2.15.fix-login")),
        ),
        (
            &["set", "14", "--title", "x"],
            vec![],
            patch(patched(r#"{"title":["Old","x"]}"#, false, "")),
        ),
        (
            &["edit", "14"],
            vec![task_get("14", edit_detail("14", "Old", "old", 3))],
            patch(patched(
                r#"{"title":["Old","x"],"body_md":[null,null]}"#,
                false,
                "",
            )),
        ),
        (
            &["done", "14"],
            vec![],
            verb_post("done", patched(DONE_CHANGES, false, "")),
        ),
        (
            &["done", "14", "15"],
            vec![],
            bulk_post(bulk_answer(
                &[set_row("14"), set_row("15")],
                &bulk_changes,
                "",
                None,
            )),
        ),
        (
            &["comment", "14", "-m", "x"],
            vec![],
            comment_post(comment_created("x")),
        ),
        (
            &["comment", "14", "-e"],
            vec![task_get("14", edit_detail("14", "Old", "old", 3))],
            comment_post(comment_created("x")),
        ),
        (&["rm", "14", "-f"], vec![], task_delete(removed(""))),
        (
            &["tags", "rename", "a", "b"],
            vec![],
            tags_rename_post(tags_edited(&["1"], &[])),
        ),
        (
            &["tags", "rm", "a", "-f"],
            vec![],
            tags_remove_post(tags_edited(&["1", "2"], &[])),
        ),
        (
            &["state", "set", "-m", "x"],
            vec![],
            state_put(state_view("x")),
        ),
        (
            &["attach", "14", "shot.png"],
            vec![task_get("14", detail_with(&[]))],
            attach_post("14", "", uploaded(&["shot.png"], "")),
        ),
        (
            &["detach", "14", "a.png"],
            vec![task_get("14", detail_with(&["a.png"]))],
            attachment_delete(no_content()),
        ),
    ];

    let mut first_keys = Vec::new();
    for (argv, reads, success) in rows {
        // The first attempt is read and dropped without an answer: the retry
        // case. The second stub answers the same write once.
        let reads_len = reads.len();
        let mut reset = success.clone();
        reset.reply = Reply::Close;
        let mut retried_script = reads.clone();
        retried_script.push(reset);
        retried_script.push(success.clone());
        let retried = Stub::start(retried_script);
        let mut once_script = reads;
        once_script.push(success);
        let once = Stub::start(once_script);

        let out = fx
            .cloud(&plain, &retried)
            .env("EDITOR", &edit_editor)
            .env("TMPDIR", &edit_tmp)
            .args(argv)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{argv:?}: {}", stderr(&out));
        assert_eq!(stderr(&out), "", "{argv:?}");
        let seen = retried.seen();
        assert_eq!(seen.len(), reads_len + 2, "{argv:?}: {seen:?}");
        let first = sent_key(&seen[reads_len]);
        assert_key_format(&first);
        assert_eq!(sent_key(&seen[reads_len + 1]), first, "{argv:?}");
        // The retry resends the very same bytes: a rebuilt body (a fresh
        // multipart boundary, say) would be a different write under one key.
        assert_eq!(seen[reads_len].body, seen[reads_len + 1].body, "{argv:?}");
        first_keys.push(first);

        let plain_out = fx
            .cloud(&plain, &once)
            .env("EDITOR", &edit_editor)
            .env("TMPDIR", &edit_tmp)
            .args(argv)
            .output()
            .unwrap();
        assert_eq!(
            plain_out.status.code(),
            Some(0),
            "{argv:?}: {}",
            stderr(&plain_out)
        );
        assert_eq!(stdout(&out), stdout(&plain_out), "{argv:?}");
    }

    // A new call never reuses the key of an earlier one.
    for (i, key) in first_keys.iter().enumerate() {
        for other in &first_keys[i + 1..] {
            assert_ne!(key, other, "{key}");
        }
    }
}

#[test]
fn cloud_attach_parity() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    std::fs::write(fx.a.join("shot.png"), b"png\n").unwrap();

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("shot.png"), b"png\n").unwrap();

    let git = fx
        .yman(&fx.a)
        .args(["attach", "1", "shot.png"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(0), "{}", stderr(&git));
    assert_eq!(stderr(&git), "");

    let stub = Stub::start(vec![
        task_get("1", detail_with(&[])),
        attach_post("1", "", uploaded(&["shot.png"], "")),
    ]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "shot.png"])
        .output()
        .unwrap();

    // The request line first: without `-f` it carries no `replace`.
    assert_eq!(
        stub.seen()[1].path_and_query,
        "/api/tasks/attachments/upload?task=1&project=LGT"
    );
    assert_eq!(cloud.status.code(), Some(0), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(
        stdout(&cloud),
        "attached shot.png -> 5.1.fix-login/f/shot.png\n"
    );
    assert_eq!(stderr(&cloud), "");

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[1].method, "POST");
}

#[test]
fn cloud_attach_sends_the_exact_bytes() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let binary: &[u8] = b"start\r\n--not-a-boundary\0\xff\r\n";
    let text: &[u8] = b"line one\nline two\n";
    std::fs::write(plain.join("shot.bin"), binary).unwrap();
    std::fs::write(plain.join("note.txt"), text).unwrap();

    let stub = Stub::start(vec![
        task_get("1", detail_with(&[])),
        attach_post("1", "", uploaded(&["shot.bin", "note.txt"], "")),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "shot.bin", "note.txt"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "attached shot.bin -> 5.1.fix-login/f/shot.bin\n\
         attached note.txt -> 5.1.fix-login/f/note.txt\n"
    );
    assert_eq!(stderr(&out), "");

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let content_type = sent_content_type(&seen[1]);
    let boundary = multipart_boundary(&content_type);
    assert_eq!(boundary.len(), 5 + 32, "{boundary}");
    assert!(
        boundary.starts_with("yman-")
            && boundary[5..]
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "{boundary}"
    );
    assert_eq!(
        seen[1].body,
        expected_multipart(boundary, &[("shot.bin", binary), ("note.txt", text)])
    );
    assert_key_format(&sent_key(&seen[1]));
}

#[test]
fn cloud_attach_force_and_name() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("src.bin"), b"new").unwrap();

    let stub = Stub::start(vec![
        task_get("1", detail_with(&["x.png"])),
        attach_post("1", "&replace=true", uploaded(&["x.png"], "")),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "src.bin", "--name", "x.png", "--force"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "attached x.png -> 5.1.fix-login/f/x.png\n");
    assert_eq!(stderr(&out), "");

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(
        seen[1].path_and_query,
        "/api/tasks/attachments/upload?task=1&project=LGT&replace=true"
    );
    let body = String::from_utf8_lossy(&seen[1].body);
    assert!(body.contains(r#"filename="x.png""#), "{body}");
    assert!(!body.contains(r#"name="name""#), "{body}");
}

#[test]
fn cloud_attach_pure_refusals_send_nothing() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    for dir in [&fx.a, &plain] {
        std::fs::write(dir.join("shot.png"), b"png\n").unwrap();
        std::fs::write(dir.join("note.txt"), b"note\n").unwrap();
        std::fs::create_dir(dir.join("a-directory")).unwrap();
    }

    let rows: &[&[&str]] = &[
        &["attach", "1", "missing.png"],
        &["attach", "1", "a-directory"],
        &["attach", "1", "shot.png", "--name", "a/b"],
        &["attach", "1", "shot.png", "--name", "CON.txt"],
        &["attach", "1", "shot.png", "shot.png"],
        &["attach", "1", "shot.png", "note.txt", "--name", "x.png"],
    ];
    for argv in rows {
        let stub = Stub::start(vec![]);
        let cloud = fx
            .cloud(&plain, &stub)
            .args(*argv)
            .write_stdin("")
            .output()
            .unwrap();
        let git = fx.yman(&fx.a).args(*argv).write_stdin("").output().unwrap();
        assert_eq!(
            cloud.status.code(),
            git.status.code(),
            "{argv:?}: cloud {:?} vs git {:?}",
            stderr(&cloud),
            stderr(&git)
        );
        assert_eq!(stderr(&cloud), stderr(&git), "{argv:?}");
        assert_eq!(stdout(&cloud), "", "{argv:?}");
        assert!(stub.seen().is_empty(), "{argv:?}: {:?}", stub.seen());
    }
}

#[test]
fn cloud_attach_taken_name_needs_force() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("a.png"), b"png\n").unwrap();

    let stub = Stub::start(vec![task_get("1", detail_with(&["A.png"]))]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "a.png"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: attachment \"a.png\" already exists on task 1; use --force\n"
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
}

#[test]
fn cloud_attach_missing_task_exits_4() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("shot.png"), b"png\n").unwrap();

    let stub = Stub::start(vec![task_get("1", not_found("1"))]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "shot.png"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: task 1 not found\n");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
}

#[test]
fn cloud_attach_over_the_limit_is_refused_before_upload() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let max: u64 = 1_048_576;

    // One file over the limit is named, and nothing is uploaded.
    std::fs::write(plain.join("big.bin"), vec![b'x'; max as usize + 1]).unwrap();
    let stub = Stub::start(vec![task_get("1", detail_with(&[])), meta_limit(max)]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "big.bin"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: cannot attach big.bin: {} bytes is over the server's limit of {max} bytes\n",
            max + 1
        )
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[1].path_and_query, "/api/server/meta");

    // Each file fits, but the whole body is over the limit plus its slack.
    std::fs::write(plain.join("one.bin"), vec![b'x'; 600 * 1024]).unwrap();
    std::fs::write(plain.join("two.bin"), vec![b'x'; 600 * 1024]).unwrap();
    let stub = Stub::start(vec![task_get("1", detail_with(&[])), meta_limit(max)]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "one.bin", "two.bin"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: cannot attach these files together: they exceed the server's limit of {max} bytes; attach them one at a time\n"
        )
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");

    // A file of exactly the limit is not over it: it passes the local check
    // and goes up (its body stays within the server's slack).
    std::fs::write(plain.join("exact.bin"), vec![b'x'; max as usize]).unwrap();
    let stub = Stub::start(vec![
        task_get("1", detail_with(&[])),
        meta_limit(max),
        attach_post("1", "", uploaded(&["exact.bin"], "")),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "exact.bin"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "attached exact.bin -> 5.1.fix-login/f/exact.bin\n"
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert_eq!(seen[1].path_and_query, "/api/server/meta");
    assert_eq!(seen[2].method, "POST");

    // A small file never asks for the limit.
    std::fs::write(plain.join("tiny.txt"), b"tiny").unwrap();
    let stub = Stub::start(vec![
        task_get("1", detail_with(&[])),
        attach_post("1", "", uploaded(&["tiny.txt"], "")),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "tiny.txt"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(
        seen.iter().all(|s| s.path_and_query != "/api/server/meta"),
        "{seen:?}"
    );
}

#[test]
fn cloud_attach_server_413() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("tiny.txt"), b"tiny").unwrap();

    // The envelope keeps the server's message.
    let stub = Stub::start(vec![
        task_get("1", detail_with(&[])),
        attach_post(
            "1",
            "",
            problem(413, "request.payload_too_large", r#"{"max_bytes":1048576}"#),
        ),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "tiny.txt"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: payload too large, at most 1048576 bytes\n"
    );

    // A page that is not the envelope gets the client's own line.
    let stub = Stub::start(vec![
        task_get("1", detail_with(&[])),
        attach_post(
            "1",
            "",
            Reply::Json {
                status: 413,
                headers: vec![],
                body: "<html>too large</html>".into(),
            },
        ),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "tiny.txt"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: {} refused the request as too large (413)\n",
            stub.url()
        )
    );
}

#[test]
fn cloud_attach_prints_notes_before_the_lines() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("tiny.txt"), b"tiny").unwrap();

    let note = r#"{"level":"warning","code":"large_attachment","message":"m"}"#;
    let stub = Stub::start(vec![
        task_get("1", detail_with(&[])),
        attach_post("1", "", uploaded(&["tiny.txt"], note)),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["attach", "1", "tiny.txt"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "attached tiny.txt -> 5.1.fix-login/f/tiny.txt\n"
    );
    assert_eq!(stderr(&out), "warning: m\n");
}

#[test]
fn cloud_detach_parity() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    std::fs::write(fx.a.join("a.png"), b"png\n").unwrap();
    fx.yman(&fx.a)
        .args(["attach", "1", "a.png"])
        .assert()
        .success();
    let git = fx
        .yman(&fx.a)
        .args(["detach", "1", "A.PNG"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(0), "{}", stderr(&git));
    assert_eq!(stdout(&git), "detached a.png\n");

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        task_get("1", detail_with(&["a.png"])),
        attachment_delete(no_content()),
    ]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["detach", "1", "A.PNG"])
        .output()
        .unwrap();
    assert_eq!(cloud.status.code(), Some(0), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(stdout(&cloud), "detached a.png\n");
    assert_eq!(stderr(&cloud), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[1].method, "POST");
    assert_eq!(seen[1].path_and_query, "/api/tasks/attachments/delete");
    assert_eq!(
        String::from_utf8_lossy(&seen[1].body),
        r#"{"task":"1","project":"LGT","name":"a.png"}"#
    );

    // A space in the stored name is sent as it is.
    let stub = Stub::start(vec![
        task_get("1", detail_with(&["my shot.png"])),
        attachment_delete(no_content()),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["detach", "1", "my shot.png"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "detached my shot.png\n");
    assert_eq!(stderr(&out), "");
    assert_eq!(
        String::from_utf8_lossy(&stub.seen()[1].body),
        r#"{"task":"1","project":"LGT","name":"my shot.png"}"#
    );
}

#[test]
fn cloud_detach_unknown_name_matches_git() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    std::fs::write(fx.a.join("a.png"), b"png\n").unwrap();
    fx.yman(&fx.a)
        .args(["attach", "1", "a.png"])
        .assert()
        .success();
    let git = fx
        .yman(&fx.a)
        .args(["detach", "1", "nope.png"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(1), "{}", stderr(&git));

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![task_get("1", detail_with(&["a.png"]))]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["detach", "1", "nope.png"])
        .output()
        .unwrap();
    assert_eq!(cloud.status.code(), git.status.code());
    assert_eq!(stderr(&cloud), stderr(&git));
    assert_eq!(
        stderr(&cloud),
        "error: no attachment \"nope.png\" on task 1\n"
    );
    assert_eq!(stdout(&cloud), "");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());

    // A missing task is exit 4, from the one read.
    let stub = Stub::start(vec![task_get("1", not_found("1"))]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["detach", "1", "a.png"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: task 1 not found\n");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_cat_parity() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let bytes: &[u8] = b"PNG\r\n\0data";
    std::fs::write(fx.a.join("a.png"), bytes).unwrap();
    fx.yman(&fx.a)
        .args(["attach", "1", "a.png"])
        .assert()
        .success();
    let git = fx.yman(&fx.a).args(["cat", "1", "A.PNG"]).output().unwrap();
    assert_eq!(git.status.code(), Some(0), "{}", stderr(&git));
    assert_eq!(git.stdout.as_slice(), bytes);

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        task_get("1", detail_with(&["a.png"])),
        attachment_get("1", "a.png", file_reply(bytes.to_vec())),
    ]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["cat", "1", "A.PNG"])
        .output()
        .unwrap();
    assert_eq!(cloud.status.code(), Some(0), "{}", stderr(&cloud));
    assert_eq!(cloud.stdout.as_slice(), git.stdout.as_slice());
    assert_eq!(stderr(&cloud), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[1].method, "GET");
    seen.iter().for_each(assert_client_version);
    assert_eq!(
        seen[1].path_and_query,
        "/api/tasks/attachments/download?task=1&project=LGT&name=a.png"
    );
    assert!(
        !seen[1]
            .headers
            .iter()
            .any(|(name, _)| name == "idempotency-key"),
        "{seen:?}"
    );
}

#[test]
fn cloud_cat_encodes_the_stored_name() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        task_get("1", detail_with(&["my shot.png"])),
        attachment_get("1", "my%20shot.png", file_reply(b"x".to_vec())),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["cat", "1", "MY SHOT.PNG"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(out.stdout, b"x".to_vec());
    assert_eq!(stderr(&out), "");
    assert_eq!(
        stub.seen()[1].path_and_query,
        "/api/tasks/attachments/download?task=1&project=LGT&name=my%20shot.png"
    );
}

/// Every character a query gives a meaning to is encoded: the name arrives
/// whole.
#[test]
fn cloud_cat_sends_a_name_with_reserved_characters_whole() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let name = "a b+c&d%e=ж.png";
    let encoded = "a%20b%2Bc%26d%25e%3D%D0%B6.png";
    let stub = Stub::start(vec![
        task_get("1", detail_with(&[name])),
        attachment_get("1", encoded, file_reply(b"x".to_vec())),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["cat", "1", name])
        .output()
        .unwrap();

    assert_eq!(
        stub.seen()[1].path_and_query,
        format!("/api/tasks/attachments/download?task=1&project=LGT&name={encoded}")
    );
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(out.stdout, b"x".to_vec());
}

#[test]
fn cloud_cat_unknown_name_matches_git() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    std::fs::write(fx.a.join("a.png"), b"png").unwrap();
    fx.yman(&fx.a)
        .args(["attach", "1", "a.png"])
        .assert()
        .success();
    let git = fx
        .yman(&fx.a)
        .args(["cat", "1", "nope.png"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(1), "{}", stderr(&git));

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![task_get("1", detail_with(&["a.png"]))]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["cat", "1", "nope.png"])
        .output()
        .unwrap();
    assert_eq!(cloud.status.code(), git.status.code());
    assert_eq!(stderr(&cloud), stderr(&git));
    assert_eq!(
        stderr(&cloud),
        "error: no attachment \"nope.png\" on task 1\n"
    );
    assert_eq!(stdout(&cloud), "");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_cat_missing_task_exits_4() {
    let fx = common::Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let git = fx.yman(&fx.a).args(["cat", "9", "a.png"]).output().unwrap();
    assert_eq!(git.status.code(), Some(4), "{}", stderr(&git));

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![task_get("1", not_found("1"))]);
    let cloud = fx
        .cloud(&plain, &stub)
        .args(["cat", "1", "a.png"])
        .output()
        .unwrap();

    assert_eq!(cloud.status.code(), Some(4), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), "");
    assert_eq!(stderr(&cloud), "error: task 1 not found\n");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_cat_server_errors_leave_stdout_empty() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    // The file vanished between the detail read and the download: the
    // server's own message, exit 1.
    let vanished = problem(
        404,
        "tasks.attachment_not_found",
        r#"{"kind":"attachment","id":"a.png"}"#,
    );
    let stub = Stub::start(vec![
        task_get("1", detail_with(&["a.png"])),
        attachment_get("1", "a.png", vanished),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["cat", "1", "a.png"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: attachment a.png not found\n");
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());

    let internal = Reply::Json {
        status: 500,
        headers: vec![],
        body: problem_body("request.internal", "{}"),
    };
    let stub = Stub::start(vec![
        task_get("1", detail_with(&["a.png"])),
        attachment_get("1", "a.png", internal),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["cat", "1", "a.png"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");

    let stub = Stub::start(vec![
        task_get("1", detail_with(&["a.png"])),
        attachment_get("1", "a.png", Reply::Close),
        attachment_get("1", "a.png", Reply::Close),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["cat", "1", "a.png"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stub.seen().len(), 3, "{:?}", stub.seen());
}

#[test]
fn cloud_cat_has_no_size_cap() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let body: Vec<u8> = (0..10 * 1024 * 1024 + 1).map(|i| (i % 251) as u8).collect();
    let stub = Stub::start(vec![
        task_get("1", detail_with(&["big.bin"])),
        attachment_get("1", "big.bin", file_reply(body.clone())),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["cat", "1", "big.bin"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    // Lengths, not a 10 MiB diff.
    assert!(
        out.stdout == body,
        "cloud {} bytes vs body {} bytes",
        out.stdout.len(),
        body.len()
    );
    assert_eq!(stderr(&out), "");
}

/// Every byte `0x00..=0xff` once, then the invalid UTF-8 sequences the
/// outline names, a multipart-looking tail, and no trailing newline.
const ROUND_TRIP: &[u8] = b"\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\
    \x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f\
    \x20\x21\x22\x23\x24\x25\x26\x27\x28\x29\x2a\x2b\x2c\x2d\x2e\x2f\
    \x30\x31\x32\x33\x34\x35\x36\x37\x38\x39\x3a\x3b\x3c\x3d\x3e\x3f\
    \x40\x41\x42\x43\x44\x45\x46\x47\x48\x49\x4a\x4b\x4c\x4d\x4e\x4f\
    \x50\x51\x52\x53\x54\x55\x56\x57\x58\x59\x5a\x5b\x5c\x5d\x5e\x5f\
    \x60\x61\x62\x63\x64\x65\x66\x67\x68\x69\x6a\x6b\x6c\x6d\x6e\x6f\
    \x70\x71\x72\x73\x74\x75\x76\x77\x78\x79\x7a\x7b\x7c\x7d\x7e\x7f\
    \x80\x81\x82\x83\x84\x85\x86\x87\x88\x89\x8a\x8b\x8c\x8d\x8e\x8f\
    \x90\x91\x92\x93\x94\x95\x96\x97\x98\x99\x9a\x9b\x9c\x9d\x9e\x9f\
    \xa0\xa1\xa2\xa3\xa4\xa5\xa6\xa7\xa8\xa9\xaa\xab\xac\xad\xae\xaf\
    \xb0\xb1\xb2\xb3\xb4\xb5\xb6\xb7\xb8\xb9\xba\xbb\xbc\xbd\xbe\xbf\
    \xc0\xc1\xc2\xc3\xc4\xc5\xc6\xc7\xc8\xc9\xca\xcb\xcc\xcd\xce\xcf\
    \xd0\xd1\xd2\xd3\xd4\xd5\xd6\xd7\xd8\xd9\xda\xdb\xdc\xdd\xde\xdf\
    \xe0\xe1\xe2\xe3\xe4\xe5\xe6\xe7\xe8\xe9\xea\xeb\xec\xed\xee\xef\
    \xf0\xf1\xf2\xf3\xf4\xf5\xf6\xf7\xf8\xf9\xfa\xfb\xfc\xfd\xfe\xff\xc3\x28\xa0\xa1\xe2\x28\xa1\xf0\x90\x28\xbc\x0d\x0a\x2d\x2d\x78\x0d\x0a";

/// The Slice 20/21 invariant end to end: bytes that are not UTF-8 go up
/// with cloud `attach`, come back with cloud `cat`, and equal the file and
/// git mode's round trip.
#[test]
fn cloud_key_check_attachment_bytes_round_trip() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("blob.bin"), ROUND_TRIP).unwrap();

    // Up: the part in the multipart body is the file's bytes.
    let up = Stub::start(vec![
        task_get("1", detail_with(&[])),
        attach_post("1", "", uploaded(&["blob.bin"], "")),
    ]);
    let out = fx
        .cloud(&plain, &up)
        .args(["attach", "1", "blob.bin"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    let seen = up.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let boundary = multipart_boundary(&sent_content_type(&seen[1])).to_string();
    let uploaded_bytes = multipart_part(&seen[1].body, &boundary, "blob.bin");
    assert_eq!(
        uploaded_bytes,
        ROUND_TRIP,
        "uploaded {} bytes, want {}",
        uploaded_bytes.len(),
        ROUND_TRIP.len()
    );

    // Down: the server's copy of those bytes comes back unchanged.
    let down = Stub::start(vec![
        task_get("1", detail_with(&["blob.bin"])),
        attachment_get("1", "blob.bin", file_reply(uploaded_bytes.clone())),
    ]);
    let cloud = fx
        .cloud(&plain, &down)
        .args(["cat", "1", "BLOB.BIN"])
        .output()
        .unwrap();
    assert_eq!(cloud.status.code(), Some(0), "{}", stderr(&cloud));
    assert_eq!(stderr(&cloud), "");
    assert_eq!(cloud.stdout.as_slice(), ROUND_TRIP);

    // Git mode's round trip of the same file is the same bytes.
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    std::fs::write(fx.a.join("blob.bin"), ROUND_TRIP).unwrap();
    fx.yman(&fx.a)
        .args(["attach", "1", "blob.bin"])
        .assert()
        .success();
    let git = fx
        .yman(&fx.a)
        .args(["cat", "1", "blob.bin"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(0), "{}", stderr(&git));
    assert_eq!(git.stdout, cloud.stdout);
}

#[test]
fn cloud_edit_sends_title_body_and_base_rev() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("edit-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let editor = fx.editor_writing("ed-edit", "# Fix logout\n\nnew body\n");
    let row = server_row(
        "1",
        "LGT",
        "Fix logout",
        "todo",
        5,
        "feature",
        "5.1.fix-logout",
    );
    let stub = Stub::start(vec![
        task_get("1", edit_detail("1", "Fix login", "old", 7)),
        patch(patched_with(
            &row,
            r#"{"title":["Fix login","Fix logout"],"body_md":[null,null]}"#,
            false,
            "",
        )),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "1"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "edited 1  5.1.fix-logout\n");
    assert_eq!(stderr(&out), "");
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].path_and_query, "/api/tasks/get?task=1&project=LGT");
    assert_eq!(seen[1].method, "POST");
    assert_eq!(seen[1].path_and_query, "/api/tasks/update");
    assert_eq!(
        seen[1].body,
        br#"{"task":"1","project":"LGT","title":"Fix logout","body_md":"new body","base_rev":7}"#
            .to_vec()
    );
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_edit_body_only_sends_no_title() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("edit-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let editor = fx.editor_writing("ed-body", "# Fix login\n\nnew body\n");
    let stub = Stub::start(vec![
        task_get("1", edit_detail("1", "Fix login", "old", 7)),
        patch(patched_with(
            &server_row(
                "1",
                "LGT",
                "Fix login",
                "todo",
                5,
                "feature",
                "5.1.fix-login",
            ),
            r#"{"body_md":[null,null]}"#,
            false,
            "",
        )),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "1"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "edited 1  5.1.fix-login\n");
    assert_eq!(stderr(&out), "");
    assert_eq!(
        stub.seen()[1].body,
        br#"{"task":"1","project":"LGT","body_md":"new body","base_rev":7}"#.to_vec()
    );
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_edit_title_only_sends_no_base_rev() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("edit-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let editor = fx.editor_writing("ed-title", "# Fix logout\n\nold\n");
    let stub = Stub::start(vec![
        task_get("1", edit_detail("1", "Fix login", "old", 7)),
        patch(patched_with(
            &server_row(
                "1",
                "LGT",
                "Fix logout",
                "todo",
                5,
                "feature",
                "5.1.fix-logout",
            ),
            r#"{"title":["Fix login","Fix logout"]}"#,
            false,
            "",
        )),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "1"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "edited 1  5.1.fix-logout\n");
    assert_eq!(stderr(&out), "");
    assert_eq!(
        stub.seen()[1].body,
        br#"{"task":"1","project":"LGT","title":"Fix logout"}"#.to_vec()
    );
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_edit_without_changes_sends_no_patch() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    // The fixture's default EDITOR is `true`: it touches nothing.
    for editor in [
        None,
        Some(fx.editor_writing("ed-same", "# Fix login\n\nold\n\n")),
    ] {
        let tmpdir = fx.tmp.path().join("edit-tmp");
        std::fs::create_dir_all(&tmpdir).unwrap();
        let stub = Stub::start(vec![task_get("1", edit_detail("1", "Fix login", "old", 7))]);
        let mut cmd = fx.cloud(&plain, &stub);
        cmd.env("TMPDIR", &tmpdir);
        if let Some(editor) = &editor {
            cmd.env("EDITOR", editor);
        }
        let out = cmd.args(["edit", "1"]).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
        assert_eq!(stdout(&out), "no changes\n");
        assert_eq!(stderr(&out), "");
        assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
        assert!(temp_files(&tmpdir).is_empty());
    }

    // Git mode prints the same line when the editor changes nothing.
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let git = fx.yman(&fx.a).args(["edit", "1"]).output().unwrap();
    assert!(git.status.success(), "{}", stderr(&git));
    assert_eq!(stdout(&git), "no changes\n");
}

#[test]
fn cloud_edit_editor_failure_keeps_the_text() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("edit-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![task_get("1", edit_detail("1", "Fix login", "old", 7))]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", "false")
        .env("TMPDIR", &tmpdir)
        .args(["edit", "1"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let kept = temp_files(&tmpdir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(kept[0].starts_with("yman-edit-1-"), "{}", kept[0]);
    let path = tmpdir.join(&kept[0]);
    assert_eq!(
        stderr(&out),
        format!(
            "note: your text is kept in {}\nerror: editor exited with status 1; file left as is\n",
            path.display()
        )
    );
    assert_eq!(fx.read(&path), "# Fix login\n\nold\n");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_edit_invalid_text_keeps_it() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("edit-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let editor = fx.editor_writing("ed-invalid", "no heading\n");
    let stub = Stub::start(vec![task_get("1", edit_detail("1", "Fix login", "old", 7))]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "1"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let kept = temp_files(&tmpdir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let path = tmpdir.join(&kept[0]);
    assert_eq!(
        stderr(&out),
        format!(
            "note: your text is kept in {}\nerror: t.md invalid after edit: t.md must start with \"# Title\"\n",
            path.display()
        )
    );
    assert_eq!(fx.read(&path), "no heading\n");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_edit_body_conflict_keeps_the_text() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("edit-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let editor = fx.editor_writing("ed-conflict", "# Fix login\n\nmy edit\n");
    let stub = Stub::start(vec![
        task_get("1", edit_detail("1", "Fix login", "old", 7)),
        patch(body_conflict()),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "1"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let kept = temp_files(&tmpdir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let path = tmpdir.join(&kept[0]);
    assert_eq!(
        stderr(&out),
        format!(
            "note: your text is kept in {}\nerror: 1 changed on the server while you were editing\n",
            path.display()
        )
    );
    assert_eq!(fx.read(&path), "# Fix login\n\nmy edit\n");
    assert_eq!(
        stub.seen()[1].body,
        br#"{"task":"1","project":"LGT","body_md":"my edit","base_rev":7}"#.to_vec()
    );
}

#[test]
fn cloud_edit_unknown_id_exits_4() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("edit-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![task_get("9", not_found("9"))]);

    let out = fx
        .cloud(&plain, &stub)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "9"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: task 9 not found\n");
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_edit_without_editor_sends_nothing() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);

    let out = fx
        .cloud(&plain, &stub)
        .env("VISUAL", "")
        .env("EDITOR", "")
        .args(["edit", "1"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: no terminal for vi; set $EDITOR, or use yman set 1 --body / --body-file\n"
    );
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[test]
fn cloud_edit_prints_notes_and_a_moved_id() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let tmpdir = fx.tmp.path().join("edit-tmp");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let editor = fx.editor_writing("ed-moved", "# Fix logout\n\nnew body\n");
    let detail_row = server_row(
        "4",
        "OPS",
        "Fix login",
        "todo",
        5,
        "feature",
        "5.4.fix-login",
    );
    let detail = with_extra(
        detail_json(detail_row).replace(r#""body_md":"""#, r#""body_md":"old""#),
        r#","rev":7"#,
    );
    let row = server_row(
        "4",
        "OPS",
        "Fix logout",
        "todo",
        5,
        "feature",
        "5.4.fix-logout",
    );
    let stub = Stub::start(vec![
        task_get("9", detail_reply(detail)),
        patch(patched_with(
            &row,
            r#"{"title":["Fix login","Fix logout"],"body_md":[null,null]}"#,
            false,
            r#"{"level":"note","message":"folder moved"}"#,
        )),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "9"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "edited OPS-4  5.4.fix-logout\n");
    assert_eq!(stderr(&out), "note: 9 moved to OPS-4\nnote: folder moved\n");
    assert_eq!(
        stub.seen()[0].path_and_query,
        "/api/tasks/get?task=9&project=LGT"
    );
    // The write names the id as typed and the configured project, whatever
    // the pre-read answered.
    assert_eq!(
        String::from_utf8_lossy(&stub.seen()[1].body),
        r#"{"task":"9","project":"LGT","title":"Fix logout","body_md":"new body","base_rev":7}"#
    );
    assert!(temp_files(&tmpdir).is_empty());
}

#[test]
fn cloud_key_check_edit_conflict_keeps_the_text() {
    // The shared editor write scope's key check: a `409 body_conflict` and
    // every other request failure of `edit` must leave the user's text on
    // disk, byte for byte, in the file the note names; the 409 PATCH must
    // carry the `base_rev` the edit read.
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let text = "# Fix login\n\nmy careful edit\n";
    let editor = fx.editor_writing("ed-conflict-key", text);

    // (a) the body changed on the server meanwhile: one PATCH, answered 409.
    let tmpdir = fx.tmp.path().join("edit-conflict-a");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![
        task_get("14", edit_detail("14", "Fix login", "old", 7)),
        patch(body_conflict()),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "14"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        assert_kept_edit_text(&tmpdir, &out, text),
        "error: 14 changed on the server while you were editing"
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(
        seen[1].body,
        br#"{"task":"14","project":"LGT","body_md":"my careful edit","base_rev":7}"#.to_vec()
    );

    // (b) both attempts die before any answer: exit 5, one key for both.
    let tmpdir = fx.tmp.path().join("edit-conflict-b");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![
        task_get("14", edit_detail("14", "Fix login", "old", 7)),
        patch(Reply::Close),
        patch(Reply::Close),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "14"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    let second = assert_kept_edit_text(&tmpdir, &out, text);
    assert!(
        second.starts_with(&format!("error: cannot reach {}: ", stub.url())),
        "{second}"
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert_eq!(sent_key(&seen[1]), sent_key(&seen[2]));

    // (c) the task is gone by the time the PATCH arrives: exit 4.
    let tmpdir = fx.tmp.path().join("edit-conflict-c");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![
        task_get("14", edit_detail("14", "Fix login", "old", 7)),
        patch(not_found("14")),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "14"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(
        assert_kept_edit_text(&tmpdir, &out, text),
        "error: task 14 not found"
    );

    // (d) the server fails: exit 5, never retried.
    let tmpdir = fx.tmp.path().join("edit-conflict-d");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let stub = Stub::start(vec![
        task_get("14", edit_detail("14", "Fix login", "old", 7)),
        patch(Reply::Json {
            status: 500,
            headers: vec![],
            body: problem_body("request.internal", "{}"),
        }),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["edit", "14"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(
        assert_kept_edit_text(&tmpdir, &out, text),
        format!("error: {} failed (500)\n  request_id: r-1", stub.url())
    );
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

#[test]
fn cloud_key_check_editor_writes_keep_the_text() {
    // The shared editor write scope's key check for `add -e` and
    // `comment -e`: a transport failure (exit 5), a 404 (exit 4) and a 500
    // (exit 5) of the POST must leave the user's text on disk, byte for byte,
    // in the file the note names.
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let add_text = "# Fix login\n\nmy careful text\n";
    let add_editor = fx.editor_writing("add-key-check", add_text);
    let comment_text = "my careful comment\n";
    let comment_editor = fx.editor_writing("comment-key-check", comment_text);

    let dir = |name: &str| {
        let dir = fx.tmp.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    };
    let internal = || Reply::Json {
        status: 500,
        headers: vec![],
        body: problem_body("request.internal", "{}"),
    };

    // (a) both attempts of `add -e` die before any answer: exit 5, one key
    // for both, and the POST carried the edited text.
    let tmpdir = dir("add-key-a");
    let stub = Stub::start(vec![post_add(Reply::Close), post_add(Reply::Close)]);
    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &add_editor)
        .env("TMPDIR", &tmpdir)
        .args(["add", "-e", "T"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    let err = assert_kept_edit_text(&tmpdir, &out, add_text);
    assert!(
        err.starts_with(&format!("error: cannot reach {}: ", stub.url())),
        "{err}"
    );
    let kept = temp_files(&tmpdir);
    assert!(kept[0].starts_with("yman-add-"), "{}", kept[0]);
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(
        seen[0].body,
        br#"{"project":"LGT","title":"Fix login","body_md":"my careful text"}"#.to_vec()
    );
    assert_eq!(sent_key(&seen[0]), sent_key(&seen[1]));

    // (b) the add POST answers 404: exit 4, the text kept.
    let tmpdir = dir("add-key-b");
    let stub = Stub::start(vec![post_add(not_found("99"))]);
    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &add_editor)
        .env("TMPDIR", &tmpdir)
        .args(["add", "-e", "T"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(
        assert_kept_edit_text(&tmpdir, &out, add_text),
        "error: task 99 not found"
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());

    // (c) the add POST answers 500, never retried: exit 5, the text kept.
    let tmpdir = dir("add-key-c");
    let stub = Stub::start(vec![post_add(internal())]);
    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &add_editor)
        .env("TMPDIR", &tmpdir)
        .args(["add", "-e", "T"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(
        assert_kept_edit_text(&tmpdir, &out, add_text),
        format!("error: {} failed (500)\n  request_id: r-1", stub.url())
    );
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());

    // (d) both attempts of the comment POST die before any answer: exit 5,
    // one key for both, and the POST carried the edited text.
    let tmpdir = dir("comment-key-d");
    let stub = Stub::start(vec![
        task_get("14", edit_detail("14", "Fix login", "old", 7)),
        comment_post(Reply::Close),
        comment_post(Reply::Close),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &comment_editor)
        .env("TMPDIR", &tmpdir)
        .args(["comment", "14", "-e"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    let err = assert_kept_edit_text(&tmpdir, &out, comment_text);
    assert!(
        err.starts_with(&format!("error: cannot reach {}: ", stub.url())),
        "{err}"
    );
    let kept = temp_files(&tmpdir);
    assert!(kept[0].starts_with("yman-comment-14-"), "{}", kept[0]);
    let seen = stub.seen();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert_eq!(
        seen[1].body,
        br#"{"task":"14","project":"LGT","body_md":"my careful comment"}"#.to_vec()
    );
    assert_eq!(sent_key(&seen[1]), sent_key(&seen[2]));

    // (e) the comment POST answers 404: exit 4, the text kept.
    let tmpdir = dir("comment-key-e");
    let stub = Stub::start(vec![
        task_get("14", edit_detail("14", "Fix login", "old", 7)),
        comment_post(not_found("14")),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &comment_editor)
        .env("TMPDIR", &tmpdir)
        .args(["comment", "14", "-e"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(
        assert_kept_edit_text(&tmpdir, &out, comment_text),
        "error: task 14 not found"
    );
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());

    // (f) the comment POST answers 500, never retried: exit 5, the text kept.
    let tmpdir = dir("comment-key-f");
    let stub = Stub::start(vec![
        task_get("14", edit_detail("14", "Fix login", "old", 7)),
        comment_post(internal()),
    ]);
    let out = fx
        .cloud(&plain, &stub)
        .env("EDITOR", &comment_editor)
        .env("TMPDIR", &tmpdir)
        .args(["comment", "14", "-e"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(
        assert_kept_edit_text(&tmpdir, &out, comment_text),
        format!("error: {} failed (500)\n  request_id: r-1", stub.url())
    );
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

/// One inbox item as `GET /inbox` returns it (api §18), in api order.
fn inbox_item(id: &str, kind: &str, created_at: &str, read_at: Option<&str>) -> String {
    let read = read_at.map_or("null".to_string(), |t| format!("\"{t}\""));
    format!(
        r#"{{"id":"{id}","reason":"mention","event_seq":1,"project_id":"0190f0a0-0000-7000-8000-000000000001","task_id":"0190f0a0-0000-7000-8000-000000000015","created_at":"{created_at}","read_at":{read},"event":{{"kind":"{kind}","seq":1}}}}"#
    )
}

/// A `GET /inbox` page around `items`, keeping the server's order.
fn inbox_page(items: &[String]) -> String {
    format!(
        r#"{{"items":[{}],"unread":3,"next":null}}"#,
        items.join(",")
    )
}

#[test]
fn cloud_inbox_lists_notifications() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let items = [
        inbox_item("n1", "created", "2026-12-21T10:00:00Z", None),
        inbox_item(
            "n2",
            "status_changed",
            "2026-12-21T10:00:00Z",
            Some("2026-12-21T11:00:00Z"),
        ),
    ];
    let lines = "n1  2026-12-21T10:00:00Z  mention  created\n\
                 n2  2026-12-21T10:00:00Z  mention  status_changed  (read)\n";

    let cases: [(&[&str], &str); 3] = [
        (&["inbox"], "/api/inbox/list?unread=true"),
        (&["inbox", "-n", "2"], "/api/inbox/list?unread=true&limit=2"),
        (&["inbox", "--all"], "/api/inbox/list"),
    ];
    for (args, path) in cases {
        let stub = Stub::start(vec![Exchange::new(
            "GET",
            path,
            Reply::Json {
                status: 200,
                headers: vec![],
                body: inbox_page(&items),
            },
        )]);
        let out = fx.cloud(&plain, &stub).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{args:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), lines, "{args:?}");
        assert_eq!(stderr(&out), "", "{args:?}");
        let seen = stub.seen();
        assert_eq!(seen.len(), 1, "{args:?}: {seen:?}");
        assert_eq!(seen[0].method, "GET");
        assert_eq!(seen[0].path_and_query, path, "{args:?}");
    }
}

#[test]
fn cloud_inbox_json() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    // Item and `event` keys in a shuffled order; `changes` nests one level
    // deeper, `row` is null, the reason needs escapes, `read_at` is null.
    let body = concat!(
        r#"{"next":null,"unread":2,"items":[{"event":{"seq":7,"tags":["b","a"],"kind":"status_changed","#,
        r#""changes":{"status":{"new":"done","old":"todo"}},"row":null},"read_at":null,"#,
        r#""created_at":"2026-12-21T10:00:00Z","#,
        r#""task_id":"0190f0a0-0000-7000-8000-000000000015","#,
        r#""project_id":"0190f0a0-0000-7000-8000-000000000001","event_seq":7,"#,
        r#""reason":"quoted \"reason\"\nnext","id":"0190f0a0-0000-7000-8000-0000000000aa"}]}"#
    );
    let want = concat!(
        r#"{"notifications":[{"id":"0190f0a0-0000-7000-8000-0000000000aa","reason":"quoted \"reason\"\nnext","#,
        r#""event_seq":7,"project_id":"0190f0a0-0000-7000-8000-000000000001","#,
        r#""task_id":"0190f0a0-0000-7000-8000-000000000015","created_at":"2026-12-21T10:00:00Z","read_at":null,"#,
        r#""event":{"changes":{"status":{"new":"done","old":"todo"}},"kind":"status_changed","row":null,"seq":7,"tags":["b","a"]}}],"unread":2,"next":null}"#,
    );
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/inbox/list?unread=true",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: body.to_string(),
        },
    )]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["inbox", "--json"])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), format!("{want}\n"));
    assert_eq!(stderr(&out), "");
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_inbox_empty_page() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/inbox/list?unread=true",
        Reply::Json {
            status: 200,
            headers: vec![],
            body: r#"{"items":[],"unread":0,"next":null}"#.into(),
        },
    )]);

    let out = fx.cloud(&plain, &stub).arg("inbox").output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");
}

#[test]
fn cloud_inbox_unexpected_answer() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let bad = inbox_page(&[inbox_item("n1", "created", "yesterday", None)]);
    for body in [r#"{"notifications":[]}"#.to_string(), bad] {
        let stub = Stub::start(vec![Exchange::new(
            "GET",
            "/api/inbox/list?unread=true",
            Reply::Json {
                status: 200,
                headers: vec![],
                body,
            },
        )]);
        let out = fx.cloud(&plain, &stub).arg("inbox").output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
        assert_eq!(stdout(&out), "");
        assert_eq!(
            stderr(&out),
            format!(
                "error: unexpected answer from {}; the server may be newer than this yman\n",
                stub.url()
            )
        );
    }
}

#[test]
fn cloud_inbox_read_ids_and_all() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![
        Exchange::new(
            "POST",
            "/api/inbox/mark-read",
            Reply::Json {
                status: 200,
                headers: vec![],
                body: r#"{"read":2,"unread":1}"#.into(),
            },
        ),
        Exchange::new(
            "POST",
            "/api/inbox/mark-read",
            Reply::Json {
                status: 200,
                headers: vec![],
                body: r#"{"read":3,"unread":0}"#.into(),
            },
        ),
    ]);

    let out = fx
        .cloud(&plain, &stub)
        .args(["inbox", "read", "n1", "n2"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "read 2, unread 1\n");
    assert_eq!(stderr(&out), "");

    let out = fx
        .cloud(&plain, &stub)
        .args(["inbox", "read", "--all"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "read 3, unread 0\n");
    assert_eq!(stderr(&out), "");

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/inbox/mark-read");
    assert_eq!(seen[0].body, br#"{"ids":["n1","n2"]}"#);
    assert_key_format(&sent_key(&seen[0]));
    assert_eq!(seen[1].method, "POST");
    assert_eq!(seen[1].path_and_query, "/api/inbox/mark-read");
    assert_eq!(seen[1].body, br#"{"all":true}"#);
    assert_key_format(&sent_key(&seen[1]));
}

#[test]
fn cloud_inbox_flag_errors_send_nothing() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stub = Stub::start(vec![]);

    let cases: [&[&str]; 4] = [
        &["inbox", "read"],
        &["inbox", "read", "a", "--all"],
        &["inbox", "-n", "0"],
        &["inbox", "--all", "read", "a"],
    ];
    for args in cases {
        let out = fx.cloud(&plain, &stub).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{args:?}");
    }
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

#[test]
fn git_mode_inbox_refuses() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let invocations: [&[&str]; 3] = [&["inbox"], &["inbox", "--all"], &["inbox", "read", "--all"]];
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
                "error: yman inbox needs cloud mode; notifications live on the server\n",
                "{}",
                dir.display()
            );
        }
    }
}

/// The outcome a command has in cloud mode without a server answer.
#[derive(Debug)]
enum Want {
    /// It reaches for the server: the refused URL gives exit 5 and the pinned
    /// `cannot reach` line.
    Reach,
    /// It answers locally with this exit code.
    Local(i32),
}

/// The key check: every subcommand `yman --help` lists either reaches for the
/// server or gives its decided local outcome in cloud mode. No command may
/// still refuse because cloud mode has not learned it yet.
#[test]
fn cloud_key_check_every_command_is_served() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let file = plain.join("note.txt");
    std::fs::write(&file, "hello\n").unwrap();
    let file = file.to_str().unwrap();
    let url = common::stub::refused_url();

    let help = fx.yman(&plain).arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(0), "{}", stderr(&help));
    let commands = |text: &str| -> Vec<String> {
        text.lines()
            .skip_while(|line| line.trim_end() != "Commands:")
            .skip(1)
            .take_while(|line| !line.is_empty())
            .map(|line| {
                line.split_whitespace()
                    .next()
                    .expect("a command name")
                    .to_string()
            })
            .filter(|name| name != "help")
            .collect()
    };
    let mut named: Vec<String> = commands(&stdout(&help))
        .into_iter()
        .filter(|name| !["guide", "completions", "man"].contains(&name.as_str()))
        .collect();
    for name in named.clone() {
        if name == "git" {
            continue;
        }
        let page = fx
            .yman(&plain)
            .args([name.as_str(), "--help"])
            .output()
            .unwrap();
        assert_eq!(page.status.code(), Some(0), "{name}: {}", stderr(&page));
        for sub in commands(&stdout(&page)) {
            named.push(format!("{name} {sub}"));
        }
    }
    named.sort_unstable();
    named.dedup();

    let table: &[(&str, &[&str], Want)] = &[
        ("init", &["init"], Want::Reach),
        ("add", &["add", "T"], Want::Reach),
        ("ls", &["ls"], Want::Reach),
        ("show", &["show", "1"], Want::Reach),
        ("plan", &["plan", "1"], Want::Reach),
        ("edit", &["edit", "1"], Want::Reach),
        ("set", &["set", "1", "--title", "x"], Want::Reach),
        ("claim", &["claim", "1"], Want::Reach),
        ("start", &["start", "1"], Want::Reach),
        ("done", &["done", "1"], Want::Reach),
        ("move", &["move", "1", "done"], Want::Reach),
        ("cancel", &["cancel", "1"], Want::Reach),
        ("reopen", &["reopen", "1"], Want::Reach),
        ("prio", &["prio", "1", "5"], Want::Reach),
        ("rm", &["rm", "1"], Want::Reach),
        ("attach", &["attach", "1", file], Want::Reach),
        ("detach", &["detach", "1", "n"], Want::Reach),
        ("cat", &["cat", "1", "n"], Want::Reach),
        ("comment", &["comment", "1", "-m", "x"], Want::Reach),
        ("tags", &["tags"], Want::Reach),
        ("tags rename", &["tags", "rename", "a", "b"], Want::Reach),
        ("tags rm", &["tags", "rm", "a", "-f"], Want::Reach),
        ("state", &["state"], Want::Reach),
        ("state set", &["state", "set", "-m", "x"], Want::Reach),
        ("log", &["log"], Want::Reach),
        ("status", &["status"], Want::Reach),
        ("login", &["login"], Want::Reach),
        ("inbox", &["inbox"], Want::Reach),
        ("inbox read", &["inbox", "read", "--all"], Want::Reach),
        ("inbox read", &["inbox", "read", "n1"], Want::Reach),
        (
            "decide",
            &[
                "decide",
                "1",
                "-m",
                "x",
                "--why",
                "y",
                "--evidence",
                "inferred: z",
            ],
            Want::Reach,
        ),
        ("decisions", &["decisions"], Want::Reach),
        ("path", &["path", "1"], Want::Local(1)),
        // No `.yman.toml` in `plain`, and `YMAN_*` are not read.
        ("retire", &["retire"], Want::Local(1)),
        ("git", &["git", "status"], Want::Local(1)),
        ("hooks", &["hooks", "status"], Want::Local(0)),
        ("hooks install", &["hooks", "install"], Want::Local(1)),
        ("hooks remove", &["hooks", "remove"], Want::Local(1)),
        ("hooks status", &["hooks", "status"], Want::Local(0)),
        ("sync", &["sync"], Want::Local(0)),
        ("refresh", &["refresh"], Want::Local(0)),
    ];

    for (name, argv, want) in table {
        let mut cmd = fx.yman(&plain);
        cmd.env("YMAN_URL", &url)
            .env("YMAN_PROJECT", "LGT")
            .env("YMAN_TOKEN", "yms_test")
            .args(*argv);
        if *name == "login" {
            cmd.write_stdin("yms_x\n");
        }
        let out = cmd.output().unwrap();
        let err = stderr(&out);
        match want {
            Want::Reach => {
                assert_eq!(out.status.code(), Some(5), "{name}: {err}");
                assert_eq!(stdout(&out), "", "{name}");
                assert!(
                    err.starts_with(&format!("error: cannot reach {url}: ")),
                    "{name}: {err}"
                );
            }
            Want::Local(code) => {
                assert_eq!(out.status.code(), Some(*code), "{name}: {err}");
            }
        }
        assert!(
            !err.contains("not supported in cloud mode"),
            "{name}: {err}"
        );
        assert!(!err.contains("needs cloud mode"), "{name}: {err}");
    }

    let mut rows: Vec<String> = table.iter().map(|(name, _, _)| name.to_string()).collect();
    rows.sort_unstable();
    rows.dedup();
    assert_eq!(rows, named, "the table and `yman --help` disagree");
}

/// The changes of a claim of a free, unassigned task, the new assignee being
/// `UUID_A`.
fn claim_changes() -> String {
    format!(
        r#"{{"assignee_id":[null,"{UUID_A}"],"category":["todo","started"],"status":["todo","doing"]}}"#
    )
}

#[test]
fn cloud_claim_prints_git_modes_lines() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    fx.shared_titles(&["T"]);
    let git = fx
        .yman(&fx.a)
        .env("YMAN_ACTOR", "claude")
        .args(["claim", "1", "-m", "on it"])
        .output()
        .unwrap();
    assert_eq!(git.status.code(), Some(0), "{}", stderr(&git));
    let lines = "1: status todo -> doing\n1: assignee - -> claude\n1: commented\n";
    assert_eq!(stdout(&git), lines);

    let run = |script: Vec<Exchange>, actor: Option<&str>| {
        let stub = Stub::start(script);
        let mut cmd = fx.cloud(&plain, &stub);
        if let Some(actor) = actor {
            cmd.env("YMAN_ACTOR", actor);
        }
        let out = cmd.args(["claim", "1", "-m", "on it"]).output().unwrap();
        (out, stub.seen())
    };
    let answer = |assignee: &str| {
        verb_post(
            "claim",
            claimed(&set_row("1"), &claim_changes(), true, assignee),
        )
    };

    let (cloud, seen) = run(vec![answer(r#""claude""#)], None);
    assert_eq!(cloud.status.code(), git.status.code(), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(stderr(&cloud), "");
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path_and_query, "/api/tasks/claim");
    assert_eq!(
        String::from_utf8_lossy(&seen[0].body),
        r#"{"task":"1","project":"LGT","comment":"on it"}"#
    );
    assert_key_format(&sent_key(&seen[0]));

    // Open and already the caller's: only the status changes.
    let (out, seen) = run(
        vec![verb_post(
            "claim",
            claimed(
                &set_row("1"),
                r#"{"category":["todo","started"],"status":["todo","doing"]}"#,
                false,
                r#""claude""#,
            ),
        )],
        None,
    );
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "1: status todo -> doing\n");
    assert_eq!(seen.len(), 1, "{seen:?}");

    // No usable handle: the claim landed, so the uuid stands in for the name.
    let uuid_lines = format!("1: status todo -> doing\n1: assignee - -> {UUID_A}\n1: commented\n");
    let missing = verb_post(
        "claim",
        patched_with(&set_row("1"), &claim_changes(), true, ""),
    );
    for reply in [missing, answer("null"), answer("7"), answer(r#"" ""#)] {
        let (out, seen) = run(vec![reply], None);
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
        assert_eq!(stdout(&out), uuid_lines);
        assert_eq!(stderr(&out), "");
        assert_eq!(seen.len(), 1, "{seen:?}");
    }

    let (out, seen) = run(vec![me_answer(), answer(r#""claude""#)], Some("bob"));
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), lines);
    assert_eq!(
        stderr(&out),
        "warning: YMAN_ACTOR \"bob\" ignored in cloud mode; acting as claude\n"
    );
    assert_eq!(seen.len(), 2, "{seen:?}");
}

#[test]
fn cloud_claim_retry_and_refusals() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let claim =
        |stub: &Stub, id: &str| fx.cloud(&plain, stub).args(["claim", id]).output().unwrap();
    let close = || verb_post("claim", Reply::Close);
    let taken = || {
        verb_post(
            "claim",
            problem(
                409,
                "tasks.taken",
                r#"{"status":"doing","assignee":"claude","rev":812}"#,
            ),
        )
    };

    // The first answer is lost, the stored `200` comes on the retry.
    let stub = Stub::start(vec![
        close(),
        verb_post(
            "claim",
            claimed(&set_row("14"), &claim_changes(), false, r#""claude""#),
        ),
    ]);
    let out = claim(&stub, "14");
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "14: status todo -> doing\n14: assignee - -> claude\n"
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(sent_key(&seen[0]), sent_key(&seen[1]));

    // The stored `409` comes on the retry. A second `claim` is a new claim.
    let stub = Stub::start(vec![close(), taken(), taken()]);
    for _ in 0..2 {
        let out = claim(&stub, "14");
        assert_eq!(out.status.code(), Some(6), "{}", stderr(&out));
        assert_eq!(stdout(&out), "");
        assert_eq!(
            stderr(&out),
            "error: task 14 is taken: doing, assigned to claude\n"
        );
    }
    let seen = stub.seen();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert_eq!(sent_key(&seen[0]), sent_key(&seen[1]));
    assert_ne!(sent_key(&seen[1]), sent_key(&seen[2]));

    // Both tries are lost.
    let stub = Stub::start(vec![close(), close()]);
    let out = claim(&stub, "14");
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).starts_with("error: cannot reach "),
        "{}",
        stderr(&out)
    );
    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(sent_key(&seen[0]), sent_key(&seen[1]));

    let stub = Stub::start(vec![verb_post("claim", not_found("LGT-99"))]);
    let out = claim(&stub, "99");
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: task 99 not found\n");

    let stub = Stub::start(vec![verb_post("claim", problem(503, "x", "{}"))]);
    let out = claim(&stub, "14");
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), failed_line(&stub.url(), 503));
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

/// Every kind of taken task is refused by cloud mode as git mode refuses it:
/// exit 6 and the same bytes, also when the first answer was lost.
#[test]
fn cloud_key_check_a_taken_task_is_refused_like_git_mode() {
    let rows: [(&str, &str, Option<&str>); 6] = [
        ("1", "doing", Some("mira")),
        ("2", "doing", Some("ann")),
        ("3", "blocked", None),
        ("4", "done", None),
        ("5", "todo", Some("mira")),
        ("6", "doing", Some("Git Name")),
    ];

    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    fx.shared_titles(&["One", "Two", "Three", "Four", "Five", "Six"]);
    fx.v2_config(&fx.a);
    for (id, status, assignee) in rows {
        let mut args = vec!["set", id, "--status", status];
        if let Some(assignee) = assignee {
            args.extend(["-a", assignee]);
        }
        fx.yman(&fx.a).args(args).assert().success();
    }
    fx.yman(&fx.a).arg("sync").assert().success();

    // Collected, so that one run names every row that differs.
    let mut wrong = Vec::new();
    for (id, status, assignee) in rows {
        let args = ["claim", id, "-m", "on it"];
        let git = fx
            .yman(&fx.a)
            .env("YMAN_ACTOR", "ann")
            .args(args)
            .output()
            .unwrap();
        let owner = assignee.map_or("unassigned".to_string(), |who| format!("assigned to {who}"));
        assert_eq!(git.status.code(), Some(6), "{id}: {}", stderr(&git));
        assert_eq!(
            stderr(&git),
            format!("error: task {id} is taken: {status}, {owner}\n")
        );
        assert_eq!(stdout(&git), "", "{id}");

        let who = assignee.map_or("null".to_string(), |who| format!(r#""{who}""#));
        let params = format!(r#"{{"status":"{status}","assignee":{who},"rev":812}}"#);
        for lost in [false, true] {
            let mut script = vec![verb_post("claim", problem(409, "tasks.taken", &params))];
            if lost {
                script.insert(0, verb_post("claim", Reply::Close));
            }
            let requests = script.len();
            let stub = Stub::start(script);
            let cloud = fx.cloud(&plain, &stub).args(args).output().unwrap();
            let row = format!("row {id}, first answer lost: {lost}");
            if cloud.status.code() != git.status.code() {
                wrong.push(format!(
                    "{row}: exit {:?}, git mode {:?}",
                    cloud.status.code(),
                    git.status.code()
                ));
            }
            if stderr(&cloud) != stderr(&git) {
                wrong.push(format!("{row}: stderr {:?}", stderr(&cloud)));
            }
            if stdout(&cloud) != stdout(&git) {
                wrong.push(format!("{row}: stdout {:?}", stdout(&cloud)));
            }
            let seen = stub.seen();
            let claims = seen
                .iter()
                .all(|r| r.method == "POST" && r.path_and_query == "/api/tasks/claim");
            if seen.len() != requests || !claims {
                wrong.push(format!("{row}: requests {seen:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// One `POST /api/tasks/decisions/create` with `reply`.
fn decision_post(reply: Reply) -> Exchange {
    Exchange::new("POST", "/api/tasks/decisions/create", reply)
}

/// The `201` of a stored decision.
fn decided() -> Reply {
    Reply::Json {
        status: 201,
        headers: vec![],
        body: concat!(
            r#"{"id":"0190f0a0-0000-7000-8000-0000000000d1","#,
            r#""task":"0190f0a0-0000-7000-8000-000000000015","project_key":"LGT","#,
            r#""local_id":"1","created_at":"2026-01-01T10:00:00Z"}"#
        )
        .into(),
    }
}

/// `decide 1` with these values of `-m`, `--why` and `--evidence`.
fn decide_argv<'a>(message: &'a str, why: &'a str, evidence: &'a str) -> Vec<&'a str> {
    vec![
        "decide",
        "1",
        "-m",
        message,
        "--why",
        why,
        "--evidence",
        evidence,
    ]
}

#[test]
fn cloud_decide_sends_one_record() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let run = |more: &[&str]| {
        let stub = Stub::start(vec![decision_post(decided())]);
        let mut argv = decide_argv("  x ", " y  ", "  inferred :  z ");
        argv.extend_from_slice(more);
        let out = fx.cloud(&plain, &stub).args(&argv).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{more:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "decided on 1\n", "{more:?}");
        assert_eq!(stderr(&out), "", "{more:?}");
        let seen = stub.seen();
        assert_eq!(seen.len(), 1, "{more:?}: {seen:?}");
        assert_key_format(&sent_key(&seen[0]));
        String::from_utf8_lossy(&seen[0].body).into_owned()
    };

    let bare = concat!(
        r#"{"task":"1","project":"LGT","decision":"x","why":"y","#,
        r#""evidence_class":"inferred","evidence":"z","result":"open"}"#
    );
    assert_eq!(run(&[]), bare);
    assert_eq!(run(&["--phase", "  "]), bare);
    assert_eq!(run(&["--phase", "-"]), bare);
    assert_eq!(
        run(&["--phase", " p ", "--result", "keep"]),
        concat!(
            r#"{"task":"1","project":"LGT","decision":"x","why":"y","#,
            r#""evidence_class":"inferred","evidence":"z","phase":"p","result":"keep"}"#
        )
    );
}

#[test]
fn cloud_decide_refusals() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let one_line = |flag: &str, value: &str| {
        format!(
            "error: invalid --{flag} value {value:?}; it must be one line with no control characters\n"
        )
    };
    let bad_evidence = |value: &str| {
        format!(
            "error: invalid evidence {value:?}; expected \"<class>: <text>\" with class measured, inferred or guess\n"
        )
    };

    // Local checks: git mode's message and no request.
    let mut phase = decide_argv("m", "w", "guess: g");
    phase.extend(["--phase", "a\tb"]);
    let mut no_id = decide_argv("m", "w", "guess: g");
    no_id[1] = "";
    let mut unknown_and_bad = decide_argv(" ", "w", "guess: g");
    unknown_and_bad[1] = "99";
    let local: Vec<(Vec<&str>, i32, String)> = vec![
        (
            decide_argv("  ", "w", "guess: g"),
            1,
            "error: empty --message\n".into(),
        ),
        (
            decide_argv("m", "", "guess: g"),
            1,
            "error: empty --why\n".into(),
        ),
        (
            decide_argv("m", "w", " "),
            1,
            "error: empty --evidence\n".into(),
        ),
        (
            decide_argv("a\nb", "w", "guess: g"),
            1,
            one_line("message", "a\nb"),
        ),
        (
            decide_argv("m", "a\u{1b}b", "guess: g"),
            1,
            one_line("why", "a\u{1b}b"),
        ),
        (
            decide_argv("m", "w", "guess: a\nb"),
            1,
            one_line("evidence", "guess: a\nb"),
        ),
        (phase, 1, one_line("phase", "a\tb")),
        (
            decide_argv("m", "w", "hunch: x"),
            1,
            bad_evidence("hunch: x"),
        ),
        (no_id, 4, "error: task  not found\n".into()),
        (unknown_and_bad, 1, "error: empty --message\n".into()),
    ];
    for (argv, code, want) in local {
        let stub = Stub::start(vec![]);
        let out = fx.cloud(&plain, &stub).args(&argv).output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{argv:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{argv:?}");
        assert_eq!(stderr(&out), want, "{argv:?}");
        assert!(stub.seen().is_empty(), "{argv:?}: {:?}", stub.seen());
    }

    // Refusals of the server.
    let long = "x".repeat(8001);
    let server: Vec<(&str, Reply, i32, &str)> = vec![
        ("m", not_found("1"), 4, "error: task 1 not found\n"),
        (
            "m",
            problem(409, "projects.project_archived", "{}"),
            1,
            "error: project LGT is archived\n",
        ),
        (
            "m",
            problem(409, "projects.git_project", "{}"),
            1,
            "error: project LGT is mirrored from git; use git mode in its repository\n",
        ),
        (
            "m",
            problem(
                404,
                "request.route_not_found",
                r#"{"kind":"route","id":"/api/tasks/decisions/create"}"#,
            ),
            1,
            "error: route /api/tasks/decisions/create not found\n",
        ),
        (
            &long,
            invalid("decision", "too_long"),
            1,
            "error: --message is longer than 8000 characters\n",
        ),
    ];
    for (message, reply, code, want) in server {
        let stub = Stub::start(vec![decision_post(reply)]);
        let out = fx
            .cloud(&plain, &stub)
            .args(decide_argv(message, "w", "guess: g"))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{want}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{want}");
        assert_eq!(stderr(&out), want);
        assert_eq!(stub.seen().len(), 1, "{want}: {:?}", stub.seen());
    }

    // One lost connection is retried with the same key.
    for (script, code, want_stdout) in [
        (
            vec![decision_post(Reply::Close), decision_post(decided())],
            0,
            "decided on 1\n",
        ),
        (
            vec![decision_post(Reply::Close), decision_post(Reply::Close)],
            5,
            "",
        ),
    ] {
        let stub = Stub::start(script);
        let out = fx
            .cloud(&plain, &stub)
            .args(decide_argv("m", "w", "guess: g"))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{}", stderr(&out));
        assert_eq!(stdout(&out), want_stdout);
        if code == 5 {
            assert!(
                stderr(&out).starts_with(&format!("error: cannot reach {}: ", stub.url())),
                "{}",
                stderr(&out)
            );
        }
        let seen = stub.seen();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert_eq!(sent_key(&seen[0]), sent_key(&seen[1]));
    }

    let stub = Stub::start(vec![me_with_aliases(), decision_post(decided())]);
    let out = fx
        .cloud(&plain, &stub)
        .env("YMAN_ACTOR", "bob")
        .args(decide_argv("m", "w", "guess: g"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "decided on 1\n");
    assert_eq!(
        stderr(&out),
        "warning: YMAN_ACTOR \"bob\" ignored in cloud mode; acting as claude\n"
    );
    assert_eq!(stub.seen().len(), 2, "{:?}", stub.seen());
}

/// One item of `/api/tasks/decisions/list`: `author_id`, `author_raw` and
/// `phase` are JSON values.
fn decision_item(
    task: &str,
    at: &str,
    author_id: &str,
    author_raw: &str,
    phase: &str,
    text: &str,
) -> String {
    let (project, local) = task.split_once('-').expect("KEY-id");
    format!(
        concat!(
            r#"{{"id":"0190f0a0-0000-7000-8000-0000000000d1","#,
            r#""task":"0190f0a0-0000-7000-8000-000000000015","#,
            r#""project_key":"{}","local_id":"{}","author_id":{},"author_raw":{},"#,
            r#""created_at":"{}","position":1,"phase":{},"decision":"{}","why":"w {}","#,
            r#""evidence_class":"measured","evidence":"e {}","result":"keep"}}"#
        ),
        project, local, author_id, author_raw, at, phase, text, text, text
    )
}

/// One `GET /api/tasks/decisions/list?<query>` answering `items`.
fn decisions_get(query: &str, items: &[String]) -> Exchange {
    Exchange::new(
        "GET",
        &format!("/api/tasks/decisions/list?{query}"),
        ok_json(format!(r#"{{"items":[{}]}}"#, items.join(","))),
    )
}

#[test]
fn cloud_decisions_prints_git_modes_blocks() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let alice = format!(r#""{UUID_A}""#);
    let stranger = r#""0190f0a0-0000-7000-8000-0000000000bb""#;
    // The second is older than the first: the server's order stays.
    let items = [
        decision_item(
            "LGT-2",
            "2026-01-01T10:00:00.999999Z",
            &alice,
            "null",
            r#""design""#,
            "one",
        ),
        decision_item(
            "LGT-1",
            "2025-12-01T08:00:00+00:00",
            stranger,
            r#""Ivan""#,
            "null",
            "two",
        ),
        decision_item(
            "OPS-7",
            "2026-02-01T00:00:00Z",
            stranger,
            "null",
            "null",
            "three",
        ),
        decision_item(
            "LGT-1",
            "2026-02-01T00:00:00Z",
            "null",
            r#""Petr""#,
            "null",
            "four",
        ),
    ];
    let text = "\
2026-01-01T10:00:00Z  2  alice  keep  design
  decision: one
  why: w one
  evidence: measured: e one

2025-12-01T08:00:00Z  1  Ivan  keep  -
  decision: two
  why: w two
  evidence: measured: e two

2026-02-01T00:00:00Z  OPS-7  -  keep  -
  decision: three
  why: w three
  evidence: measured: e three

2026-02-01T00:00:00Z  1  Petr  keep  -
  decision: four
  why: w four
  evidence: measured: e four
";
    let json = concat!(
        r#"[{"id":"2","ts":"2026-01-01T10:00:00Z","author":"alice","phase":"design","#,
        r#""decision":"one","why":"w one","evidence_class":"measured","evidence":"e one","#,
        r#""result":"keep"},"#,
        r#"{"id":"1","ts":"2025-12-01T08:00:00Z","author":"Ivan","phase":null,"#,
        r#""decision":"two","why":"w two","evidence_class":"measured","evidence":"e two","#,
        r#""result":"keep"},"#,
        r#"{"id":"OPS-7","ts":"2026-02-01T00:00:00Z","author":"-","phase":null,"#,
        r#""decision":"three","why":"w three","evidence_class":"measured","#,
        r#""evidence":"e three","result":"keep"},"#,
        r#"{"id":"1","ts":"2026-02-01T00:00:00Z","author":"Petr","phase":null,"#,
        r#""decision":"four","why":"w four","evidence_class":"measured","#,
        r#""evidence":"e four","result":"keep"}]"#,
        "\n"
    );

    for (argv, want) in [
        (&["decisions"][..], text),
        (&["decisions", "--json"][..], json),
    ] {
        let stub = Stub::start(vec![decisions_get("project=LGT", &items), actors_alice()]);
        let out = fx.cloud(&plain, &stub).args(argv).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{argv:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), want, "{argv:?}");
        assert_eq!(stderr(&out), "", "{argv:?}");
        assert_eq!(stub.seen().len(), 2, "{argv:?}: {:?}", stub.seen());
    }
}

#[test]
fn cloud_decisions_edges() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let raw = |task: &str| {
        decision_item(
            task,
            "2026-01-01T10:00:00Z",
            "null",
            r#""Ivan""#,
            "null",
            "x",
        )
    };
    let block = |id: &str| {
        format!(
            "2026-01-01T10:00:00Z  {id}  Ivan  keep  -\n  decision: x\n  why: w x\n  evidence: measured: e x\n"
        )
    };

    // Records, or none, without a uuid author: one request, no actor list.
    let none: &[String] = &[];
    let (other, moved) = ([raw("OPS-3")], [raw("OPS-4")]);
    // argv, query, the server's items, stdout, stderr.
    type Case<'a> = (&'a [&'a str], &'a str, &'a [String], String, &'a str);
    let cases: Vec<Case> = vec![
        (&["decisions"], "project=LGT", none, String::new(), ""),
        (
            &["decisions", "--json"],
            "project=LGT",
            none,
            "[]\n".into(),
            "",
        ),
        (
            &["decisions", "--tail", "0"],
            "project=LGT&tail=0",
            none,
            String::new(),
            "",
        ),
        (
            &["decisions", "--task", "1", "--tail", "0"],
            "task=1&project=LGT&tail=0",
            none,
            String::new(),
            "",
        ),
        (
            &["decisions", "--task", "OPS-3"],
            "task=OPS-3&project=LGT",
            &other,
            block("OPS-3"),
            "",
        ),
        (
            &["decisions", "--task", "9", "--tail", "2"],
            "task=9&project=LGT&tail=2",
            &moved,
            block("OPS-4"),
            "note: 9 moved to OPS-4\n",
        ),
        // A moved task without records: nothing, no note.
        (
            &["decisions", "--task", "9"],
            "task=9&project=LGT",
            none,
            String::new(),
            "",
        ),
    ];
    for (argv, query, items, want_stdout, want_stderr) in cases {
        let stub = Stub::start(vec![decisions_get(query, items)]);
        let out = fx.cloud(&plain, &stub).args(argv).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{argv:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), want_stdout, "{argv:?}");
        assert_eq!(stderr(&out), want_stderr, "{argv:?}");
        assert_eq!(stub.seen().len(), 1, "{argv:?}: {:?}", stub.seen());
    }

    let list = "/api/tasks/decisions/list";
    let refused: Vec<(&[&str], Exchange, i32, &str)> = vec![
        (
            &["decisions", "--task", "99", "--tail", "0"],
            Exchange::new(
                "GET",
                &format!("{list}?task=99&project=LGT&tail=0"),
                read_not_found("99"),
            ),
            4,
            "error: task 99 not found\n",
        ),
        (
            &["decisions"],
            Exchange::new(
                "GET",
                &format!("{list}?project=LGT"),
                problem(
                    404,
                    "request.route_not_found",
                    r#"{"kind":"route","id":"/api/tasks/decisions/list"}"#,
                ),
            ),
            1,
            "error: route /api/tasks/decisions/list not found\n",
        ),
        (
            &["decisions"],
            Exchange::new(
                "GET",
                &format!("{list}?project=LGT"),
                problem(409, "projects.git_project", "{}"),
            ),
            1,
            "error: project LGT is mirrored from git; use git mode in its repository\n",
        ),
    ];
    for (argv, exchange, code, want) in refused {
        let stub = Stub::start(vec![exchange]);
        let out = fx.cloud(&plain, &stub).args(argv).output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{argv:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{argv:?}");
        assert_eq!(stderr(&out), want, "{argv:?}");
        assert_eq!(stub.seen().len(), 1, "{argv:?}: {:?}", stub.seen());
    }

    let stub = Stub::start(vec![]);
    let out = fx
        .cloud(&plain, &stub)
        .args(["decisions", "--task", ""])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "error: task  not found\n");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

/// One record of the key check: local id, time in whole seconds, its
/// fraction, author, whether the author is an actor uuid, phase, decision,
/// why, evidence class, evidence, result.
type KeyRecord = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    bool,
    Option<&'static str>,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

/// Already in time order. The two records of task 2 in one second sort the
/// other way round by their text.
#[rustfmt::skip]
const KEY_RECORDS: [KeyRecord; 6] = [
    ("1", "2026-01-01T10:00:00", ".999999", "alice", true, Some("design"),
     r#"say "yes" to C:\temp"#, "it's \"quoted\"", "measured", r"a\b\n", "keep"),
    ("2", "2026-01-01T10:00:01", ".000001", "Иван Петров", false, None,
     "решение: naïve café", "почему — 理由", "inferred", "журнал ✓", "revert"),
    ("2", "2026-01-01T10:00:05", ".5", "alice", true, Some(r#"фаза "two" \"#),
     "third", "w3", "guess", "e3", "open"),
    ("2", "2026-01-01T10:00:07", ".1", "Petr", false, Some("build"),
     "zulu, first in the file", "w4", "measured", "e4", "done"),
    ("2", "2026-01-01T10:00:07", ".9", "alice", true, None,
     "alpha, second in the file", "w5", "inferred", "e5", "open"),
    ("1", "2026-01-01T10:00:09", "", "Petr", false, None,
     "last", "w6", "guess", "e6", "keep"),
];

/// What the server answers for `--task` and `--tail`: the request and, when
/// an item holds an actor uuid, the actor list.
fn key_decisions_script(task: Option<&str>, tail: Option<usize>) -> Vec<Exchange> {
    let mut records: Vec<&KeyRecord> = KEY_RECORDS
        .iter()
        .filter(|r| task.is_none_or(|t| t == r.0))
        .collect();
    if let Some(n) = tail {
        records.drain(..records.len().saturating_sub(n));
    }
    let items: Vec<String> = records
        .iter()
        .enumerate()
        .map(|(position, r)| {
            let &(id, at, fraction, author, uuid, phase, decision, why, class, evidence, result) =
                *r;
            serde_json::json!({
                "id": "0190f0a0-0000-7000-8000-0000000000d1",
                "task": "0190f0a0-0000-7000-8000-000000000015",
                "project_key": "LGT",
                "local_id": id,
                "author_id": uuid.then_some(UUID_A),
                "author_raw": (!uuid).then_some(author),
                "created_at": format!("{at}{fraction}Z"),
                "position": position,
                "phase": phase,
                "decision": decision,
                "why": why,
                "evidence_class": class,
                "evidence": evidence,
                "result": result,
            })
            .to_string()
        })
        .collect();
    let mut query = match task {
        Some(t) => format!("task={t}&project=LGT"),
        None => "project=LGT".to_string(),
    };
    if let Some(n) = tail {
        query.push_str(&format!("&tail={n}"));
    }
    let mut script = vec![decisions_get(&query, &items)];
    if records.iter().any(|r| r.4) {
        script.push(actors_alice());
    }
    script
}

#[test]
fn cloud_key_check_decisions_print_as_in_git_mode() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).args(["add", "Second"]).assert().success();
    fx.yman(&fx.a).args(["done", "2"]).assert().success();

    let compare = |argv: &[&str], script: Vec<Exchange>| {
        let git = fx.yman(&fx.a).args(argv).output().unwrap();
        let requests = script.len();
        let stub = Stub::start(script);
        let cloud = fx.cloud(&plain, &stub).args(argv).output().unwrap();
        assert_eq!(
            cloud.status.code(),
            git.status.code(),
            "{argv:?}: {}",
            stderr(&cloud)
        );
        assert_eq!(stdout(&cloud), stdout(&git), "{argv:?}");
        assert_eq!(stub.seen().len(), requests, "{argv:?}: {:?}", stub.seen());
        git
    };

    // A tracker without records.
    for argv in [&["decisions"][..], &["decisions", "--json"][..]] {
        let empty = vec![decisions_get("project=LGT", &[])];
        let git = compare(argv, empty);
        assert_eq!(git.status.code(), Some(0), "{argv:?}: {}", stderr(&git));
    }

    let y = fx.a.join(".yman");
    for (id, file) in [
        ("1", "5.1.fix-login/decisions.md"),
        ("2", "done/5.2.second/decisions.md"),
    ] {
        let entries: String = KEY_RECORDS
            .iter()
            .filter(|r| r.0 == id)
            .map(|&(_, at, _, author, _, phase, decision, why, class, evidence, result)| {
                let phase = phase.unwrap_or("-");
                format!(
                    "## {at}Z — {author}\n\nphase: {phase}\ndecision: {decision}\nwhy: {why}\nevidence: {class}: {evidence}\nresult: {result}\n\n"
                )
            })
            .collect();
        fx.write(&y.join(file), &entries);
    }
    fx.git(&y, &["add", "-A"]);
    fx.git(&y, &["commit", "-m", "fixture"]);

    // argv, then the `task` and `tail` of its query.
    type Case<'a> = (&'a [&'a str], Option<&'a str>, Option<usize>);
    let cases: [Case; 7] = [
        (&["decisions"], None, None),
        (&["decisions", "--json"], None, None),
        (&["decisions", "--task", "2"], Some("2"), None),
        (&["decisions", "--tail", "2"], None, Some(2)),
        (&["decisions", "--tail", "0"], None, Some(0)),
        (&["decisions", "--tail", "0", "--json"], None, Some(0)),
        (
            &["decisions", "--task", "2", "--json", "--tail", "1"],
            Some("2"),
            Some(1),
        ),
    ];
    for (argv, task, tail) in cases {
        let git = compare(argv, key_decisions_script(task, tail));
        assert_eq!(git.status.code(), Some(0), "{argv:?}: {}", stderr(&git));
        let out = stdout(&git);
        if tail != Some(0) {
            // Two empty outputs must not pass.
            assert!(out.contains("evidence"), "{argv:?}: {out}");
            if argv.contains(&"--json") {
                assert!(out.contains(r#""phase":null"#), "{argv:?}: {out}");
            }
        }
    }

    let argv = ["decisions", "--task", "99"];
    let git = fx.yman(&fx.a).args(argv).output().unwrap();
    assert_eq!(git.status.code(), Some(4), "{}", stderr(&git));
    let stub = Stub::start(vec![Exchange::new(
        "GET",
        "/api/tasks/decisions/list?task=99&project=LGT",
        read_not_found("99"),
    )]);
    let cloud = fx.cloud(&plain, &stub).args(argv).output().unwrap();
    assert_eq!(cloud.status.code(), git.status.code(), "{}", stderr(&cloud));
    assert_eq!(stdout(&cloud), stdout(&git));
    assert_eq!(stderr(&cloud), stderr(&git));
    assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
}

#[test]
fn cloud_key_check_decide_answers_as_git_mode() {
    let fx = common::Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let compare = |argv: &[&str], script: Vec<Exchange>, code: i32| {
        let git = fx.yman(&fx.a).args(argv).output().unwrap();
        assert_eq!(git.status.code(), Some(code), "{argv:?}: {}", stderr(&git));
        let requests = script.len();
        let stub = Stub::start(script);
        let cloud = fx.cloud(&plain, &stub).args(argv).output().unwrap();
        assert_eq!(stdout(&cloud), stdout(&git), "{argv:?}");
        assert_eq!(stderr(&cloud), stderr(&git), "{argv:?}");
        assert_eq!(cloud.status.code(), git.status.code(), "{argv:?}");
        assert_eq!(stub.seen().len(), requests, "{argv:?}: {:?}", stub.seen());
    };

    let mut full = decide_argv(r#"say "да" \"#, "w", "measured: 3x");
    full.extend(["--phase", "design", "--result", "keep"]);
    for argv in [decide_argv("m", "w", "guess: g"), full] {
        compare(&argv, vec![decision_post(decided())], 0);
    }

    // Refused values: no request.
    let mut phase = decide_argv("m", "w", "guess: g");
    phase.extend(["--phase", "a\nb"]);
    for argv in [
        decide_argv("", "w", "guess: g"),
        decide_argv("m", "", "guess: g"),
        decide_argv("m", "w", ""),
        decide_argv("a\nb", "w", "guess: g"),
        decide_argv("m", "a\nb", "guess: g"),
        decide_argv("m", "w", "guess: a\nb"),
        phase,
        decide_argv("m", "w", "hunch: x"),
    ] {
        compare(&argv, vec![], 1);
    }

    let mut unknown = decide_argv("m", "w", "guess: g");
    unknown[1] = "99";
    compare(&unknown, vec![decision_post(not_found("99"))], 4);
}

// `retire`: the scenarios run it against two real clones and a stub server.

const MOVED_TO: &str = "https://ymc.example.test#LGT";
const HINT: &str =
    "error: no .yman.toml here; name the server: yman retire --cloud <URL> --project <KEY>\n";
const RETIRED: &str =
    "retired LGT: refs/tasks/main now points clones to https://ymc.example.test\n";
const ALREADY: &str =
    "LGT is retired already: refs/tasks/main points clones to https://ymc.example.test\n";
const NEVER_PUSHED: &str =
    "warning: commits of this clone that were never pushed; they are not on the server:";
const DIRTY: &str = "warning: .yman has uncommitted changes; they are not on the server";
const CONVERSION: &str = "/api/projects/conversion/get?project=LGT";

fn tasks_head(fx: &common::Fx) -> String {
    fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"])
}

/// `a` and `b` share a tracker with one task; returns the head the server
/// converted.
fn converted() -> (common::Fx, String) {
    let fx = common::Fx::new();
    fx.shared_titles(&["T"]);
    let head = tasks_head(&fx);
    (fx, head)
}

fn conversion_answer(project: &str, head: &str, moved_to: &str) -> Exchange {
    let body = serde_json::json!({
        "project": project,
        "converted_head": head,
        "moved_to": moved_to,
        "converted_at": "2026-12-31T10:00:00Z",
    });
    json_get(CONVERSION, 200, &body.to_string())
}

fn json_get(path: &str, status: u16, body: &str) -> Exchange {
    Exchange::new(
        "GET",
        path,
        Reply::Json {
            status,
            headers: vec![],
            body: body.to_string(),
        },
    )
}

/// A stub that answers the conversion of `head` `times` times.
fn conversion_stub(head: &str, times: usize) -> Stub {
    Stub::start(vec![conversion_answer("LGT", head, MOVED_TO); times])
}

fn retire_flags<'c>(cmd: &'c mut assert_cmd::Command, url: &str) -> &'c mut assert_cmd::Command {
    cmd.env("YMAN_TOKEN", "yms_test")
        .args(["retire", "--cloud", url, "--project", "LGT"])
}

/// `retire` with flags in `dir`, every git call appended to the returned log
/// after `body` ran.
fn retire_logged(
    fx: &common::Fx,
    dir: &Path,
    url: &str,
    body: &str,
) -> (std::process::Output, Vec<String>) {
    let log = fx.tmp.path().join("retire-git.log");
    std::fs::write(&log, "").unwrap();
    let body = format!(
        "printf '%s %s\\n' \"$sub\" \"$*\" >> '{}'\n{body}",
        log.display()
    );
    let mut cmd = fx.yman_shimmed(dir, &body);
    let out = retire_flags(&mut cmd, url).output().unwrap();
    let calls = std::fs::read_to_string(&log).unwrap();
    (out, calls.lines().map(str::to_string).collect())
}

fn pushes(calls: &[String]) -> usize {
    calls.iter().filter(|c| c.starts_with("push ")).count()
}

/// Retire with `conversion` naming `head`, run in `a` with flags.
fn retire_in_a(fx: &common::Fx, head: &str) -> std::process::Output {
    let stub = conversion_stub(head, 1);
    retire_flags(&mut fx.yman(&fx.a), &stub.url())
        .output()
        .unwrap()
}

fn assert_out(out: &std::process::Output, code: i32, want_out: &str, want_err: &str) {
    assert_eq!(out.status.code(), Some(code), "{}", stderr(out));
    assert_eq!(stdout(out), want_out);
    assert_eq!(stderr(out), want_err);
}

#[test]
fn retire_wants_both_flags_with_values() {
    let fx = common::Fx::new();
    let stub = Stub::start(vec![]);
    let url = stub.url();
    for args in [
        &["retire", "--cloud", &url][..],
        &["retire", "--project", "LGT"],
        &["retire", "--cloud", "", "--project", "LGT"],
        &["retire", "--cloud", &url, "--project", ""],
    ] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{args:?}");
    }
    assert!(stub.seen().is_empty());
}

#[test]
fn retire_without_a_target_hints_at_the_flags() {
    let fx = common::Fx::new();
    let stub = Stub::start(vec![]);
    let run = |dir: &Path| {
        let out = fx
            .yman(dir)
            .env("YMAN_URL", stub.url())
            .env("YMAN_PROJECT", "LGT")
            .env("YMAN_TOKEN", "yms_test")
            .arg("retire")
            .output()
            .unwrap();
        assert_out(&out, 1, "", HINT);
    };
    run(&fx.a);
    fx.yman(&fx.a).arg("init").assert().success();
    run(&fx.a);
    std::fs::write(fx.a.join(".yman.toml"), "backend = \"git\"\n").unwrap();
    run(&fx.a);
    assert!(stub.seen().is_empty());
}

/// The `ls-tree` lines of `rev` on origin, the hash of `config.toml` blanked:
/// its mode and every other entry must come through as they were.
fn tree_but_config(fx: &common::Fx, rev: &str) -> Vec<String> {
    fx.git(&fx.remote, &["ls-tree", rev])
        .lines()
        .map(|line| match line.split_once('\t') {
            Some((meta, name @ "config.toml")) => {
                let kind = meta.rsplit_once(' ').unwrap().0;
                format!("{kind}\t{name}")
            }
            _ => line.to_string(),
        })
        .collect()
}

fn assert_same_tree_but_config(fx: &common::Fx, head: &str, tombstone: &str) {
    assert_eq!(tree_but_config(fx, tombstone), tree_but_config(fx, head));
    let blob = |rev: &str| fx.git(&fx.remote, &["rev-parse", &format!("{rev}:config.toml")]);
    assert_ne!(blob(tombstone), blob(head));
}

#[test]
fn retire_publishes_the_tombstone_once() {
    let (fx, head) = converted();
    let config = fx.read(&fx.a.join(".yman/config.toml"));
    let stub = conversion_stub(&head, 2);

    let (out, calls) = retire_logged(&fx, &fx.a, &stub.url(), "");
    assert_out(&out, 0, RETIRED, "");
    assert_eq!(pushes(&calls), 1, "{calls:?}");
    for call in &calls {
        let words: Vec<&str> = call.split(' ').collect();
        assert!(
            !words
                .iter()
                .any(|w| *w == "-f" || w.starts_with("--force") || w.starts_with('+')),
            "{call}"
        );
    }

    let tombstone = tasks_head(&fx);
    let parents = fx.git(
        &fx.remote,
        &["rev-list", "--parents", "-n", "1", &tombstone],
    );
    assert_eq!(parents, format!("{tombstone} {head}"));
    assert_same_tree_but_config(&fx, &head, &tombstone);
    let want = config.replacen(
        "version = 2\n",
        &format!("version = 0\nmoved_to = \"{MOVED_TO}\"\n"),
        1,
    );
    assert_eq!(
        fx.git(
            &fx.remote,
            &["cat-file", "blob", &format!("{tombstone}:config.toml")]
        ),
        want.trim_end()
    );
    assert_eq!(
        fx.git(&fx.remote, &["log", "-1", "--format=%s", &tombstone]),
        "yman: moved to https://ymc.example.test (project LGT)"
    );
    // Git itself mirrors the push through the refspec of `init`.
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/remote"]), tombstone);
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), head);

    let (out, calls) = retire_logged(&fx, &fx.a, &stub.url(), "");
    assert_out(&out, 0, ALREADY, "");
    assert_eq!(pushes(&calls), 0, "{calls:?}");
    assert_eq!(tasks_head(&fx), tombstone);

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_out(
        &out,
        1,
        "",
        "error: this tracker moved to https://ymc.example.test (project LGT); pull the repository to get .yman.toml\n",
    );
}

#[test]
fn retire_takes_its_target_from_the_file_or_the_flags() {
    let toml = |url: &str, project: &str| {
        format!("backend = \"cloud\"\nurl = \"{url}\"\nproject = \"{project}\"\n")
    };
    let by_file = |fx: &common::Fx, root: &Path, dir: &Path, head: &str| {
        let stub = conversion_stub(head, 1);
        std::fs::write(root.join(".yman.toml"), toml(&stub.url(), "LGT")).unwrap();
        let out = fx
            .yman(dir)
            .env("YMAN_TOKEN", "yms_test")
            // Not read: they would name a server that refuses.
            .env("YMAN_URL", common::stub::refused_url())
            .env("YMAN_PROJECT", "XYZ")
            .arg("retire")
            .output()
            .unwrap();
        assert_out(&out, 0, RETIRED, "");
        assert_eq!(stub.seen().len(), 1);
    };

    // Only the file, no `.yman`.
    let (fx, head) = converted();
    let c = fx.tmp.path().join("c");
    fx.git(fx.tmp.path(), &["clone", fx.remote.to_str().unwrap(), "c"]);
    by_file(&fx, &c, &c, &head);
    assert!(!c.join(".yman").exists());

    // Both: the file is the target, and no "left over" warning.
    let (fx, head) = converted();
    by_file(&fx, &fx.a, &fx.a, &head);

    // From a subdirectory and from inside `.yman`.
    let (fx, head) = converted();
    let sub = fx.a.join("sub/dir");
    std::fs::create_dir_all(&sub).unwrap();
    by_file(&fx, &fx.a, &sub, &head);
    let (fx, head) = converted();
    by_file(&fx, &fx.a, &fx.a.join(".yman"), &head);

    // The flags win over a file that names another target.
    let (fx, head) = converted();
    std::fs::write(
        fx.a.join(".yman.toml"),
        toml(&common::stub::refused_url(), "XYZ"),
    )
    .unwrap();
    assert_out(&retire_in_a(&fx, &head), 0, RETIRED, "");
}

#[test]
fn retire_needs_a_repository_an_origin_and_a_token() {
    let fx = common::Fx::new();
    let stub = Stub::start(vec![]);
    let url = stub.url();

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let out = retire_flags(&mut fx.yman(&plain), &url).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with("error: not inside a git repository"),
        "{}",
        stderr(&out)
    );
    assert_eq!(stderr(&out).matches("error: ").count(), 1);

    let out = fx
        .yman(&fx.a)
        .args(["retire", "--cloud", &url, "--project", "LGT"])
        .output()
        .unwrap();
    assert_out(
        &out,
        1,
        "",
        &format!("error: no token for {url}; set YMAN_TOKEN or run: yman login\n"),
    );

    fx.git(&fx.a, &["remote", "remove", "origin"]);
    let out = retire_flags(&mut fx.yman(&fx.a), &url).output().unwrap();
    assert_out(
        &out,
        1,
        "",
        "error: no \"origin\" remote; retire publishes to origin\n",
    );
    assert!(stub.seen().is_empty());
}

#[test]
fn retire_reports_what_the_server_says_and_pushes_nothing() {
    let (fx, head) = converted();
    let coded = |status, code: &str, params: &str| {
        json_get(
            CONVERSION,
            status,
            &format!(r#"{{"code":"{code}","params":{params},"detail":"d"}}"#),
        )
    };
    for (exchange, want) in [
        (
            coded(404, "projects.conversion_not_found", r#"{"key":"LGT"}"#),
            "error: project LGT was not converted from git; nothing to retire\n",
        ),
        (
            coded(
                409,
                "projects.git_project",
                r#"{"key":"LGT","git_url":"g"}"#,
            ),
            "error: project LGT is mirrored from git; use git mode in its repository\n",
        ),
        (
            coded(
                404,
                "request.route_not_found",
                r#"{"kind":"route","id":"/api/projects/conversion/get"}"#,
            ),
            "error: route /api/projects/conversion/get not found\n",
        ),
    ] {
        let stub = Stub::start(vec![exchange]);
        let (out, calls) = retire_logged(&fx, &fx.a, &stub.url(), "");
        assert_out(&out, 1, "", want);
        assert_eq!(pushes(&calls), 0, "{calls:?}");
    }

    let url = common::stub::refused_url();
    let (out, calls) = retire_logged(&fx, &fx.a, &url, "");
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with(&format!("error: cannot reach {url}: ")),
        "{}",
        stderr(&out)
    );
    assert_eq!(pushes(&calls), 0, "{calls:?}");
    assert_eq!(tasks_head(&fx), head);
}

#[test]
fn retire_checks_the_answer_before_it_touches_git() {
    let (fx, head) = converted();
    let short = &head[1..];
    let not_hex = format!("z{short}");
    for (project, converted_head, moved_to) in [
        ("XYZ", head.as_str(), MOVED_TO),
        ("LGT", short, MOVED_TO),
        ("LGT", not_hex.as_str(), MOVED_TO),
        ("LGT", head.as_str(), "https://ymc.example.test"),
        ("LGT", head.as_str(), "ftp://ymc.example.test#LGT"),
        (
            "LGT",
            head.as_str(),
            "https://user:secret@ymc.example.test#LGT",
        ),
        ("LGT", head.as_str(), "https://ymc.example.test#XYZ"),
    ] {
        let stub = Stub::start(vec![conversion_answer(project, converted_head, moved_to)]);
        let url = stub.url();
        let (out, calls) = retire_logged(&fx, &fx.a, &url, "");
        assert_out(
            &out,
            1,
            "",
            &format!(
                "error: unexpected answer from {url}; the server may be newer than this yman\n"
            ),
        );
        assert_eq!(pushes(&calls), 0, "{project} {converted_head} {moved_to}");
        assert!(
            !calls.iter().any(|c| c.starts_with("ls-remote ")),
            "{calls:?}"
        );
    }
}

#[test]
fn retire_without_a_tasks_ref_on_origin_has_nothing_to_retire() {
    let (fx, head) = converted();
    let gone = "error: origin has no refs/tasks/main; nothing to retire\n";
    fx.git(&fx.remote, &["update-ref", "-d", "refs/tasks/main"]);
    assert_out(&retire_in_a(&fx, &head), 1, "", gone);

    // `ls-remote` matches the tail of a longer name too.
    fx.git(&fx.remote, &["update-ref", "refs/x/refs/tasks/main", &head]);
    assert_out(&retire_in_a(&fx, &head), 1, "", gone);
}

/// The first line of the refusal of a head other than the converted one.
fn other_head_line(head: &str, converted: &str) -> String {
    format!(
        "error: refs/tasks/main is at {head}, but the server converted {converted}; nothing pushed\n"
    )
}

const BY_HAND: &str = "these commits are not on the server; enter their changes there by hand:\n";
const NOT_IN_HISTORY: &str = "the converted commit is not in the history of refs/tasks/main; its changes may be missing on the server\n";

/// `  <short hash> <author>, <date>: <subject>` of the commit at `rev`.
fn commit_line(fx: &common::Fx, dir: &Path, rev: &str) -> String {
    let format = "--format=  %h %an, %ad: %s";
    fx.git(dir, &["log", "-1", "--date=short", format, rev]) + "\n"
}

#[test]
fn retire_refuses_a_head_the_server_did_not_convert() {
    // Ahead of the converted head.
    let (fx, converted_head) = converted();
    for title in ["U", "V"] {
        fx.yman(&fx.b).args(["add", title]).assert().success();
    }
    fx.yman(&fx.b).arg("sync").assert().success();
    let head = tasks_head(&fx);
    let lines =
        commit_line(&fx, &fx.remote, &format!("{head}~1")) + &commit_line(&fx, &fx.remote, &head);
    let want = other_head_line(&head, &converted_head) + BY_HAND + &lines;
    let stub = conversion_stub(&converted_head, 1);
    let (out, calls) = retire_logged(&fx, &fx.a, &stub.url(), "");
    assert_out(&out, 1, "", &want);
    assert_eq!(pushes(&calls), 0, "{calls:?}");
    assert_eq!(tasks_head(&fx), head);

    // Another history.
    let (fx, converted_head) = converted();
    let tree = format!("{converted_head}^{{tree}}");
    let other = fx.git(&fx.a, &["commit-tree", &tree, "-m", "other"]);
    fx.git(
        &fx.a,
        &["push", "-f", "origin", &format!("{other}:refs/tasks/main")],
    );
    let want = other_head_line(&other, &converted_head) + NOT_IN_HISTORY;
    assert_out(&retire_in_a(&fx, &converted_head), 1, "", &want);
    assert_eq!(tasks_head(&fx), other);
}

#[test]
fn retire_refuses_another_tombstone() {
    // A tombstone with another address is not replaced.
    let (fx, converted_head) = converted();
    let stub = Stub::start(vec![conversion_answer(
        "LGT",
        &converted_head,
        "https://old.example.test#LGT",
    )]);
    retire_flags(&mut fx.yman(&fx.a), &stub.url())
        .assert()
        .success();
    let old = tasks_head(&fx);
    let want =
        other_head_line(&old, &converted_head) + BY_HAND + &commit_line(&fx, &fx.remote, &old);
    assert_out(&retire_in_a(&fx, &converted_head), 1, "", &want);
    assert_eq!(tasks_head(&fx), old);

    // Our address on another parent: the tombstone of `converted_head`, asked
    // about its parent's parent.
    let (fx, first) = converted();
    fx.yman(&fx.a).args(["add", "U"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let second = tasks_head(&fx);
    assert_out(&retire_in_a(&fx, &second), 0, RETIRED, "");
    let tombstone = tasks_head(&fx);
    let want = other_head_line(&tombstone, &first)
        + BY_HAND
        + &commit_line(&fx, &fx.remote, &second)
        + &commit_line(&fx, &fx.remote, &tombstone);
    assert_out(&retire_in_a(&fx, &first), 1, "", &want);
    assert_eq!(tasks_head(&fx), tombstone);
}

#[test]
fn retire_keeps_the_rest_of_config_toml() {
    let fx = common::Fx::new();
    let text = "# kept\r\nmoved_to = \"https://old.example.test#OLD\"\r\nversion = 2\r\n\r\n\
                [ids]\r\nscheme = \"seq\" # kept too\r\nrandom_len = 4\r\n\r\n\
                [statuses]\r\nlist = [\"todo\", \"doing\", \"done\"]\r\ndefault = \"todo\"\r\n\r\n\
                [extra]\r\nversion = 7\r\n";
    fx.shared(|| fx.set_config(&fx.a, text));
    let head = tasks_head(&fx);
    let out = retire_in_a(&fx, &head);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let want = text
        .replace("moved_to = \"https://old.example.test#OLD\"\r\n", "")
        .replacen(
            "version = 2\r\n",
            &format!("version = 0\r\nmoved_to = \"{MOVED_TO}\"\r\n"),
            1,
        );
    let blob = fx.git(
        &fx.remote,
        &["cat-file", "blob", "refs/tasks/main:config.toml"],
    );
    assert_eq!(blob, want.trim_end());
}

/// The head after `a` committed a file `name` and an executable `config.toml`.
#[cfg(unix)]
fn converted_with(name: &std::ffi::OsStr) -> (common::Fx, String) {
    let fx = common::Fx::new();
    fx.shared(|| {
        let ydir = fx.a.join(".yman");
        std::fs::write(ydir.join(name), "x\n").unwrap();
        // On disk too, or `sync` would commit the mode away.
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(ydir.join("config.toml"), mode).unwrap();
        fx.git(&ydir, &["add", "-A"]);
        fx.git(&ydir, &["commit", "-q", "--no-verify", "-m", "odd"]);
    });
    let head = tasks_head(&fx);
    (fx, head)
}

#[cfg(unix)]
#[test]
fn retire_keeps_modes_and_a_name_with_a_tab() {
    let (fx, head) = converted_with("a\tb".as_ref());
    assert!(
        fx.git(&fx.remote, &["ls-tree", &head])
            .contains("100755 blob")
    );
    assert_out(&retire_in_a(&fx, &head), 0, RETIRED, "");
    assert_same_tree_but_config(&fx, &head, &tasks_head(&fx));
}

// macOS file systems refuse such a name.
#[cfg(target_os = "linux")]
#[test]
fn retire_refuses_a_name_it_cannot_copy() {
    use std::os::unix::ffi::OsStrExt;
    let (fx, head) = converted_with(std::ffi::OsStr::from_bytes(b"x\xff"));
    let (out, calls) = retire_recorded(&fx, &head);
    assert_out(
        &out,
        1,
        "",
        "error: cannot mark config.toml as moved; nothing pushed\n",
    );
    assert_eq!(pushes(&calls), 0, "{calls:?}");
    assert_eq!(tasks_head(&fx), head);
}

/// A partial clone holds no blob of the files `retire` only copies.
#[test]
fn retire_works_in_a_partial_clone_without_yman() {
    let (fx, head) = converted();
    fx.git(&fx.remote, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", fx.remote.display());
    fx.git(
        fx.tmp.path(),
        &["clone", "-q", "--filter=blob:none", &url, "partial"],
    );
    let partial = fx.tmp.path().join("partial");
    let stub = conversion_stub(&head, 1);
    let out = retire_flags(&mut fx.yman(&partial), &stub.url())
        .output()
        .unwrap();
    assert_out(&out, 0, RETIRED, "");
    assert_same_tree_but_config(&fx, &head, &tasks_head(&fx));
}

#[test]
fn retire_leaves_the_index_of_yman_byte_for_byte() {
    let (fx, head) = converted();
    let index = fx.a.join(".git/worktrees/-yman/index");
    // The stat data of the entry is stale, so a plain `git status` would
    // write the index again.
    std::fs::File::options()
        .write(true)
        .open(fx.a.join(".yman/config.toml"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000))
        .unwrap();
    let before = std::fs::read(&index).unwrap();
    assert_out(&retire_in_a(&fx, &head), 0, RETIRED, "");
    assert_eq!(std::fs::read(&index).unwrap(), before);
}

#[test]
fn retire_publishes_the_real_commit_not_its_replacement() {
    let (fx, head, unread) = unread_commit();
    let tree = format!("{unread}^{{tree}}");
    let other = fx.git(&fx.b, &["commit-tree", &tree, "-m", "other"]);
    fx.git(
        &fx.b,
        &["push", "-q", "origin", &format!("{other}:refs/race/o")],
    );
    fx.git(&fx.a, &["fetch", "-q", "origin", "refs/race/o"]);
    fx.git(&fx.a, &["replace", &head, &other]);

    let out = retire_in_a(&fx, &head);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), RETIRED);
    assert_same_tree_but_config(&fx, &head, &tasks_head(&fx));
}

#[test]
fn retire_publishes_no_tag() {
    let (fx, head) = converted();
    fx.git(&fx.a, &["tag", "-a", "v1", "-m", "v1", &head]);
    fx.git(&fx.a, &["config", "push.followTags", "true"]);
    assert_out(&retire_in_a(&fx, &head), 0, RETIRED, "");
    assert_eq!(fx.git(&fx.remote, &["tag", "--list"]), "");
}

/// What `retire` must leave alone in clone `a`.
fn snapshot(fx: &common::Fx) -> Vec<String> {
    let a = &fx.a;
    let ydir = a.join(".yman");
    let gitdir = a.join(".git/worktrees/-yman");
    let file = |path: std::path::PathBuf| format!("{:?}", std::fs::read(path).ok());
    let mut state = vec![
        fx.git_try(a, &["rev-parse", "refs/yman/local"]).1,
        fx.git(a, &["for-each-ref", "refs/heads"]),
        file(a.join(".git/FETCH_HEAD")),
        file(a.join(".git/index")),
        file(gitdir.join("MERGE_HEAD")),
    ];
    if ydir.exists() {
        state.push(fx.git(&ydir, &["status", "--porcelain"]));
        state.push(fx.git(&ydir, &["ls-files", "--stage"]));
    }
    state
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ydir {
    Missing,
    Clean,
    Dirty,
    Unsynced,
    Merging,
}

#[test]
fn retire_leaves_the_clone_as_it_was() {
    use Ydir::*;
    for state in [Missing, Clean, Dirty, Unsynced, Merging] {
        for refused in [false, true] {
            let (fx, first) = converted();
            fx.git(&fx.a, &["fetch", "origin"]);
            match state {
                Clean => {}
                Missing => {
                    fx.git(&fx.a, &["worktree", "remove", "--force", ".yman"]);
                }
                Dirty => {
                    std::fs::write(fx.a.join(".yman/notes"), "x\n").unwrap();
                }
                Unsynced => {
                    fx.yman(&fx.a).args(["add", "Mine"]).assert().success();
                }
                Merging => {
                    for (clone, text) in [(&fx.b, "from B"), (&fx.a, "from A")] {
                        fx.yman(clone)
                            .args(["state", "set", "-m", text])
                            .assert()
                            .success();
                    }
                    fx.yman(&fx.b).arg("sync").assert().success();
                    fx.yman(&fx.a).arg("sync").assert().code(3);
                }
            }
            // A head `a` has not seen, so that a moved `refs/yman/remote`
            // shows.
            if refused && state != Merging {
                fx.yman(&fx.b).args(["add", "Theirs"]).assert().success();
                fx.yman(&fx.b).arg("sync").assert().success();
            }
            let head = tasks_head(&fx);
            let converted_head = if refused { &first } else { &head };
            let seen = fx.git(&fx.a, &["rev-parse", "refs/yman/remote"]);
            let before = snapshot(&fx);

            let out = retire_in_a(&fx, converted_head);
            let context = format!("{state:?} refused={refused}: {}", stderr(&out));
            assert_eq!(snapshot(&fx), before, "{context}");
            if refused {
                assert_eq!(out.status.code(), Some(1), "{context}");
                assert_eq!(tasks_head(&fx), head, "{context}");
                assert_eq!(
                    fx.git(&fx.a, &["rev-parse", "refs/yman/remote"]),
                    seen,
                    "{context}"
                );
                continue;
            }
            assert_eq!(out.status.code(), Some(0), "{context}");
            assert_eq!(stdout(&out), RETIRED, "{context}");
            assert_eq!(
                fx.git(&fx.a, &["rev-parse", "refs/yman/remote"]),
                tasks_head(&fx)
            );
            let dirty = matches!(state, Dirty | Merging);
            let unpushed = matches!(state, Unsynced | Merging);
            let mut want = String::new();
            if unpushed {
                let local = commit_line(&fx, &fx.a, "refs/yman/local");
                want = format!("{NEVER_PUSHED}\n{local}");
            }
            if dirty {
                want += &format!("{DIRTY}\n");
            }
            assert_eq!(stderr(&out), want, "{context}");

            // The repeat names them again.
            let out = retire_in_a(&fx, converted_head);
            assert_out(&out, 0, ALREADY, &want);
        }
    }
}

/// A shim body that runs the real push and then fails as a lost connection.
const LOST: &str = "if [ \"$sub\" = push ]; then PATH=\"$YMAN_REAL_PATH\" git \"$@\"; exit 128; fi";

#[test]
fn retire_succeeds_when_the_connection_is_lost_after_the_push() {
    let (fx, head) = converted();
    let stub = conversion_stub(&head, 2);
    let (out, _) = retire_logged(&fx, &fx.a, &stub.url(), LOST);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), RETIRED);
    assert_ne!(tasks_head(&fx), head);
    let out = retire_flags(&mut fx.yman(&fx.a), &stub.url())
        .output()
        .unwrap();
    assert_out(&out, 0, ALREADY, "");
}

#[test]
fn retire_says_when_the_outcome_is_unknown() {
    let (fx, head) = converted();
    let stub = conversion_stub(&head, 1);
    let mark = fx.tmp.path().join("pushed");
    let body = format!(
        "if [ \"$sub\" = push ]; then : > '{0}'; exit 128; fi\n\
         if [ \"$sub\" = ls-remote ] && [ -e '{0}' ]; then exit 128; fi",
        mark.display()
    );
    let (out, _) = retire_logged(&fx, &fx.a, &stub.url(), &body);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).ends_with(
            "error: push failed, and refs/tasks/main could not be read again; run: yman retire\n"
        ),
        "{}",
        stderr(&out)
    );
}

#[test]
fn retire_says_when_a_pushed_tombstone_cannot_be_read_back() {
    let (fx, head) = converted();
    let stub = conversion_stub(&head, 1);
    let mark = fx.tmp.path().join("pushed");
    let body = format!(
        "if [ \"$sub\" = push ]; then : > '{0}'; fi\n\
         if [ \"$sub\" = ls-remote ] && [ -e '{0}' ]; then exit 128; fi",
        mark.display()
    );
    let (out, _) = retire_logged(&fx, &fx.a, &stub.url(), &body);
    assert_out(
        &out,
        1,
        "",
        "error: the tombstone was pushed, but refs/tasks/main could not be read again; run: yman retire\n",
    );
    assert_ne!(tasks_head(&fx), head);
}

#[test]
fn retire_says_when_the_ref_moved_and_moved_back() {
    let (fx, head) = converted();
    let stub = conversion_stub(&head, 1);
    let body = "if [ \"$sub\" = push ]; then\n\
                printf '!\\tx:refs/tasks/main\\t[rejected] (fetch first)\\n'; exit 1; fi";
    let (out, _) = retire_logged(&fx, &fx.a, &stub.url(), body);
    assert_out(
        &out,
        1,
        "",
        "error: refs/tasks/main moved during the push; run: yman retire\n",
    );
}

#[test]
fn retire_stops_when_origin_declines_the_push() {
    let (fx, head) = converted();
    fx.pre_receive_hook("echo 'no tombstones here' >&2; exit 1");
    let out = retire_in_a(&fx, &head);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    for part in [
        "no tombstones here",
        "  ! [remote rejected] tombstone -> refs/tasks/main (pre-receive hook declined)\n",
        "error: push failed\n",
    ] {
        assert!(stderr(&out).contains(part), "{}", stderr(&out));
    }
    assert_eq!(tasks_head(&fx), head);
}

#[test]
fn retire_without_a_git_identity_pushes_nothing() {
    let (fx, head) = converted();
    fx.git(&fx.a, &["config", "--unset", "user.name"]);
    fx.git(&fx.a, &["config", "--unset", "user.email"]);
    let global = fx.tmp.path().join("no-identity");
    std::fs::write(&global, "[user]\n\tuseConfigOnly = true\n").unwrap();
    let stub = conversion_stub(&head, 1);
    let mut cmd = fx.yman(&fx.a);
    cmd.env("GIT_CONFIG_GLOBAL", &global);
    let out = retire_flags(&mut cmd, &stub.url()).output().unwrap();
    assert_out(
        &out,
        1,
        "",
        "error: git identity missing; run: git config --global user.name \"…\" && git config --global user.email \"…\"\n",
    );
    assert_eq!(tasks_head(&fx), head);
}

/// A copy of origin that `a` pushes to, while it still fetches from origin.
fn push_elsewhere(fx: &common::Fx) -> std::path::PathBuf {
    let other = fx.tmp.path().join("other.git");
    let origin = fx.remote.to_str().unwrap();
    fx.git(fx.tmp.path(), &["clone", "--mirror", origin, "other.git"]);
    fx.git(
        &fx.a,
        &["config", "remote.origin.pushurl", other.to_str().unwrap()],
    );
    other
}

#[test]
fn retire_with_a_push_url_that_accepts_says_where_the_tombstone_went() {
    let (fx, head) = converted();
    let other = push_elsewhere(&fx);
    assert_out(
        &retire_in_a(&fx, &head),
        1,
        "",
        "error: the tombstone was pushed to the push address, but origin pushes to another address than it fetches from; refs/tasks/main at the fetch address is unchanged\n",
    );
    assert_eq!(tasks_head(&fx), head);
    assert_ne!(fx.git(&other, &["rev-parse", "refs/tasks/main"]), head);
}

/// A shim body that runs the real push and then moves origin's ref to `to`.
fn moved_after_the_push(fx: &common::Fx, to: &str) -> String {
    format!(
        "if [ \"$sub\" = push ]; then PATH=\"$YMAN_REAL_PATH\" git \"$@\" || exit; \
         PATH=\"$YMAN_REAL_PATH\" git --git-dir='{}' update-ref refs/tasks/main {to}; exit; fi",
        fx.remote.display()
    )
}

#[test]
fn retire_says_when_the_ref_was_put_back_after_the_push() {
    let (fx, head) = converted();
    let stub = conversion_stub(&head, 1);
    let body = moved_after_the_push(&fx, &head);
    let (out, calls) = retire_logged(&fx, &fx.a, &stub.url(), &body);
    assert_out(
        &out,
        1,
        "",
        "error: the tombstone was pushed, but refs/tasks/main is still the converted commit; run: yman retire\n",
    );
    assert_eq!(pushes(&calls), 1, "{calls:?}");
}

/// The tombstone is no change to enter by hand; the commit on top of it is.
#[test]
fn retire_lists_only_what_came_on_top_of_its_tombstone() {
    let (fx, head) = converted();
    let stub = conversion_stub(&head, 1);
    let on_top = "$(PATH=\"$YMAN_REAL_PATH\" git --git-dir=\"$R\" commit-tree -p refs/tasks/main \
                  -m on-top 'refs/tasks/main^{tree}')";
    let body = format!(
        "R='{}'\n{}",
        fx.remote.display(),
        moved_after_the_push(&fx, on_top)
    );
    let (out, _) = retire_logged(&fx, &fx.a, &stub.url(), &body);
    let top = tasks_head(&fx);
    let want = other_head_line(&top, &head).replace("nothing pushed", "the tombstone was pushed")
        + BY_HAND
        + &commit_line(&fx, &fx.remote, &top);
    assert_out(&out, 1, "", &want);
}

#[test]
fn retire_with_a_push_url_that_refuses_says_it_is_another_address() {
    let (fx, head) = converted();
    let other = push_elsewhere(&fx);
    let tree = format!("{head}^{{tree}}");
    let ahead = fx.git(&other, &["commit-tree", &tree, "-p", &head, "-m", "ahead"]);
    fx.git(&other, &["update-ref", "refs/tasks/main", &ahead]);
    assert_out(
        &retire_in_a(&fx, &head),
        1,
        "",
        "error: origin pushes to another address than it fetches from; refs/tasks/main at the fetch address is unchanged\n",
    );
    assert_eq!(fx.git(&other, &["rev-parse", "refs/tasks/main"]), ahead);
    assert_eq!(tasks_head(&fx), head);
}

#[test]
fn retire_with_another_spelling_of_origin_as_push_url_retires() {
    let (fx, head) = converted();
    let url = format!("file://{}", fx.remote.display());
    fx.git(&fx.a, &["config", "remote.origin.pushurl", &url]);
    assert_out(&retire_in_a(&fx, &head), 0, RETIRED, "");
    assert_ne!(tasks_head(&fx), head);
}

#[test]
fn retire_prints_no_token_and_no_password() {
    let fx = common::Fx::new();
    let head = "0".repeat(40);
    let passwords = ["secret", "sec/ret", "se'cret", "sec ret"];
    let clean = |out: &std::process::Output| {
        for text in [stdout(out), stderr(out)] {
            for password in passwords {
                assert!(!text.contains(password), "{text}");
            }
            assert!(!text.contains("yms_test"), "{text}");
        }
    };

    // The user part before the scheme.
    let url = "user:secret@https://host";
    let out = retire_flags(&mut fx.yman(&fx.a), url).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("url \"https://host\" is not https://"),
        "{}",
        stderr(&out)
    );
    clean(&out);

    let closed = common::stub::refused_url();
    let address = closed.strip_prefix("http://").unwrap();
    for password in passwords {
        let origin = format!("http://user:{password}@{address}/x");
        fx.git(&fx.a, &["remote", "set-url", "origin", &origin]);
        let out = retire_in_a(&fx, &head);
        assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
        assert!(
            stderr(&out).ends_with("error: fetch failed\n"),
            "{}",
            stderr(&out)
        );
        clean(&out);

        let url = format!("https://user:{password}@host");
        let out = retire_flags(&mut fx.yman(&fx.a), &url).output().unwrap();
        assert_out(
            &out,
            1,
            "",
            "error: invalid --cloud: url \"https://host\" is not https://<host>[:<port>] (http is allowed only for localhost and 127.0.0.1)\n",
        );
        clean(&out);

        let file = fx.a.join(".yman.toml");
        let toml = format!("backend = \"cloud\"\nurl = \"{url}\"\nproject = \"LGT\"\n");
        std::fs::write(&file, toml).unwrap();
        let out = fx.yman(&fx.a).arg("retire").output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
        assert!(
            stderr(&out).contains(": url \"https://host\" is not https://"),
            "{}",
            stderr(&out)
        );
        clean(&out);
        std::fs::remove_file(&file).unwrap();
    }
}

// The key check of `retire`: origin holds a commit the server never read,
// whenever it arrives, and nothing is pushed over it.

/// `converted()`, and one more commit of `b` parked on origin as refs/race/b,
/// leaving refs/tasks/main alone. Returns the converted head and the parked one.
fn unread_commit() -> (common::Fx, String, String) {
    let (fx, converted_head) = converted();
    fx.yman(&fx.b).args(["add", "Unread"]).assert().success();
    fx.git(
        &fx.b,
        &["push", "-q", "origin", "refs/yman/local:refs/race/b"],
    );
    let unread = fx.git(&fx.remote, &["rev-parse", "refs/race/b"]);
    assert_eq!(tasks_head(&fx), converted_head);
    (fx, converted_head, unread)
}

/// A wrapper or hook body that moves origin's refs/tasks/main to `to`, the
/// first time only.
fn advance_once(to: &str) -> String {
    format!(
        "[ -e \"$MARK\" ] || {{ touch \"$MARK\"; \
         git --git-dir=\"$R\" update-ref refs/tasks/main {to}; }}"
    )
}

/// `retire` in `a` with flags, and every git call it made.
fn retire_recorded(fx: &common::Fx, converted_head: &str) -> (std::process::Output, Vec<String>) {
    let stub = conversion_stub(converted_head, 1);
    retire_logged(fx, &fx.a, &stub.url(), "")
}

fn assert_never_forced(calls: &[String]) {
    assert!(
        calls.iter().any(|c| c.starts_with("ls-remote ")),
        "the shim logged no call of retire: {calls:?}"
    );
    assert!(!calls.iter().any(|c| c.contains("--force")), "{calls:?}");
}

/// The refusal of the parked commit, which is ahead of the converted head.
fn unread_refusal(fx: &common::Fx, converted_head: &str, unread: &str) -> String {
    other_head_line(unread, converted_head) + BY_HAND + &commit_line(fx, &fx.remote, unread)
}

/// The ref still holds the unread commit, the refusal ends stderr, stdout is
/// empty and the exit code is 1.
fn assert_kept(fx: &common::Fx, out: &std::process::Output, unread: &str, refusal: &str) {
    assert_eq!(tasks_head(fx), unread, "{}", stderr(out));
    assert_eq!(out.status.code(), Some(1), "{}", stderr(out));
    assert_eq!(stdout(out), "");
    assert!(stderr(out).ends_with(refusal), "{}", stderr(out));
}

#[test]
fn retire_key_check_commit_there_before_the_command() {
    let (fx, converted_head, unread) = unread_commit();
    fx.git(&fx.remote, &["update-ref", "refs/tasks/main", &unread]);
    let pushes = fx.wrap_origin_program(&fx.a, "receive-pack", "");

    let (out, calls) = retire_recorded(&fx, &converted_head);
    let refusal = unread_refusal(&fx, &converted_head, &unread);
    assert_kept(&fx, &out, &unread, &refusal);
    assert_eq!(stderr(&out), refusal);
    assert_eq!(fx.runs(&pushes), 0, "no push attempted");
    assert_never_forced(&calls);
}

#[test]
fn retire_key_check_head_without_the_converted_commit() {
    let (fx, converted_head, unread) = unread_commit();
    let tree = format!("{unread}^{{tree}}");
    let orphan = fx.git(&fx.b, &["commit-tree", &tree, "-m", "orphan"]);
    fx.git(
        &fx.b,
        &["push", "-q", "origin", &format!("{orphan}:refs/race/o")],
    );
    fx.git(&fx.remote, &["update-ref", "refs/tasks/main", &orphan]);
    let pushes = fx.wrap_origin_program(&fx.a, "receive-pack", "");

    let (out, calls) = retire_recorded(&fx, &converted_head);
    let refusal = other_head_line(&orphan, &converted_head) + NOT_IN_HISTORY;
    assert_kept(&fx, &out, &orphan, &refusal);
    assert_eq!(stderr(&out), refusal);
    assert_eq!(fx.runs(&pushes), 0, "no push attempted");
    assert_never_forced(&calls);
}

/// `ls-remote` and `fetch` use `upload-pack`, so the wrapper of `receive-pack`
/// runs only in the push, before origin names its refs.
#[test]
fn retire_key_check_commit_before_the_push_sees_the_refs() {
    let (fx, converted_head, unread) = unread_commit();
    let pushes = fx.wrap_origin_program(&fx.a, "receive-pack", &advance_once("refs/race/b"));

    let (out, calls) = retire_recorded(&fx, &converted_head);
    let refusal = unread_refusal(&fx, &converted_head, &unread);
    assert_kept(&fx, &out, &unread, &refusal);
    assert_eq!(stderr(&out), refusal);
    assert_eq!(fx.runs(&pushes), 1, "refused after one push");
    assert_never_forced(&calls);

    let (out, calls) = retire_recorded(&fx, &converted_head);
    assert_kept(&fx, &out, &unread, &refusal);
    assert_eq!(stderr(&out), refusal);
    assert_eq!(fx.runs(&pushes), 1, "the repeat pushes nothing");
    assert_never_forced(&calls);
}

#[test]
fn retire_key_check_another_retire_wins_the_window() {
    let (fx, converted_head) = converted();
    // The winner's tombstone, made by `retire` on a copy of origin. Its date
    // differs, so it is never the same commit as the one under test.
    let copy = fx.tmp.path().join("copy.git");
    let origin = fx.remote.to_str().unwrap();
    fx.git(
        fx.tmp.path(),
        &["clone", "-q", "--mirror", origin, "copy.git"],
    );
    fx.git(fx.tmp.path(), &["clone", "-q", "copy.git", "winner"]);
    let stub = conversion_stub(&converted_head, 1);
    let mut cmd = fx.yman(&fx.tmp.path().join("winner"));
    cmd.env("GIT_COMMITTER_DATE", "1600000000 +0000");
    retire_flags(&mut cmd, &stub.url()).assert().success();
    fx.git(
        &copy,
        &["push", "-q", origin, "refs/tasks/main:refs/race/t"],
    );
    let winner = fx.git(&fx.remote, &["rev-parse", "refs/race/t"]);
    assert_ne!(winner, converted_head);
    assert_eq!(tasks_head(&fx), converted_head);
    let pushes = fx.wrap_origin_program(&fx.a, "receive-pack", &advance_once("refs/race/t"));

    let (out, calls) = retire_recorded(&fx, &converted_head);
    assert_eq!(tasks_head(&fx), winner, "{}", stderr(&out));
    assert_out(&out, 0, ALREADY, "");
    assert_eq!(fx.runs(&pushes), 1);
    assert_never_forced(&calls);
}

/// Origin moves after it named its refs: its own old-value check refuses.
/// Git's words for that differ between versions, so only the end of stderr is
/// pinned.
#[test]
fn retire_key_check_commit_after_the_push_saw_the_refs() {
    let (fx, converted_head, unread) = unread_commit();
    let hooks = fx.pre_receive_hook(&common::move_once("refs/tasks/main", "refs/race/b"));

    let (out, calls) = retire_recorded(&fx, &converted_head);
    let refusal = unread_refusal(&fx, &converted_head, &unread);
    assert_kept(&fx, &out, &unread, &refusal);
    assert_eq!(fx.runs(&hooks), 1, "refused after one push");
    assert_never_forced(&calls);
}

/// Every `*Args` struct that cloud mode answers is taken apart by a pattern
/// that names each field, so a new flag does not compile until cloud mode
/// decides about it. `..` would undo that, and a field dropped with `_` is
/// listed here with its reason.
#[test]
fn cloud_decides_about_every_flag() {
    use std::collections::BTreeSet;

    /// The text before the unit tests, without comment lines.
    fn code(path: &Path) -> String {
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let end = text.find("\n#[cfg(test)]\nmod tests").unwrap_or(text.len());
        text[..end]
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The names of the parameters that take `name` by value or by reference.
    fn parameters(text: &str, name: &str) -> Vec<String> {
        let mut found = Vec::new();
        for needle in [format!(": {name})"), format!(": &{name})")] {
            for (i, _) in text.match_indices(&needle) {
                let before = &text[..i];
                let start = before
                    .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .map_or(0, |j| j + 1);
                found.push(before[start..].to_string());
            }
        }
        found
    }

    /// Every `a.<field>` read outside strings, as `<file>: a.<field>`.
    fn direct_reads(text: &str, file: &str) -> Vec<String> {
        let bytes = text.as_bytes();
        let mut reads = Vec::new();
        let mut quoted = false;
        let mut i = 0;
        while i < bytes.len() {
            if quoted {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    quoted = false;
                }
                i += 1;
                continue;
            }
            if bytes[i] == b'"' {
                quoted = true;
                i += 1;
                continue;
            }
            let boundary = i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'_'
                    || bytes[i - 1] == b'.');
            if bytes[i] == b'a' && boundary && bytes.get(i + 1) == Some(&b'.') {
                let mut end = i + 2;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                if end > i + 2 {
                    if bytes.get(end) != Some(&b'(') {
                        reads.push(format!("{file}: a.{}", &text[i + 2..end]));
                    }
                    i = end;
                    continue;
                }
            }
            i += 1;
        }
        reads
    }

    /// Each `<name> { ... }` in `text`, without the braces. Comments are cut.
    fn patterns(text: &str, name: &str) -> Vec<String> {
        text.match_indices(&format!("{name} {{"))
            .filter(|(i, _)| !text[..*i].ends_with(|c: char| c.is_alphanumeric()))
            .map(|(i, _)| {
                let open = i + name.len() + 2;
                let close = open + text[open..].find('}').expect("a closed pattern");
                text[open..close]
                    .lines()
                    .map(|line| line.split("//").next().unwrap())
                    .collect()
            })
            .collect()
    }

    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let cli = code(&src.join("cli.rs"));
    let names: BTreeSet<&str> = cli
        .lines()
        .filter_map(|line| line.strip_prefix("pub struct ")?.strip_suffix(" {"))
        .filter(|name| name.ends_with("Args"))
        // `main` answers the first three in both modes, and cloud mode refuses
        // `git` whatever its arguments are.
        .filter(|name| !["CompletionsArgs", "ManArgs", "MergeDriverArgs", "GitArgs"].contains(name))
        .collect();
    assert!(
        names.contains("SetArgs") && names.contains("InboxReadArgs"),
        "{names:?}"
    );

    let mut files = vec![src.join("main.rs")];
    files.extend(
        std::fs::read_dir(src.join("cloud"))
            .unwrap()
            .map(|entry| entry.unwrap().path()),
    );
    let mut matched = BTreeSet::new();
    let mut dropped = BTreeSet::new();
    let mut reads = BTreeSet::new();
    for path in &files {
        let text = code(path);
        let file = path.file_name().unwrap().to_str().unwrap();
        reads.extend(direct_reads(&text, file));
        for name in &names {
            let found = patterns(&text, name);
            let params = parameters(&text, name);
            for param in &params {
                assert_eq!(
                    param,
                    "a",
                    "{}: the {name} parameter is named `{param}`, not `a`",
                    path.display()
                );
            }
            let taken = !params.is_empty() || text.contains(&format!("::{name})"));
            assert!(
                !taken || !found.is_empty(),
                "{} reads {name} without a pattern that names every field",
                path.display()
            );
            for pattern in found {
                assert!(
                    !pattern.contains(".."),
                    "{}: {name} {{{pattern}}}",
                    path.display()
                );
                matched.insert(*name);
                for field in pattern.split(',') {
                    let Some((flag, binding)) = field.split_once(':') else {
                        continue;
                    };
                    if binding.trim().starts_with('_') {
                        dropped.insert(format!("{name}.{}", flag.trim()));
                    }
                }
            }
        }
    }
    assert_eq!(matched, names, "cloud mode never takes these apart");

    let expected_reads = [
        // `run` picks the output after `filters` named every field.
        "ls.rs: a.json",
        "ls.rs: a.long",
    ];
    assert_eq!(
        reads,
        expected_reads.iter().map(|s| s.to_string()).collect()
    );

    let expected = [
        // `commands::decide::checked` reads them.
        "DecideArgs.evidence",
        "DecideArgs.message",
        "DecideArgs.phase",
        "DecideArgs.result",
        "DecideArgs.why",
        // Accepted and ignored: docs/commands.md, `init`. `main` answers
        // `--cloud` with `--project`, where clap refuses the other flags.
        "InitArgs.author",
        "InitArgs.autosync",
        "InitArgs.cloud",
        "InitArgs.hooks",
        "InitArgs.id_scheme",
        "InitArgs.offline",
        "InitArgs.project",
        "InitArgs.refresh",
        "InitArgs.remote",
        // `filters` leaves it to `run`, which picks the output.
        "LsArgs.json",
        // Cloud mode never pushes: docs/commands.md, `sync`.
        "SyncArgs.no_push",
    ];
    assert_eq!(dropped, expected.iter().map(|s| s.to_string()).collect());
}
