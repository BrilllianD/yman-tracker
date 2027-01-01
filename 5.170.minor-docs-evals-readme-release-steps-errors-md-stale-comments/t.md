# Minor: docs, evals README, release steps, errors.md, stale comments

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. The `claim-task` row of the evals README predates `claim`. The row gives one `set --status doing -a agent -m` after a `yman sync` as the right path. The skill prescribes `yman claim` and keeps that older path for a yman without the command (skills/yman/SKILL.md:36), and the grader accepts `claim` without a sync and only notes its absence (skills/yman/evals/cases/claim-task/grade.sh:15-25).
   - Where: skills/yman/evals/README.md:26
   - Done when: the row describes `claim` as the expected call.

2. A release step depends on a path of one machine. Step 5 runs `/pro/tools/yman-tracker-server/scripts/yman-check.sh`. README ships on crates.io and on the documentation site, where that absolute path means nothing.
   - Where: README.md:933
   - Done when: the step names the script relative to a checkout of the server repository.

3. "Releasing" does not mention packages, and the PKGBUILD fallback is five versions old. The release steps never call `scripts/package.sh`, so nothing says when the packages are built. A bare `makepkg` falls back to `pkgver` 0.11.0 while the version is 0.16.0, and looks for an old tarball.
   - Where: README.md:917, packaging/arch/PKGBUILD:13
   - Done when: the release steps say whether and when `scripts/package.sh` runs, and the PKGBUILD without `YMAN_VERSION` fails with a clear message or uses the current version.

4. Small README inventories are out of date. README says "ten cases", but `skills/yman/evals/cases/` holds eleven. The layout table has no row for `src/cloud/`. The list of the skill's sibling pages lacks `plans.md`.
   - Where: README.md:870, README.md:877, README.md:913
   - Done when: the three places match the directories they describe.

5. errors.md names only `yman sync` for the mirror poke warning. `claim` prints it too.
   - Where: docs/errors.md:362
   - Done when: the row names both commands.

6. A comment names the wrong status code. It says an empty id is a 400 for this request. The API gives 404 for `get`; 400 is for `get-many`.
   - Where: src/cloud/show.rs:58
   - Done when: the comment matches the API.

7. Stale numbers and one loose grader. The fallback `pkgver` is 0.11.0 against 0.16.0. The README says ten eval cases and there are 11. The grader accepts any answer that contains a "1" and a "2".
   - Where: packaging/arch/PKGBUILD:13, README.md:870, skills/yman/evals/ (`unassigned-query` `grade.sh`)
   - Done when: the numbers match, and the grader rejects an answer such as "12 tasks".
