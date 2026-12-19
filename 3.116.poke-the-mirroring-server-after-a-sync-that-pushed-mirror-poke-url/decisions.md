## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: Config half of #116 adds only the KNOWN_KEYS row (mirror, [poke_url]); the typed Config field waits for the POST slice
why: smallest change that removes the warning; nothing reads the value before the client exists
evidence: inferred: src/config.rs:29-58
result: open

