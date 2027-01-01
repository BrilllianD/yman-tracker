# The unrelated-history recipe destroys unpushed tasks

🔴 The unrelated-history message tells the user to destroy unpushed tasks. The printed recipe is `rm -rf .yman && git update-ref -d refs/yman/local && yman init`. It deletes the only ref to every unpushed task, and the worktree's reflog goes with the folder, so nothing names those commits afterwards; the message gives neither a warning nor a backup step. `merge_base` also returns `None` for any git failure, so a damaged object or a shallow `refs/yman/remote` prints the same recipe for a history that is not unrelated.

- Where: src/commands/sync.rs:417-419, src/git.rs:307-314
- Done when: a test follows the printed recipe in a clone with an unpushed task and can still reach that task through a ref the message names; and a failing `git merge-base` (exit code other than 1) reports git's error without the recipe.
