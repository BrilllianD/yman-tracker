# Sync commits yman's own interrupted work as the user's edits

One fix for both: `snapshot_dirty` must recognise a renumber, merge or fast-forward that yman itself did not finish.

🟡 A killed renumber is committed half done by the next sync. The reset at line 794 runs only on an `Err`. If yman is killed (Ctrl-C, SIGTERM, power) after the first `git mv` and before the commit, the next `sync` finds a dirty tree and commits it as "snapshot local changes". The moved task no longer collides, so `rewrite_related` never runs: `related` entries that named the old id now point at origin's different task, silently, and are pushed. The renumber subject that `log` follows is missing too. The window is short, hence not red. Same cause as the next finding: `snapshot_dirty` cannot tell yman's own unfinished work from hand edits.

🟡 An interrupted fast-forward or merge is committed as the user's own edits. git updates the worktree before the index and the ref. Killed there, or stopped by a full disk, `.yman` has files removed but not yet rewritten while HEAD is still old. The next `sync` runs `add -A` and records the missing files as local deletions. That usually surfaces as a modify/delete conflict on tasks the user never touched, and the user has to settle a conflict nobody made. Nothing distinguishes this state from hand edits. No kill is needed: on a write error yman itself exits 1 with "git merge failed" and leaves the half-updated tree. The lazy refresh does it too: `yman ls` prints "warning: refresh failed", exits 0 and leaves the tree half updated. `sync --abort` is no way out, because the snapshot commit stays, and a task whose `m.yml` was missing then lists as `broken`. A partly written attachment becomes an add/add conflict in which "ours" is the truncated file.

- Where: src/commands/sync.rs:820-830, src/commands/sync.rs:442-443; src/commands/sync.rs:424, src/commands/sync.rs:454, src/refresh.rs:103, src/commands/sync.rs:442-443
- Done when:
  - a test stops yman between the first folder move and the end of `rewrite_related` (a `git` shim that kills its parent on the first `add`), runs `sync` again, and the `related` entry names the new id.
  - a test interrupts the fast-forward after the first deletion, and the next `sync` ends with the tree equal to origin's, without a snapshot commit and without exit 3.
