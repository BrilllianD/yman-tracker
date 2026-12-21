# Flaky cloud test refused_url_refuses_connections

Seen once on feat/cloud at 9e08cc9 by the slice 13b implementer; green on rerun. `refused_url` (tests/common/stub.rs:116) binds 127.0.0.1:0, records the port and drops the listener. Stubs in the same process skip recorded ports, but anything outside the process (another cargo test run, any local service) can take the freed port, and then the connect succeeds.

Where: tests/common/stub.rs:116, tests/cloud.rs:204.
Done when: the refused address cannot be taken by another process during the test (for example a port that is held but never accepted from, such as a listener with a zero backlog, or an address known to refuse). Or the test is documented as best-effort, and the scenarios that rely on refusal still assert exit 5 deterministically.
