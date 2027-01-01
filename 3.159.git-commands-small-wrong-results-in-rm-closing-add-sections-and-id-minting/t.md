# Git commands: small wrong results in `rm`, closing, `add --sections` and id minting

🟡 `rm` leaves a folder that `ls` then lists as a broken task. `git rm` keeps ignored files such as `.t.md.swp`, so the task folder survives. Every directory with a task-like name is listed, so after `removed 1` the id comes back as a broken task, and `rm` cannot remove it because it does not load. The leftover is known to `sync` and the docs, but the `rm` section of docs/commands.md does not mention it.

🟡 Closing a task ignores a blocker with a broken `m.yml`. `tasks()` drops broken folders, so `waits_on` cannot see a blocker that fails to load. Closing another blocker then prints "no longer waits on anything open: yman move …" although the broken one may still be open. An agent that follows the note starts blocked work. `plan` documents that broken folders are skipped, and `rm` already warns; only closing is silent.

🟡 `add --sections` misses a fence opened on a list item. `fence_of` looks for the fence right after the indentation, so three backticks after `- ` do not open a fence, while its indented closing line is read as one. With one such block the file is refused as "unclosed code fence". With two, every `# ` heading between them becomes body text and those tasks are merged into one without a message. A `# comment` inside the block becomes a task title.

🟡 The "ever assigned" id scan can miss ids added and removed on a merged side. The pathspec `-- .` turns on git's history simplification. When one side of a sync merge has no net change (a task added and removed there), the merge equals its other parent and that side is not walked. Its ids are then free to be minted again, against the rule at the top of the module. Derived from git's documented behaviour. In the 23 local trackers `--full-history` finds the same ids as the current call; only three of them have merge commits.

- Where: src/commands/rm.rs:22, src/task.rs:549; src/plan.rs:38, src/plan.rs:84; src/sections.rs:69; src/ids.rs:109
- Done when:
  - the scenario in tests/cli.rs:2142 runs `ls` after `rm -f 1` and gets no row and no warning for task 1 (or `rm` names the leftover folder).
  - a test with one blocked task and two blockers, one of them with an invalid `m.yml`, closes the valid blocker and gets no "no longer waits" note (or one that names the broken task).
  - a unit test with a list-item code block in each of two sections returns two sections, and a `# ` line inside the block stays in the body.
  - a two-clone test adds and removes the highest `seq` task on B, changes A, syncs B, and the next `add` on B does not reuse the removed id.
