## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: Config half of #116 adds only the KNOWN_KEYS row (mirror, [poke_url]); the typed Config field waits for the POST slice
why: smallest change that removes the warning; nothing reads the value before the client exists
evidence: inferred: src/config.rs:29-58
result: open

## 2026-12-21T12:32:30Z — Bronnikov Aleksandr

phase: -
decision: Poke runs from sync's summary() through a helper that returns (), after the synced line, only when !no_push && totals.pushed > 0; covers both normal and --continue paths
why: a helper with no Result cannot change sync's exit code; summary() is the one success tail both paths share
evidence: inferred: src/commands/sync.rs normal() and resume() both end in summary(), which is reached only after a successful push
result: open

