# Cloud mode: exit code 5 for a server that is unreachable or failing

Requested by yman-tracker-server (owner's answer of 2026-11-30). Specified in
`/pro/tools/yman-tracker-server`: `docs/yman-cloud.md`, sections 4 and 7, and `docs/api.md`, section
3.

## What

A new exit code, 5, produced only in cloud mode: no usable answer from the server. It covers a
connection that is refused, reset, fails DNS or times out (each after the one retry of
`yman-cloud.md`, section 4) and any `5xx` answer (not retried). The message for an unreachable
server is `error: cannot reach <url>: <why>`. Git mode never produces 5. For an agent it means
"retry later"; before repeating an `add` or a `comment` it reads the task.

The existing codes keep their meaning (`docs/errors.md:36-42`): 0, 1, 2, 3 (unresolved sync
merge, cannot occur in cloud mode), 4 (task not found only).

## Depends on

Cloud mode itself (slices 3 and 4 of `yman-cloud.md`, section 9). This task is the reminder
that the code is part of the contract; it may be closed by the slice that implements the client.

## Done when

- The code travels as a marker error like `MergePending` (`src/errors.rs`) and is recognised in
  `main`; tests cover refused connection, timeout and a `5xx`; `docs/errors.md` lists it.
- yman-tracker-server drops its mark `unverified (yman: exit code 5, not yet released)`.
