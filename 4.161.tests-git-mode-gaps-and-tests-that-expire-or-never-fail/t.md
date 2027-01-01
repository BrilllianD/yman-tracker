# Tests: git mode gaps and tests that expire or never fail

🟡 Renumber with attachments, a submodule and a linked worktree of a bare repository have no test. `a_failed_renumber_restores_yman` covers only the error return, without attachments. Nothing runs yman inside a submodule or in a linked worktree of a bare project repository. The two tests where both sides retitle one task assert exit 3 only, not the two folders or how to settle them. Interruptions and priority splits are in the "Done when" lines of the findings above.

🟡 The legacy `closed_at` tests stop passing in 2030. `make_legacy` writes `updated: 2030-01-01T00:00:00Z` as "far ahead", and `closed_at` is capped at `updated`. From that date the commit time of the close is later than the cap, so the tests that compare it with the history fail.

🟡 Failed commits are not tested for five commands. The rollback scenarios do not make a commit fail for `comment`, `rm`, `tags rename`, `decide` or `state set`. docs/commands.md promises that their files are put back, and that `rm` on a dirty tree leaves its folder deleted but unstaged.

🟡 Skipped tests keep CI green. `YMAN_TEST_NO_SKIP` is not set, although the helper names CI as its purpose. A scenario skipped for an environment reason counts as passed. A skip does print `SKIPPED <name>` in the log. `.claude/skills/verify/SKILL.md` changes together with `ci.yml`.

- Where: tests/cli.rs:1691, src/commands/sync.rs:820-830, src/repo.rs:194-212; tests/cli.rs:14616; tests/cli.rs:13979; .github/workflows/ci.yml:65-71, tests/common/mod.rs:604
- Done when:
  - each listed case has one test.
  - `make_legacy` derives `updated` from the current time, or uses a year such as 9000.
  - one table-driven test fails the commit for each and compares `.yman` with its state before.
  - CI and the `verify` skill set the variable and stay green.
