# Cloud mode: yman inbox (list notifications, mark read)

Requested by yman-tracker-server (owner's answer of 2026-11-30). Specified in
`/pro/tools/yman-tracker-server`: `docs/yman-cloud.md`, sections 6.1 and 6.2, and `docs/api.md`,
section 18.

## What

A command for an agent to read its notifications in cloud mode.

- `yman inbox [--all] [-n N] [--json]`: `GET /api/v1/inbox` (not under the project path: the
  notifications of every project the token can see), `unread=true` unless `--all`, `-n` as
  `limit`. One line per notification, newest first:
  `<notification id>  <created_at>  <reason>  <event kind>`; a read one (with `--all`) ends in
  `  (read)`. `--json` prints the response body.
- `yman inbox read <notification id>... | --all`: `POST /api/v1/inbox/read`; prints
  `read <n>, unread <m>`; ids the server skips are not an error.
- Git mode refuses with
  `error: yman inbox needs cloud mode; notifications live on the server`, exit 1.

The subcommand name `read` is a choice of the specification's authors that the owner may still
change; check `yman-cloud.md` before starting.

## Depends on

Cloud mode itself (the slices of `yman-cloud.md`, section 9).

## Done when

- Both forms work against the server's contract with tests, `docs/commands.md` documents them.
- yman-tracker-server drops its mark `unverified (yman: inbox command, not yet released)`.
