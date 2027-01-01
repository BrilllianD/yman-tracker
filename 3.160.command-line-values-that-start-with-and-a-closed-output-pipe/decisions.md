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

