## Now (2027-01-02)
S1b is merged (`a424d32`, CI green), #148 is closed. S2b (#146) is written and pushed (`3775b21`), its reviews are running.

## In progress
Epic #145 (audit of 0.16.0), tasks #146-#166 plus #180, approved by the owner on 2027-01-01. Each slice merges into
`main` without asking on green gates; one release 0.17.0 at the end. All open points of the plans were accepted on 2027-01-02.
- Plan: `~/.claude/plans/curious-doodling-coral-of-5cf758ad-982c-4851-b979-cb7377528e0b.md`.
- Run index (status of every slice, notes for the coming ones): `/mem/projects/yman/runs/2027-01-01-audit145-run.md`.
  Outline and constraints: `2027-01-01-audit145-outline.md` and `-outline-constraints.md` beside it.
- Merged and pushed: S1, S2a, S9a, S8a, S12a, S1b (`main` = `a424d32`). Closed: #148, #149, #152, #159.
- Claimed: #146 (S2b, S2c left), #162 (S9b task 1, S11), #163 (S12b-e).
- Checkout: branch `fix/audit145-s2b-input`, BASE_SHA `a424d32`. Task 1 done: `3775b21`, pushed, gate 8/8.
- Branch `fix/audit145-s9b-token` at `bddcb74`, pushed: task 2 done, task 1 (#155) not started.

## Unchecked results
- S2b reviews over `a424d32..3775b21`, both started 2027-01-02. Codex writes
  `/mem/projects/yman/runs/2027-01-01-audit145-s2b-second1.md`. The reviewer's final message is to be saved as
  `2027-01-01-audit145-s2b-findings.md` beside it; if that file is missing, run the reviewer again.

## Next steps
1. S2b: check each `S<n>` against the code, one fix wave (`implementer-claude`), gate, push, one re-review.
2. Merge S2b into `main` (message from a file), push, CI green, update the run index. #146 stays open for S2c.
   The auto mode check may refuse the merge call; the owner then allows it.
3. Gate script for every slice: `bash ~/work/yman-gate/gate.sh /pro/tools/yman-tracker <log dir>` (about 40 s).
4. Plan S2c (#146, part 3): scout map, then `designer`, after S2b is merged.
5. Then S3, S5a, S7, S8b, S9b task 1, S10a, S11 (plans ready), with S2c, S4, S5b, S6, S9c, S10b, S12b-e, S13, S14
   planned when their dependencies are merged.
6. Release 0.17.0 (`release` skill) after the replay of the seven critical recipes and the two-clone runs with 0.16.0.

## Blocked / open questions
- DeepSeek quota is exhausted until 2027-01-05 16:00 UTC: use `implementer-claude` until then, afterwards `implementer`.
- #145 stays open after the release because of #167-#179 and #181, unless the owner decides otherwise.

## Next after the epic
1. #119 and #122 (wait for the server repository, where another pipeline works).
2. #135 (flaky port test), #133, #131, #130. #132 and #99 need the owner. #120 only after #158.
3. User: `cargo publish` was not done for 0.13.0 to 0.16.0.

## Decisions that still hold
- Cloud: `ureq` + `rustls`, `serde_json` for HTTP bodies only; the `cloud` feature is on by default.
  Tests talk only to the loopback stub. Token in `credentials.toml` (0600), no keyring.
- `YMAN_TOKEN` will be bound to an address the person named (#155, breaking).
- #150 is fixed without changing the format of `d.md` or `decisions.md`.

## Traps
- Merging a branch that is older than a release can put its changelog bullets into the released section
  without a conflict: compare with the tag.
- Tests in shell background jobs inherit an ignored SIGINT and two scenarios fail: use
  `env --default-signal=INT` directly before `cargo` (a `&` inside a script ignores SIGINT again). The
  two feature builds need separate target directories to run at once.
