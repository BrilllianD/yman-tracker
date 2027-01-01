# Minor: sync and init in odd repository states

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. `init` says "already initialized" over a broken `refs/yman/local`. `rev_parse` turns every failure into `None`. With `.yman` present and an empty `refs/yman/local`, `yman init` exits 0 with "already initialized" while `status` and `sync` fail. The reviewer's stronger claim, that `init` overwrites a damaged ref, was refuted by running it: git refuses the `update-ref`, and `init` exits 1.
   - Where: src/git.rs:297-299
   - Done when: `init` over a broken ref names the ref and exits non-zero.

2. `pushurl` that differs from `url` makes sync report a race that is not there. A push goes to `pushurl`, a fetch reads `url`. If the push target is ahead, each retry fetches the same old state and sync ends with "origin keeps moving". `ref_status` also reads only the first matching line, so with several push URLs the second one's refusal is not seen in the verdict. `retire` checks for this setup (tests/cloud.rs:11898, 11982); `sync` does not.
   - Where: src/transport.rs:119-129, src/transport.rs:151-162
   - Done when: `sync` with a `pushurl` whose tracker ref is ahead of `url` names the two addresses in its error.

3. Paths are parsed without `-z`. `core.quotePath=false` still quotes names that contain `"`, a backslash or a control character. Such an attachment is skipped by the rejoin step (`strip_prefix` fails at line 586) and its folder is skipped by the marker and load check, both without a message.
   - Where: src/commands/sync.rs:143, src/commands/sync.rs:147, src/commands/sync.rs:582, src/commands/sync.rs:724-727
   - Done when: a test attaches `a"b.txt` in one clone while the other closes the task, and after sync the file is in the closed folder.

4. A clean merge is pushed without checking that the tasks load. `--continue` runs `check_resolved_tasks`; the clean path checks only `config.toml` and duplicate ids. A merge that git completes but that leaves a folder unreadable is committed and pushed.
   - Where: src/commands/sync.rs:120-124
   - Done when: both paths call the same check, shown by a test in which a clean merge produces a folder without `m.yml`.

5. `--continue` needs an origin it does not use. If the remote was removed while a merge was open, `yman sync --continue --no-push` exits 1 with "tasks are local only", although finishing the merge needs no remote.
   - Where: src/commands/sync.rs:17-22
   - Done when: `git remote remove origin` followed by `yman sync --continue --no-push` completes the merge.

6. `init` prunes worktrees that are not yman's. `git worktree prune` is global. It also drops the registration of the user's own worktree when its disk is not mounted at that moment and it is not locked.
   - Where: src/commands/init.rs:69
   - Done when: after `yman init`, a registration whose path is temporarily missing and is not `.yman` is still listed.

7. An editor that calls yman waits on its own parent. The lock is held while the editor is open. A writing yman command started from inside that editor waits for the lock, and the lock waits for the editor. The wait for another terminal is documented; this case is not.
   - Where: src/cli.rs:797-803, src/commands/edit.rs:9-17
   - Done when: docs/commands.md names it, or a yman child of a lock holder fails with a message instead of waiting.

8. The push count is computed in two places. The same count-before-push block exists in the normal path and in the `--continue` path. A2 covers the wider seam; this is the literal copy.
   - Where: src/commands/sync.rs:374-380, src/commands/sync.rs:877-886
   - Done when: one function returns the count and both paths call it.

9. A claim killed during its push stays claimed locally. The undo runs only on an error return, so Ctrl-C or a power loss between the local commit and the end of the push leaves the task claimed here and nowhere else. The next `yman sync` publishes the claim, or meets another clone's one. Not reproduced.
   - Where: src/commands/claim.rs:135-139
   - Done when: the next command in that clone says that an unpublished claim exists, or the behaviour is documented.

Exception handlers, casts and similar places that need a change or a written reason:

- src/git.rs:298, 312: not justified, every git failure becomes "missing" (filed above). (R1)
- src/git.rs:304: not justified in principle, an error becomes "not an ancestor"; the effect is a skipped refresh or an extra merge. (R1)
- src/repo.rs:285-292: not justified in principle, `get_cfg` reads a broken config file as "unset". (R1)
- src/commands/sync.rs:415: not justified, a missing local ref becomes an empty string; harmless only because line 416 fails first. (R1)
