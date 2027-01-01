# Minor: tests of the git side

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. Test blocks are copied. The block that reruns a unit test in a sandboxed child is repeated word for word except for the test name, and the `gitdir:` lookup of the private worktree directory is written out three times.
   - Where: src/git.rs:530-554, src/git.rs:576-600, tests/cli.rs:13876, tests/cli.rs:13953, tests/cli.rs:14146
   - Done when: each has one helper.

2. A localized-git test depends on the real clock. The test needs two `attach` runs inside one wall-clock second, sleeps to a second boundary and gives up after five tries. The two runs took about 35 ms here, so it could fail only under extreme load.
   - Where: tests/cli.rs:5730-5752
   - Done when: the two attaches run under a fixed clock, or the no-op is produced without depending on the second.

3. Two assertions are weaker than their contract. `conflict_abort` accepts any failure code where exit 1 is meant. `every_mutating_command_exits_3_during_a_merge` lists 17 commands by hand and omits `decide`, so a new writing command is not covered by a test whose name says "every".
   - Where: tests/cli.rs:2352, tests/cli.rs:3397-3415
   - Done when: the first asserts `Some(1)`, and the table includes `decide`.

4. Unused timestamp in a `yml.rs` test. `let ts = now();` is silenced by `let _ = ts;` and plays no part in the test.
   - Where: src/yml.rs:1101, src/yml.rs:1111
   - Done when: both lines are gone.

5. Input sources without a test. I found no test for empty stdin to `comment` or `state set --body-file -`, for an id given twice to a verb, for `attach` of a symlink, or for `claim` in a dirty tree or with a renamed `start` status.
   - Where: tests/cli.rs:5501, tests/cli.rs:13622, tests/cli.rs:12257, tests/cli.rs:15785
   - Done when: each case has a scenario that asserts the exit code and that no commit was made or which one was.

6. Two scenarios assert less than their name says. `comment_appends` checks `d.md` but not that a commit was made. The second case of `add_sections_refuses_bad_input` checks stderr but not the exit code.
   - Where: tests/cli.rs:1075, tests/cli.rs:11575
   - Done when: both assert the commit count and the exit code.

7. The Ctrl-C tests rely on a fixed 0.2 s sleep. The editor script sleeps 0.2 s before it signals, and assumes yman has set its signal handling by then. A loaded machine can break that.
   - Where: tests/cli.rs:5265
   - Done when: the script waits for an observable condition instead of a fixed time.
