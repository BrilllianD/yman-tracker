## 2027-01-01T18:04:52Z — claude-code

phase: -
decision: One release, 0.17.0, after all slices; each slice merges into main without asking once its gates are green
why: Owner's choice over three staged releases
evidence: measured: owner's answer on 2027-01-01
result: keep

## 2027-01-01T18:04:52Z — claude-code

phase: -
decision: #99 stays open and outside this run; epic #86 is closed
why: Its fixes break consumers and belong to the 1.0 decision
evidence: measured: owner's answer on 2027-01-01
result: keep

## 2027-01-01T18:17:04Z — Bronnikov Aleksandr

phase: -
decision: edit keeps the clone lock while its editor is open; every other command reads its input before locking
why: edit changes t.md in place inside .yman, so releasing the lock would let a refresh move the file under the editor
evidence: inferred: src/commands/edit.rs opens t.md itself, while comment -e uses a temp file
result: open

## 2027-01-01T18:17:04Z — Bronnikov Aleksandr

phase: -
decision: Saved work goes to refs/yman/backup/<12 hex of the commit>, local only and never deleted by yman
why: one naming rule serves both the unrelated-history recipe and the recovery of an interrupted sync
evidence: inferred: both cases need a ref that keeps an unpublished commit reachable
result: open

## 2027-01-01T18:17:04Z — Bronnikov Aleksandr

phase: -
decision: Recovery of an unfinished renumber, merge or fast-forward runs in every writer, not only in sync
why: git commit takes the whole index, so any writer could commit a half-staged git mv
evidence: inferred: read from the renumber code in src/commands/sync.rs and Git::commit
result: open

## 2027-01-01T18:17:04Z — Bronnikov Aleksandr

phase: -
decision: transport::push counts and pokes the mirror for sync, claim, autosync and init
why: one place decides, and the mirror learns about ordinary changes under yman.autosync = push; the price is up to 10 s of waiting when the mirror is down
evidence: inferred: POKE_TIMEOUT in src/cloud/client.rs is 10 s, autosync never pokes today
result: open

## 2027-01-01T18:17:04Z — Bronnikov Aleksandr

phase: -
decision: Every cloud write with an unknown outcome exits 5; the may-have-been-applied text appears only if an attempt could have reached the server
why: a refused connection cannot have applied anything, so the text would be false there
evidence: inferred: failure paths in src/cloud/client.rs and docs/api.md section 4 of the server
result: open

## 2027-01-01T18:17:04Z — Bronnikov Aleksandr

phase: -
decision: retire refuses before the push when moved_to names another address than the one given
why: a warning would come too late, because the tombstone sends every old clone to that address
evidence: inferred: src/cloud/retire.rs checks only the form of moved_to and the key
result: open

## 2027-01-01T18:17:04Z — Bronnikov Aleksandr

phase: -
decision: The stub server is strict by default, with two explicit opt-outs per test
why: an opt-in check would be forgotten in new tests, which is the finding of #162
evidence: inferred: tests/common/stub.rs matches by method and path only
result: open

