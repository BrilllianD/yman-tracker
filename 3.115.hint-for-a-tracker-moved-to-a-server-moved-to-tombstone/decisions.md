## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: Tombstone is checked on the raw TOML table in Config::parse before the typed parse, raised as a marker error TrackerMoved that init's load_history_config passes through unwrapped; a moved_to without a non-empty url#KEY falls back to the old unsupported version 0 error
why: parse is the one point every load path shares; the tombstone may lack required tables; init would otherwise prefix the pinned line
evidence: inferred: src/config.rs:425-453, src/repo.rs:420-450, src/commands/sync.rs:71,120,383, src/commands/init.rs:445
result: open

