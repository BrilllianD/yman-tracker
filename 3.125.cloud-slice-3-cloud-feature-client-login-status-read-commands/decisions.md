## 2026-12-21T12:36:20Z — Bronnikov Aleksandr

phase: -
decision: Slice 15: keep docs/agents.md at the 74-line cap by reflowing the On-3 paragraph to two lines; agent advice for exit 5 lives in the table row
why: the cap keeps the guide cheap per token; one added row needs one line saved
evidence: measured: docs/agents.md is 74 lines and tests/cli.rs:8731 asserts <= 74
result: open

