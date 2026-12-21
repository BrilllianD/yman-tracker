# Skill: move rare branches of the yman skill into sibling files behind pointers

Some sections serve one branch that most invocations never reach: `Recovering from exit 3`
(about 45 lines), `Plans`, `If .yman does not exist`, `Cost`. Move each to a file beside
`SKILL.md` and leave a one-line pointer that names the condition for reading it (for example
"sync exited 3: read `EXIT-3.md` before anything else"). Keep in `SKILL.md` what every branch
needs: hot path, syncing around status changes, reading, writing, never-do, streams and exit
codes. Check first that every consumer ships sibling files: the eval fixture copies the skill
directory, `scripts/book.sh` reads only `SKILL.md`, and `~/.claude/skills/yman` is a symlink to
the directory.

- Where: `skills/yman/`, `skills/yman/evals/fixture.sh`, `scripts/book.sh`.
- Done when: `SKILL.md` holds only all-branch material plus pointers; the eval cases that hit a
  moved branch (sync conflict, plan, missing tracker) still pass with `--runs 3`; the book still
  contains the moved text.
