## 2027-01-01T20:54:56Z — Bronnikov Aleksandr

phase: -
decision: One type in refusal.rs (Attempts) decides refused or may-have-been-applied from both attempts; client.rs only reports how each ended
why: one decision place for all writes, small diff next to S9b
evidence: measured: scratch prototype, six planted defects turned the outcome table red
result: open

## 2027-01-01T20:54:56Z — Bronnikov Aleksandr

phase: -
decision: After a lost first attempt, a 401, 426, 429, key mismatch, 3xx, codeless answer or TLS failure is an unknown outcome (exit 5); any other coded 4xx keeps its own exit code
why: the server gives those before the key lookup, or they are not its answers; other answers are stored and replayed
evidence: inferred: server api.md section 4 and idempotency.rs
result: open

## 2027-01-01T20:54:57Z — Bronnikov Aleksandr

phase: -
decision: A 2xx of another shape on a write exits 5 instead of 1
why: the write was applied; exit 1 invites a rerun
evidence: inferred: done-when of #156 and constraint C10
result: open

## 2027-01-01T20:54:57Z — Bronnikov Aleksandr

phase: -
decision: The failing id of a bulk comes from its position in the request, not from failed.task
why: works with a server that omits the field; the change lines already rely on the position
evidence: inferred: api.md section 8.4 and verbs.rs
result: open

## 2027-01-02T16:32:52Z — Bronnikov Aleksandr

phase: design
decision: Every second answer that does not settle a lost first attempt exits 5 with the may-have-been-applied sentence: 401, 426, 429, a key mismatch, a redirect, a page that is not the server's, a TLS failure (breaking, was 1); one more stderr line names the command to check with
why: the first attempt may have been applied, and exit 1 says that it was not
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

