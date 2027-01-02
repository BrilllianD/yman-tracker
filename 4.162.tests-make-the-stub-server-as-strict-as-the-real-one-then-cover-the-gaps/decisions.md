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

## 2027-01-01T21:11:44Z — Bronnikov Aleksandr

phase: -
decision: The repeated feed cursor is refused in src/cloud/log.rs in S11: next >= before is an unexpected answer
why: Without it the test has no end to check; #175 item 12 asks for the same. A cursor that goes down but is not the last seq stays accepted, existing fixtures use one
evidence: measured: prototype; the new test fails on 5884624 and passes with the guard
result: open

## 2027-01-01T21:11:44Z — Bronnikov Aleksandr

phase: -
decision: Tests of #162 do not pin stdout after a failed second get-many, nor the words for a 429 without an error object
why: #176 item 1 and #175 item 7 will change exactly these
evidence: inferred: text of #175 and #176
result: open

## 2027-01-02T16:32:52Z — Bronnikov Aleksandr

phase: design
decision: Cloud yman log exits 1 with unexpected answer when the server repeats a feed cursor; this is item 12 of #175
why: today the loop never ends
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

