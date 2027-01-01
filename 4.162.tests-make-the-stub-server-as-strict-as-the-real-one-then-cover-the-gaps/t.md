# Tests: make the stub server as strict as the real one, then cover the gaps

🟡 The stub accepts requests that the real server refuses. The body, `Idempotency-Key` and content type are recorded and not checked. The server answers 400 to an unknown field. About a dozen tests do not look at the body, so they pass with a wrong one; the single-id `cancel` and `reopen` bodies are not asserted anywhere in the ranges read.

🟡 The stub does not report replies that were never requested. `Drop` ends quietly with scripted exchanges left. A command that stops making an expected request still passes unless the test counts `seen()`.

🟡 Cloud verbs: several behaviours have no test. Not covered: a failing second `get-many`; over 500 bulk ids; upload of a non-ASCII file name (only `cat` has one); a server limit under 1 MiB; cloud `cat` into a closed pipe; the retry of `inbox read` with the same key (only the key's format is asserted).

🟡 A repeated feed cursor and a malformed 429 body have no test. The other failure paths without a test are in the "Done when" lines of the findings on the 429, the password in a url and the two logins.

- Where: tests/common/stub.rs (matching by method and path only), for example tests/cloud.rs:5163, 5594, 5720, 7311; tests/common/stub.rs:97-111; src/cloud/show.rs:47, src/cloud/verbs.rs:186-199, src/cloud/attach.rs:85-95, src/cloud/inbox.rs:83-88; src/cloud/client.rs:274, src/cloud/client.rs:314, src/cloud/log.rs:138, src/cloud/login.rs:27
- Done when:
  - the stub fails a write without a key or with a field outside the known set for its route, or each of these tests compares the body.
  - a leftover exchange fails the test, with an explicit opt-out where it is intended.
  - each has a test.
  - each has one test. Most are the tests named in the findings above.
