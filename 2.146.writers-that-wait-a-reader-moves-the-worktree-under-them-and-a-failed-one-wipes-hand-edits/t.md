# Writers that wait: a reader moves the worktree under them, and a failed one wipes hand edits

All three come from one fact: the clone is checked or locked before the command waits for a person, a pipe or the network. Design the fix once: read the input first, then lock, then check and write.

🔴 A reader can fast-forward `.yman` under a writer that holds the lock. Lazy refresh and `yman refresh` move `LOCAL` and the working files without the clone lock, and git's `index.lock` protects the index only, not a writer's load, change and write of `m.yml`. While `comment` waits for stdin or an editor (the tree is clean), a `git fetch` followed by any reader such as `yman ls` fast-forwards `.yman`; the `m.yml` loaded before the wait is then written whole and committed on top. Another clone's claim, status, tags or assignee are silently reverted, and the next `yman sync` pushes the revert to everyone. This is the default `lazy` policy. `set` has the same gap for milliseconds only; `edit` loads again after the editor and fails only when the folder moved.

🔴 A failed command deletes hand edits made in `.yman` while it ran. `clean_before` is read at the start, but the undo runs `reset --hard` and `clean -fd` on the whole worktree at the end. Anything a person saves in `.yman` in between is destroyed without a message: while an `add -e` or `comment -e` editor is open and then exits non-zero, while an `rm` prompt waits and is answered `n`, while stdin is slow, or while `claim` talks to origin. Hand edits are a supported workflow (`sync` snapshots them), and the comment at mod.rs:223-225 states that only the command's own changes are discarded.

🟡 The clone lock is held while reading stdin or a prompt, so a pipe between two commands can hang. The lock is taken before stdin is read and has no timeout. In `yman done 3 | yman comment 5`, if the right side gets the lock first, it waits for end of file while the left side waits for the lock: neither ends. An unanswered `rm` prompt blocks every other writer in the same way. docs/commands.md:20-23 names only the open editor.

- Where: src/main.rs:125, src/main.rs:135-137, src/refresh.rs:95-103, src/cli.rs:797-803, src/commands/comment.rs:81, src/commands/comment.rs:123, src/task.rs:690-695, docs/commands.md:18; src/commands/mod.rs:260, src/commands/mod.rs:261, src/commands/mod.rs:236, src/commands/claim.rs:137; src/main.rs:126, src/commands/comment.rs:104, src/commands/mod.rs:48
- Done when:
  - with the clone lock held by another process, a reader leaves `refs/yman/local` where it is (it tries the lock without waiting and skips the refresh), and docs/commands.md §1 says so.
  - a test uses an `EDITOR` script that writes to another task's `t.md` and exits 1 under `comment -e`, and that text is still on disk afterwards.
  - a test starts `comment 1` with an open stdin pipe, runs `done 2` to completion, then closes the pipe and sees both commits.
