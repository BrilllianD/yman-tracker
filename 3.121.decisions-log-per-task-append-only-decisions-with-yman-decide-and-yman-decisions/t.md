# Decisions log: per-task append-only decisions with yman decide and yman decisions

Requested by the owner on 2026-12-04. Background and research:
`~/mem/agents/claude-code/2026-12-04-100x-ideas-handoff.md` (idea taken from the `decisions.tsv`
of 100x-engineer-skill).

## What

A durable, append-only log of non-obvious decisions, stored next to the task they belong to. A
row is written when someone could reasonably have chosen differently; routine edits stay in git.

- Storage: one append-only file per task folder, modelled on `d.md` (entries with timestamp and
  author, `merge=union` in `.yman/.gitattributes`, sorted by time on read). No `config.toml`
  version bump. Existing clones must get the new attribute line.
- Entry fields: timestamp, author, phase (free text), decision, why, evidence with an enforced
  class `measured | inferred | guess`, result (`keep | revert | open | done`, default `open`).
- Write: `yman decide <id> ...`, a mutating command (lock, autosync, refused during a merge).
  A decision that belongs to no single task is written to its epic.
- Read: `yman decisions [--task <id>] [--tail N] [--json]`: one task, or all tasks (open and
  closed) merged and sorted by time. It is a reader and works during a pending merge, like `log`.

## Open before work starts

- The file name and the exact entry format (reuse of `discussion::append_entry` and `parse`, or a
  sibling with fields).
- The flag set of `decide` and how multi-line text is given (`-m`, `--body-file`, stdin).
- How an existing clone gets the new `.gitattributes` line (init repair, or on first `decide`).
- Whether `yman show` mentions that a task has decisions.

## Done when

- Both commands exist with tests, including a two-clone scenario where concurrent `decide` calls
  on one task sync without a conflict, and one for a tracker created before this change.
- `docs/commands.md`, `docs/storage.md`, `docs/errors.md`, `CHANGELOG.md`, `README.md`,
  `skills/yman/SKILL.md` and `docs/agents.md` (within its line cap) describe them.
