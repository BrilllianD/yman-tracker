## 2027-01-01T20:10:55Z — Bronnikov Aleksandr

phase: S9a
decision: The stub requires one valid Idempotency-Key on every POST except tasks/list and the mirror poke
why: The server accepts a write without a key, but the client contract says every write carries one and a read carries none
evidence: measured: yman-cloud.md section 6 of the server says so, and all 248 existing cloud tests follow it in a prototype
result: open

## 2027-01-01T20:10:55Z — Bronnikov Aleksandr

phase: S9a
decision: The stub also fails on a missing required field and an unknown query parameter, not only on an unknown body field
why: An empty body to cancel or reopen has no unknown field and would pass, although the server answers 400
evidence: measured: no existing test turns red from either rule in the prototype
result: open

## 2027-01-01T20:10:55Z — Bronnikov Aleksandr

phase: S9a
decision: A scripted request that breaks a rule still gets its scripted reply; the test fails when the stub is dropped
why: The report then names the rule and not the failures that would follow from a refusal
evidence: inferred: from the order of a test, its own assertions run before the drop
result: open

