## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: Tombstone is checked on the raw TOML table in Config::parse before the typed parse, raised as a marker error TrackerMoved that init's load_history_config passes through unwrapped; a moved_to without a non-empty url#KEY falls back to the old unsupported version 0 error
why: parse is the one point every load path shares; the tombstone may lack required tables; init would otherwise prefix the pinned line
evidence: inferred: src/config.rs:425-453, src/repo.rs:420-450, src/commands/sync.rs:71,120,383, src/commands/init.rs:445
result: open

## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: docs/storage.md:754 is right, not stale: it quotes yman 0.8.x and older (before 7cb72c9); the #115 task only names that version range
why: git log -S shows the 'understands 1)' text until 7cb72c9, first tagged v0.9.0
evidence: measured: git log -S'this yman understands 1)' and git tag --contains 7cb72c9
result: open

## 2026-12-20T11:20:43Z — Bronnikov Aleksandr

phase: -
decision: Reads during an open sync merge whose merged config.toml is the tombstone keep using the config committed at HEAD (MergeConfig::Committed) and print no hint; the hint shows on sync and sync --continue (exit 3) and on every load outside a merge
why: preflight's Committed fallback exists so readers work mid-merge; spec yman-cloud.md section 11 says reads of a 0.10.0 clone in that open merge still work and sync --abort returns it
evidence: inferred: src/repo.rs:420-427, yman-cloud.md:620-623
result: open

