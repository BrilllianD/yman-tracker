## 2027-01-01T20:41:24Z — Bronnikov Aleksandr

phase: -
decision: Every TEXT/TITLE option takes a leading hyphen, but a separate word that looks like an option is refused and needs =
why: a forgotten value (comment 1 -m --json) must not be stored as text
evidence: measured: prototype on cda3450; with the check off, comment 1 -m --json commits a comment
result: open

