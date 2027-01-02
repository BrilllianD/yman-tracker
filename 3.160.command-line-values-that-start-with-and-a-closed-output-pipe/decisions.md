## 2027-01-01T20:41:24Z — Bronnikov Aleksandr

phase: -
decision: Every TEXT/TITLE option takes a leading hyphen, but a separate word that looks like an option is refused and needs =
why: a forgotten value (comment 1 -m --json) must not be stored as text
evidence: measured: prototype on cda3450; with the check off, comment 1 -m --json commits a comment
result: open

## 2027-01-01T20:41:24Z — Bronnikov Aleksandr

phase: -
decision: The crate shadows print macros in src/out.rs and clippy disallowed-macros refuses those of std
why: no call site changes, and lines added by other slices are covered by themselves
evidence: measured: std::eprintln! in set.rs turns clippy and the closed-pipe tests red
result: open

## 2027-01-01T20:41:25Z — Bronnikov Aleksandr

phase: -
decision: A writer whose output cannot be written finishes and exits 0; a full disk adds one warning on stderr
why: an error code after the commit would invite a retry that repeats the change
evidence: inferred: autosync failures after the commit already keep exit 0
result: open

## 2027-01-02T16:32:52Z — Bronnikov Aleksandr

phase: design
decision: An option-like single word as a separate argument stays exit 2 and needs the -m=-Werror form; add "- title" still exits 2 and needs --
why: otherwise a forgotten value would be stored as a comment
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

## 2027-01-02T16:32:52Z — Bronnikov Aleksandr

phase: design
decision: A command that did its work but could not print the result exits 0; a full disk adds one warning
why: an error code would invite a retry and a duplicate
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

