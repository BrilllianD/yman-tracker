## 2026-12-21T20:41:53Z — Bronnikov Aleksandr

phase: -
decision: Slice 26 raises the guide line cap in guide_needs_no_repository from 74 to 84 for a '## Cloud mode' section
why: agents.md is at 74 lines today; cloud facts (.yman.toml, token, login, init --cloud, inbox, refusals) need about 8 lines and compressing git text would change wording agents rely on
evidence: measured: wc -l docs/agents.md = 74; tests/cli.rs:8739 asserts <= 74
result: open

