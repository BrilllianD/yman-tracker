## Stopped 2027-01-02
Slice S1b of epic #145 was in its last check before the merge; the check found three more defects. Nothing runs now.

## In progress
Epic #145 (audit of 0.16.0), tasks #146-#166 plus #180, approved by the owner on 2027-01-01. Each slice merges into
`main` without asking on green gates; one release 0.17.0 at the end. All open points of the plans were accepted on 2027-01-02.
- Plan: `~/.claude/plans/curious-doodling-coral-of-5cf758ad-982c-4851-b979-cb7377528e0b.md`.
- Run index (status of every slice, notes for the coming ones): `/mem/projects/yman/runs/2027-01-01-audit145-run.md`.
  Outline and constraints: `2027-01-01-audit145-outline.md` and `-outline-constraints.md` beside it.
- Merged and pushed: S1, S2a, S9a, S8a, S12a (`main` = `cea7deb`). Closed: #149, #152, #159.
- Claimed: #146 (S2b, S2c left), #148 (S1b), #162 (S9b task 1, S11), #163 (S12b-e).
- Checkout: branch `fix/audit145-s1b-recovery` at `e415006`, clean, pushed. BASE_SHA of the slice: `cea7deb`.
- Branch `fix/audit145-s9b-token` at `bddcb74`, pushed: task 2 done, task 1 (#155) not started.

## Unchecked results
- Reviewer, S1b, `cea7deb..e415006`: verdict Needs fixes (F14, F15, F16; F11-F13 addressed). Findings:
  `/mem/projects/yman/runs/2027-01-01-audit145-s1b-recheck4.md`. The reviewer reproduced all three; the main agent
  has not checked them against the code. The eight-check gate of `e415006` is green (`~/work/yman-gate/s1b-run4`).

## Next steps
1. Check F14-F16 against `src/commands/sync.rs` on `fix/audit145-s1b-recovery`, then fix what holds, each with a test seen
   red on `e415006`. Proposed by the reviewer:
   - F14, in `lost`: a folder of the id whose `created` no base folder of that id had counts as there.
   - F15, in `same_task`: a `proof` pair always needs equal `created`. The `outside = true` half of
     `files_follow_a_moved_task_whose_created_was_corrected` then expects the file to stay.
   - F16, near line 207: two archived tasks of one id stop every diverging sync, and the message advises deleting one.
     The plan asked for this error, so rule on it: advise a free id, or warn without stopping if the base had both.
   Update `docs/commands.md` ("Rejoining a moved folder", "Dropping a removed task's new files") and `docs/errors.md`.
2. Gate: `bash ~/work/yman-gate/gate.sh /pro/tools/yman-tracker ~/work/yman-gate/s1b-run5; echo "exit $?"`. Commit, push,
   a short check of the new commit by a `reviewer`.
3. Merge into `main` (`git merge --no-ff fix/audit145-s1b-recovery -F <message file>`), push, CI green, then
   `yman done 148 -m "<commit>: <summary>"`, `yman sync`, update the run index.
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
