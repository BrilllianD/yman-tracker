## 2027-01-01T18:04:52Z — claude-code

phase: -
decision: YMAN_TOKEN is sent only to an address the person named: YMAN_URL, a command-line flag, or an existing table for that url in credentials.toml
why: Otherwise any cloned repository's .yman.toml receives the token
evidence: measured: owner's answer on 2027-01-01; the cause is read at src/cloud/token.rs:21
result: open

## 2027-01-02T16:32:52Z — Bronnikov Aleksandr

phase: design
decision: init --cloud names the address for that run only; the refusal of retire names --cloud and --project; for an address that only .yman.toml names, a broken credentials.toml stops the command; addresses are compared as exact text
why: the token goes only to an address that the person named, and an unreadable file cannot prove that
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

