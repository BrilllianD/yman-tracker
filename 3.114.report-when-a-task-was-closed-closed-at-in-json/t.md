# Report when a task was closed (closed_at in --json)

Requested by yman-tracker-server (owner decision of 2026-11-29, open question 2 of its
`docs/domain-model.md`): the server needs to know when a task of a git-mode repository was
closed, and it must get that from yman's CLI. Its mirror reads only `--json` output and never
parses task files, so deriving the time itself from `m.yml` history was rejected.

## What

- `ls --json` and `show --json` carry a key `closed_at` on every task object: the time, RFC 3339
  with second precision, at which the task last entered a terminal status. `null` for a task
  that is not in a terminal status. A reopen clears it; closing again gives the new time.
- A task created directly in a terminal status (`add --status=done`) has the time of its
  creation.
- How yman obtains the value is decided here, not by the server: from the git history of the
  task's `m.yml` `status`, or from a key written at close with a history fallback for tasks
  closed by an older yman. Either way a repository whose tasks were closed before this release
  must report a time for them without a migration step, and a version 1 (flat) tracker must
  work too.
- Cost matters: the server calls `ls --json` over a whole tracker on its first index (20,000
  tasks is its sizing point), so the value must not cost one `git log` per task on every call.
- The human-readable `show` may print it as `closed:` next to `created:` and `updated:`.

## Where

`src/task.rs`, the `ls` and `show` commands in `src/commands/`, the JSON output code,
`docs/commands.md` (the `--json` key lists), `docs/storage.md` if a key is stored in `m.yml`
(then the merge driver as well).

## Done when

- `closed_at` is in `ls --json` and `show --json` with tests for: closed by `set`/`done`, closed
  by `cancel`, created closed, reopened, closed in another clone and merged, a task closed by a
  yman older than this release, a version 1 tracker.
- `docs/commands.md` documents the key in the same commit; a release is cut so
  yman-tracker-server can raise its pin from `0.10.0` (together with task 113, the field `type`).
