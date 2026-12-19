## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: The refusing dispatch of wave 1 keeps refresh --quiet silent with exit 0, detection errors included
why: global git hooks run refresh --quiet in every checkout; main.rs:64 and spec 6.4 promise silence
evidence: inferred: src/main.rs:62-72, yman-cloud.md 6.4
result: open

## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: src/cloud reads the linked worktree's .git file, gitdir and commondir itself instead of calling repo::read_gitdir_file
why: rule 1 of spec 9.2 forbids src/cloud importing repo
evidence: inferred: yman-cloud.md 9.2 rule 1
result: open

## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: yman cat ships in its own slice before detection, so the exhaustive cloud command table lists Cmd::Cat from day one; R2 = 0.12.0 bundles #124 with #115, #116 config and cat
why: the table must name every Cmd variant; only one cloud slice per release
evidence: inferred: spec 9.2 rule 4, 9.5
result: open

