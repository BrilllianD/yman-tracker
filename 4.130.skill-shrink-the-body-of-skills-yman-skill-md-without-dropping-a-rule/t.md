# Skill: shrink the body of skills/yman/SKILL.md without dropping a rule

`skills/yman/SKILL.md` is 18.3k characters (about 4.6k tokens) and loads in full on every
invocation, in the main agent and in each subagent that claims or closes a task. Rewrite the text
shorter while keeping every point: every command, flag, exit code, "never do this" entry and
ordering rule stays. Method per the `writing-for-agents` skill: delete no-op sentences, merge
duplicated statements of one rule into one place, replace prose around a command with the command.
Before editing, list the rules of the current file (one line each) and check the new text against
that list.

- Where: `skills/yman/SKILL.md`; `scripts/book.sh` builds a book page from it.
- Done when: the file is at most 11k characters; the rule list made before the edit is fully
  covered; `skills/yman/evals/run.sh --runs 3` passes no worse than a baseline run taken on the
  old text; the `verify` gate is green.
