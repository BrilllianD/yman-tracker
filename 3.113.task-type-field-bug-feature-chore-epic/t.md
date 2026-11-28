# Task type field: bug, feature, chore, epic

Requested by yman-tracker-server (owner decision of 2026-11-28, open question 1 of its
`docs/domain-model.md`): task types become a real field in yman, in git mode as well as in the
server's cloud mode, instead of a tag convention.

## What

- New `m.yml` key `type`, one of `bug`, `feature`, `chore`, `epic`. Not null; a task without the
  key reads as `feature`, except the legacy rule below.
- Epics are marked by `type: epic`. Legacy: a task with no `type` key and the tag `epic`
  (case-folded) reads as `epic`. On the task's next write yman sets `type: epic` and drops the
  `epic` tag, so the marker lives in one place.
- Every rule that today tests the `epic` tag tests "is an epic" instead: `plan`, waits-on
  (`docs/commands.md:265`), the close warning and the freeing note (`docs/commands.md:594-600`,
  `docs/errors.md:230`, `docs/errors.md:248`), `rm` (`docs/commands.md:660-665`), the storage
  contract (`docs/storage.md:354-357`) and `docs/agents.md:46-52`.
- CLI: `--type <t>` on `add` and `set` (and `edit` if it takes field flags); an `ls` filter by
  type; `--json` output carries `type`. Unknown values are a usage error.
- yman older than this release keeps the key verbatim (`src/task.rs:36-53`); check that its
  epic rules still work for migrated tasks (they do not: an old binary sees no `epic` tag) and
  document the effect, or keep writing the tag alongside until a later release.

## Where

`src/task.rs` (`Meta`), `src/yml.rs`, the epic tests in `src/commands/`, the `m.yml` merge
driver, `docs/storage.md`, `docs/commands.md`, `docs/errors.md`, `docs/agents.md`.

## Done when

- `type` round-trips through `m.yml`, the merge driver resolves concurrent `type` edits like
  other scalar keys, and the legacy tag rule and migration on write are tested.
- All epic behaviour is keyed on "is an epic" with tests for both the field and the legacy tag.
- Docs updated in the same commit; a release is cut so yman-tracker-server can raise its pin
  from `0.10.0`.
