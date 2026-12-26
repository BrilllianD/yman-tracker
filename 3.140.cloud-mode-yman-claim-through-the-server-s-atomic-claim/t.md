# Cloud mode: yman claim through the server's atomic claim

The cloud half of #136. Git mode shipped in 61e7306; in cloud mode `yman claim` answers
`yman claim is not available in cloud mode`, exit 1 (`src/cloud/mod.rs`).

Waits for task 107 of yman-tracker-server, "Atomic claim of a task": one conditional request.
Design: /mem/projects/yman/decisions/2026-12-26-claim-command.md.

Done when:
- `yman claim <id>` sends one request, prints what git mode prints, and exits 6 with
  `task <id> is taken: <status>, assigned to <who>` when the server says the task is taken.
- The `tests/cloud.rs` scenarios cover free, taken, missing (exit 4) and unreachable (exit 5).
- The refusal rows and the "cloud mode has no claim yet" sentences leave docs/commands.md,
  docs/errors.md, docs/agents.md, skills/yman/SKILL.md, skills/yman/cloud.md and README.md.
