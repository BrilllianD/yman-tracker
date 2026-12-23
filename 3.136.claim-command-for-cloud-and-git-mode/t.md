# Claim command for cloud and git mode

The CLI side of task 107 of yman-tracker-server, "Atomic claim of a task".

Problem: `yman set <id> --status doing -a <me>` succeeds even when another agent has just taken the
task. In git mode the guide asks for `yman sync` first and "stop if taken"; in cloud mode `sync` sends
nothing, so that line protects nothing there.

To decide:
- The form: `yman claim <id>`, or a flag on `start` or `set`.
- The exit code and the message when the task is taken; the message names the assignee and status.
- Git mode: check the local state only, or fetch first. Two clones can still collide until both push,
  so the documentation must say what the command does not guarantee.
- Assignee: the token's actor in cloud mode, `-a` or `YMAN_ACTOR` in git mode.

Acceptance: a taken task makes the command fail and changes nothing, in both modes; the guide, the
skill and docs/commands.md use the new command and correct the `yman sync` line for cloud mode.

The cloud part waits for the server endpoint. Research: ~/mem/research/2026-12-23-yman-tracker-bitbucket-agent-features.md
