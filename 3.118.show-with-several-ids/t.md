# show with several ids

Requested by yman-tracker-server (owner's answer of 2026-11-30). Specified in
`/pro/tools/yman-tracker-server`: `docs/yman-cloud.md`, section 6.1 (the `show` row), and
`docs/api.md`, section 8.5.

## What

`yman show <id>... [-n N] [--json]` takes several ids, in git mode and in cloud mode, so an agent
reads several tasks in one process (and, in cloud mode, in one request per 100 ids).

- Text: each task as `show` prints it now, in the given order, blocks separated by one empty
  line.
- `--json`: the object for one id, as now; an array for two or more.
- A repeated id prints once.
- At the first missing id the tasks before it are printed, then `task <id> not found`, exit 4.

The git-mode half does not depend on cloud mode and can land first.

## Done when

- Both output forms and the missing-id rule have tests in `tests/cli.rs`; `docs/commands.md`
  documents the form; one id behaves byte for byte as before.
- A release is cut; yman-tracker-server then drops its mark
  `unverified (yman: show several ids, not yet released)`.
