# yman-tracker state (2026-12-28)

## In progress
Nothing. 0.15.0 (`yman claim` in cloud mode, #140) was released on 2026-12-28: tag v0.15.0 on 959db17,
all gates and the client check green, packages in dist/ and the Arch package in ~/pkgs.
`feat/cloud-claim` and `release/0.15.0` are fully merged; the branches are not deleted.

## Next
1. #125 and #126: run the read commands and the agent loop (scenario S4) against a local
   yman-tracker-server. Then close both. Another pipeline works in that repository: coordinate first.
2. #119: closes when yman-tracker-server drops `unverified (yman: inbox command, ...)` from
   `docs/yman-cloud.md`. Then #122.
3. Small: #135 (flaky port test), #133 (trigger check for yman-task), #131 (eval case for a missing
   tracker), #130 (SKILL.md to 11k). #132 needs the owner's direction.
4. User: `cargo publish` was not done for 0.13.0 to 0.15.0.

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
  `env --default-signal=INT` directly before `cargo` (a `&` inside a script ignores SIGINT again). The two feature builds need separate target directories to run at once.

Cloud run artifacts: `/mem/projects/yman/runs/2026-12-20-cloud-full-outline.md`.
