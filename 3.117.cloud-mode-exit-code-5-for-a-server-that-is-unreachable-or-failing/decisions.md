## 2026-12-21T04:35:14Z — Bronnikov Aleksandr

phase: -
decision: Cloud status sends three GETs: /meta, /auth/me, /projects/<KEY>?counts=true
why: cloud §6.1 text and JSON need server_version, which only GET /meta carries; the §6.1 and api §17 request columns list two
evidence: measured: server/src/api/meta.rs:11 is the only HTTP source of server_version; auth.rs:281 and ProjectView carry none
result: open

## 2026-12-21T04:35:14Z — Bronnikov Aleksandr

phase: -
decision: Slice 8 without YMAN_TOKEN sends no Authorization header and lets the server's 401 map to the §7 401 line
why: token storage (U4) and the no-token message belong to Slice 9; this invents no storage and no new string
evidence: inferred: outline Slice 9 owns the no-token message; §7 401 line already names YMAN_TOKEN
result: open

## 2026-12-21T04:35:14Z — Bronnikov Aleksandr

phase: -
decision: Slice 8 keeps status response shapes in status.rs and the error envelope in client.rs; wire.rs is created by Slice 11
why: with wire.rs the client task touches 9 files (W5) and the slice exceeds ΣW 5
evidence: measured: file list of Task 1 in the slice 8 plan
result: open

## 2026-12-21T04:35:14Z — Bronnikov Aleksandr

phase: -
decision: A ureq Io error of kind InvalidData is classed as a TLS failure (exit 1, not retried)
why: rustls reports handshake and certificate failures as io::Error InvalidData; avoids a direct rustls dependency for a downcast
evidence: inferred: ureq-3.5.2 src/error.rs From<io::Error>; rustls conn io wrapping
result: open

## 2026-12-21T04:44:13Z — Bronnikov Aleksandr

phase: -
decision: classify stays a pure free function; the proxy suffix is appended by Client::failure
why: the plan pins fn classify(e: &ureq::Error) -> Failure, and proxy host:port lives on the client built in Client::new
evidence: inferred: src/cloud/client.rs:149-157 wraps classify; unit tests call classify directly
result: open

## 2026-12-21T04:44:13Z — Bronnikov Aleksandr

phase: -
decision: Unreachable::new and its exit-5 unit test are gated on the cloud feature
why: the opt-out build constructs no Unreachable; the constraints forbid #[allow(dead_code)], and exit_code_for still recognises the marker in both builds
evidence: measured: cargo clippy --all-targets --no-default-features -- -D warnings exits 0
result: open

## 2026-12-21T04:44:13Z — Bronnikov Aleksandr

phase: -
decision: status count ordering lives in a pure build() so the ordering defect is unit-testable
why: the planted defect (BTreeMap order) must turn cargo test cloud::status red without a stub; tests build the Report through build()
evidence: measured: planted BTreeMap-order defect failed all four cloud::status tests; reverted green
result: open

