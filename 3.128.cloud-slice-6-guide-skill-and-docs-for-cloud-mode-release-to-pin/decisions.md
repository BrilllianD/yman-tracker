## 2026-12-21T20:41:53Z — Bronnikov Aleksandr

phase: -
decision: Slice 26 raises the guide line cap in guide_needs_no_repository from 74 to 84 for a '## Cloud mode' section
why: agents.md is at 74 lines today; cloud facts (.yman.toml, token, login, init --cloud, inbox, refusals) need about 8 lines and compressing git text would change wording agents rely on
evidence: measured: wc -l docs/agents.md = 74; tests/cli.rs:8739 asserts <= 74
result: open

## 2026-12-21T20:41:53Z — Bronnikov Aleksandr

phase: -
decision: after_help keeps six lines: the two 'Bodies without an editor' lines fold into one, freeing a line for cloud mode
why: repo rule caps after_help at six lines; no test pins the body lines
evidence: measured: rg 'Bodies without' tests is empty
result: open

## 2026-12-21T20:41:53Z — Bronnikov Aleksandr

phase: -
decision: Slice 26 key check lints docs/errors.md against every bail!/anyhow! literal in src/cloud and the cloud refusals in src/main.rs, by fixed fragments between {} placeholders
why: a hand list of pinned strings drifts; the source is the authority and fragments match the <placeholder> form of errors.md
evidence: inferred: rg over src/cloud found ~80 literals, a few undocumented (e.g. 'cannot read the current directory')
result: open

