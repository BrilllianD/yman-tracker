# Opt-in backfill of the closed key for tasks closed before closed_at

Requested by yman-tracker-server (owner's answer G2 of 2026-11-30). Specified in
`/pro/tools/yman-tracker-server`: `docs/git-mirror.md`, section 6.4, and `docs/domain-model.md`,
section 13. Follows task 114.

## What

Task 114 stores the close time in the `m.yml` key `closed` and, for a task closed by an older
yman, derives it from the history with one `git log --grep` per command. That walk was measured
at 1.45 s median over 100,000 commits (plan of task 114, contract rule 10), and a tracker with one
such task pays it on every `ls --json` that prints a terminal task.

An opt-in command writes `closed` once into every task that is in a terminal status and has no
stored key, with the value task 114's fallback gives, in one commit. After it the walk never
runs. Nothing runs it automatically: it commits to the repository, which is the owner's choice,
and the server never calls it.

## Open before work starts

- The command's name and place (a subcommand of an existing maintenance command, or its own).
- Whether `updated` of the touched tasks changes (it should not: nothing about the task changed).
- Behaviour in a repository whose clones still run a yman older than task 114's release (the key
  is kept verbatim by them; plan of task 114, contract rule 11).

## Done when

- The command exists, is idempotent (a second run commits nothing), has tests for a version 1 and
  a version 2 tracker, and `docs/commands.md` documents it.
- yman-tracker-server drops its mark `unverified (yman: closed backfill, not yet released)`.
