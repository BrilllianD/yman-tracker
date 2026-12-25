# Skill: medium optimization of the yman and yman-task skills

`skills/yman/SKILL.md` is 17,771 bytes and loads in full on every invocation, in the main agent and
in subagents. Medium pass over both skills: make them clearly shorter without dropping a rule, and
without the deep rewrite of #130 or the ownership change of #132.

## Scope

- `Plans` (about 3 kB) serves one branch: move it to a sibling `plans.md` and leave a pointer that
  names when to read it (creating, reading or closing an epic or its steps). This is the main part
  of #131 still open: `ba8bbee` already moved cloud mode, exit 3 and first setup.
- State each rule once. Known repeats: `comment` without `-m` hangs on stdin (`Writing` and
  `Never do this`); exit 5 (exit table and the list under it); resolving `state.md` conflicts
  (`Project state` and exit 3); capping `ls` with `-n` (`When asked for the task list` and `Cost`).
- Cut sentences that explain without changing what the agent does. Remove bold used only for
  emphasis, and hard wraps in prose. Keep tables, code blocks, backticks, bullets and links.
- Shorten the body of `skills/yman-task/SKILL.md` (3,850 bytes) the same way. This covers the body
  half of #133.

Out of scope: the 11k target of #130, the guide/skill split of #132, frontmatter descriptions.

## Method

List every rule of the old text first, one line each (command, flag, exit code, prohibition,
ordering), then check the new text against the list.

`tests/cli.rs` (around line 8770) pins the sibling file set, the links, the section headings and the
exit table; `CLAUDE.md` and `scripts/book.sh` name or read the siblings. Update them with the split.

## Done when

- `skills/yman/SKILL.md` is at most 13,000 bytes and `skills/yman-task/SKILL.md` at most 3,200.
- Every rule on the list is present in `SKILL.md` or in a sibling with a pointer.
- `skills/yman/evals/run.sh --runs 3` is no worse than a baseline run on the old text.
- The book builds with `plans.md` in it, and the `verify` gate is green.
- #130, #131 and #133 have a comment saying what is left of each.
