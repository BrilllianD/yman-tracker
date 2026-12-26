# yman-tracker state (2026-12-26)

## In progress
Branch `feat/agent-cli` (off main f8f780f), pushed, gate green, not merged: the merge needs the user.
It holds #139 (aliases `list` and `close`), #138 (eval graders, `selftest.sh`) and #136 (`yman claim`,
git mode, exit 6 when taken), all done.

0.13.0 (cloud mode, epic #122) was released 2026-12-22. `feat/cloud` is fully merged into main.

## Next
1. User: approve the merge of `feat/agent-cli` into main.
2. #140: `yman claim` in cloud mode, waits for yman-tracker-server #107. Design:
   `/mem/projects/yman/decisions/2026-12-26-claim-command.md`.
3. #125 and #126: run the read commands and the agent loop (scenario S4) against a local
   yman-tracker-server. Then close both. Another pipeline works in that repository: coordinate first.
4. #119: closes when yman-tracker-server drops `unverified (yman: inbox command, ...)` from
   `docs/yman-cloud.md`. Then #122.
5. Small: #135 (flaky port test), #133 (trigger check for yman-task), #131 (eval case for a missing
   tracker), #130 (SKILL.md to 11k). #132 needs the owner's direction.
6. User: `cargo publish` of 0.13.0 was not done. The yman in `~/.cargo/bin` is 0.11.0; the user chose
   to leave it (2026-12-26).

## Decisions that still hold
- Cloud: `ureq` + `rustls`, `serde_json` for HTTP bodies only; the `cloud` feature is on by default.
  Tests talk only to the loopback stub. Token in `credentials.toml` (0600), no keyring.
- #120 (closed backfill) stayed out of the cloud release.
- A server change breaks wire paths soon: server epic 124 moves its routes, yman included.

## Traps
- The skill in `~/.claude/skills/yman` is this checkout, so it already names `claim`, which the installed
  0.11.0 lacks; the skill gives the fallback.
- Merging a branch that is older than a release can put its changelog bullets into the released section
  without a conflict: compare with the tag.
- Tests in shell background jobs inherit an ignored SIGINT and two scenarios fail: use
  `env --default-signal=INT`. The two feature builds need separate target directories to run at once.

Cloud run artifacts: `/mem/projects/yman/runs/2026-12-20-cloud-full-outline.md`.
