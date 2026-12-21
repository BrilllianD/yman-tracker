# Skill: one source of truth between yman guide and the yman skill

`docs/agents.md` (4.8k, printed by `yman guide`) and `skills/yman/SKILL.md` state the same
agent-facing rules twice, and `CLAUDE.md` requires a changed flag or exit code to move in both
plus `README.md` and `after_help`. Decide which facts live where: either the skill keeps only what
the guide lacks and tells the agent to run `yman guide` for the rest (one extra command per
session, no duplicated text), or the guide stays a short subset and the skill is the full text.
Then remove the duplicated statements from the loser. Needs the owner's decision on the direction.

- Where: `docs/agents.md`, `src/commands/guide.rs`, `skills/yman/SKILL.md`, the "agent-facing
  surface" paragraph of `CLAUDE.md`.
- Done when: the decision is recorded (`yman decide` or the task body); each rule is stated in
  one of the two files; `CLAUDE.md` names the new split; evals pass with `--runs 3`.
