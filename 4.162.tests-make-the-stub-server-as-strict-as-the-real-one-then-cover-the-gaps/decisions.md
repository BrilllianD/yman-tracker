## 2027-01-01T20:10:55Z — Bronnikov Aleksandr

phase: S9a
decision: The stub requires one valid Idempotency-Key on every POST except tasks/list and the mirror poke
why: The server accepts a write without a key, but the client contract says every write carries one and a read carries none
evidence: measured: yman-cloud.md section 6 of the server says so, and all 248 existing cloud tests follow it in a prototype
result: open

