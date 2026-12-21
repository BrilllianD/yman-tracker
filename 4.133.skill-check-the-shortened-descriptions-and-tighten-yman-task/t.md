# Skill: check the shortened descriptions and tighten yman-task

Commit `3a23380` shortened the always-loaded descriptions (`yman` 535 to 365 characters,
`yman-task` 346 to 297) without an eval run. Confirm the triggers still fire: the skill loads in a
repo with `.yman/` when the prompt mentions a task, ticket or backlog, and when it contains a
`yman` command; `yman-task` loads on a request to file the user's list of bugs or ideas. Then
shorten the `yman-task` body (3.9k) the same way as the `yman` body, keeping every rule.

- Where: `skills/yman/SKILL.md` and `skills/yman-task/SKILL.md` frontmatter and body;
  `skills/yman/evals/`.
- Done when: `skills/yman/evals/run.sh --runs 3` passes on the new descriptions; a trigger check
  for `yman-task` is run by hand or added as an eval case and passes; the `yman-task` body is
  shorter with its rule list covered.
