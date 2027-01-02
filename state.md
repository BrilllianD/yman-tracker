## Now (2027-01-02)
Slice S1b of epic #145 is finished and reviewed, and waits only for its merge into `main`. Nothing runs now.

## In progress
Epic #145 (audit of 0.16.0), tasks #146-#166 plus #180, approved by the owner on 2027-01-01. Each slice merges into
`main` without asking on green gates; one release 0.17.0 at the end. All open points of the plans were accepted on 2027-01-02.
- Plan: `~/.claude/plans/curious-doodling-coral-of-5cf758ad-982c-4851-b979-cb7377528e0b.md`.
- Run index (status of every slice, notes for the coming ones): `/mem/projects/yman/runs/2027-01-01-audit145-run.md`.
  Outline and constraints: `2027-01-01-audit145-outline.md` and `-outline-constraints.md` beside it.
- Merged and pushed: S1, S2a, S9a, S8a, S12a (`main` = `cea7deb`). Closed: #149, #152, #159.
- Claimed: #146 (S2b, S2c left), #148 (S1b), #162 (S9b task 1, S11), #163 (S12b-e).
- Checkout: branch `fix/audit145-s1b-recovery` at `076a585`, clean, pushed. BASE_SHA of the slice: `cea7deb`.
- Branch `fix/audit145-s9b-token` at `bddcb74`, pushed: task 2 done, task 1 (#155) not started.

## Unchecked results
None. S1b: reviewer Approved, gate of `076a585` 8/8 (`~/work/yman-gate/s1b-run7`), accepted leftovers in
`/mem/projects/yman/runs/2027-01-01-audit145-s1b-recheck5.md`.

## Next steps
1. Merge S1b into `main`: `git merge --no-ff fix/audit145-s1b-recovery -F ~/work/yman-gate/merge-s1b.txt`, push, CI
   green. The auto mode check refused this call on 2027-01-02.
2. `yman done 148 -m "<commit>: <summary>"`, `yman sync`, update the run index.
3. Gate script for every slice: `bash ~/work/yman-gate/gate.sh /pro/tools/yman-tracker <log dir>` (about 40 s).
4. S2b (#146): `/mem/projects/yman/runs/2027-01-01-audit145-s2b-plan.md`, one task, new branch off `main`. Read the S2b note in
   the run index first: the prototype patch applies only in part.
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
