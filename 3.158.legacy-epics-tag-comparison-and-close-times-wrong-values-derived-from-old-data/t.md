# Legacy epics, tag comparison and close times: wrong values derived from old data

The close time part belongs with task 120: its backfill must not run before the renumber case is fixed.

🟡 `tags rename` and `tags rm` silently change the type of a legacy epic. The tag list is edited before `write_meta` runs the type migration, and the migration derives the type from the edited tags. On a task without a `type` key, `tags rename epic big` or `tags rm epic` therefore stores `type: feature`. In the other direction, `tags rename foo epic` stores `type: epic`, drops the tag, and still prints `+epic -foo`. The type is never mentioned in the output or the commit subject. `set --untag epic` takes the same path.

🟡 `set` compares stored tags exactly while every reader folds them. For a hand-written `tags: [UI]`, `ls -t ui`, `yman tags` and `yman tags rm ui` all match, but `set --untag ui` prints `no changes` and `set --tag ui` adds a second spelling. storage.md:411-415 promises folding for the two readers only and docs/commands.md:1038-1043 does not mention stored spelling, so the document is incomplete rather than contradicted. Cost in leverage: the caller cannot remove a tag that the listing shows.

🟡 The history fallback of `closed_at` does not follow a renumber. The walk keys close times by the id in the subject. A task closed by an older yman and later renumbered finds nothing and falls back to `updated`, and the task that keeps the old id can receive the other task's close time. `log` already solves this with `ids::renumber_pairs`. storage.md describes the code and is silent on renumbers, so both need the rule. Cost in locality: two modules read one history with different ideas of what an id means. The backfill of task 120 would make a wrong time permanent if it uses this function. Only terminal tasks without a stored `closed` are affected, and the `created` filter and the cap at `updated` narrow the case where the other task's time is taken.

🔵 The close subject is written in one module and parsed in another, and a status with a space breaks it. src/closed.rs:83-88 splits the subject on a space, and src/config.rs:346 accepts a status with an inner space. `set` stores `closed` itself, so the parser is reached only for tasks closed by an older yman under such a status, and the time falls back to `updated`. Fix it with the renumber finding, in the same function.

- Where: src/commands/tags.rs:127, src/commands/tags.rs:157, src/commands/tags.rs:175, src/task.rs:120; src/commands/set.rs:124-126, src/commands/set.rs:270, src/commands/set.rs:276, src/tags.rs:66, src/commands/tags.rs:103; src/closed.rs:46-73, src/commands/log.rs:57-94, docs/storage.md:396-399; src/commands/set.rs:62, src/commands/set.rs:232-236, src/closed.rs:83-88, src/config.rs:346
- Done when:
  - a test on the `legacy_epic` fixture runs `tags rename epic big` and finds `type: epic` in `m.yml`, or finds the type change in the printed line.
  - with `tags: [UI]` in `m.yml`, `yman set 1 --untag ui` removes it and `--tag ui` is no change.
  - a task without `closed`, closed as 5 and renumbered to 7, shows its own close time in `show 7 --json`, and task 5 does not show it.
  - one module writes and reads the `status=` token, and a test reads back a close from `in progress`.
