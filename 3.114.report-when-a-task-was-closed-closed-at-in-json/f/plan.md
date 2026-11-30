# yman task 114: report when a task was closed (`closed_at` in `--json`)

## Contract

This section is the agreed contract. yman-tracker-server cites it as `yman task 114`; the
implementer must not change any rule here without changing the server's documents too.

1. **JSON key.** `ls --json` and `show --json` carry the key `closed_at` on every task object
   (never on a broken-folder object `{id, dir, error}`). It sits right after `updated`:
   `ls` order `... created, updated, closed_at, attachments, comments, dir[, body]`, `show` order
   `... created, updated, closed_at, dir, body, ...`. `plan --json` is not changed.
2. **Format.** A JSON string, RFC 3339, UTC, second precision, written by `task::format_ts`
   (`src/task.rs:22-24`), e.g. `"2026-11-30T09:14:02Z"`; or JSON `null`.
3. **`null` rule.** `closed_at` is `null` if and only if the task's current status is not
   terminal per the current config (`Config::is_terminal`, `src/config.rs:200`). A task in a
   terminal status always gets a non-null value (the fallback chain in rule 9 ends in `updated`).
4. **Close, reopen, re-close.** Moving a task from a non-terminal status into a terminal one (any
   path through `set::apply`: `set --status`, `done`, `cancel`, `move`) stamps the time of that
   command. A reopen (any move to a non-terminal status) clears it: `null`. Closing again stamps
   the new time. A move between two terminal statuses (`done` to `canceled`) keeps the existing
   value: the task did not enter the closed state again.
5. **Created closed.** `add --status=<terminal>` gives `closed_at` equal to `created`.
6. **Invariant.** For every reported value, `created <= closed_at <= updated` holds for values
   yman writes itself; a value a merge or a hand edit produced is reported as stored.
7. **Stored key.** `m.yml` gets an optional top-level key `closed`, an RFC 3339 timestamp like
   `created`. It is written only when set, and omitted when unset, so the `m.yml` of every open
   task and of every task closed before this release stays byte-identical (no rewrite on
   upgrade). Position: after `related` (and after task 113's `type` when present), before the
   replayed unknown keys. Full order: `status, tags, assignee, created, updated, attachments,
   links, related, type, closed, <unknown>`. If 114 lands before 113, the order is
   `..., related, closed, <unknown>`, and 113's implementer inserts `type` before `closed`. The
   reason: an older yman replays unknown keys after `related` in the order read
   (`src/yml.rs:62-66` at `v0.10.0`), so a file rewritten by old and new binaries in turn stays
   byte-stable only if every new binary also writes `type` before `closed` at that spot. Reading accepts a missing key, an empty value and
   `null` as unset; a value that is not RFC 3339 makes the folder broken with
   ``` `closed` is not an RFC 3339 timestamp: <value>: <error> ```, the same treatment `created`
   gets (`src/yml.rs:914-919`). A stored `closed` on a task whose status is not terminal is
   ignored by the reader (rule 3) and dropped by the next `set` of that task.
8. **Merge driver.** `closed` is merged like a scalar (`merge::pick`, side that moved wins), and
   when both sides moved it differently the result is the later value, a set value beating an
   unset one (`Option<DateTime<Utc>>::max`). It never conflicts. The reader's status rule then
   decides whether it is reported.
9. **Source and fallback.** For a task in a terminal status:
   a. the stored `closed` when present;
   b. otherwise the history fallback: the latest author time (`%at`) among commits reachable from
      `LOCAL` (`src/repo.rs`, as `yman log` uses it at `src/commands/log.rs:12-13`) whose subject
      is `task(<id>): set <tokens>` with a token `status=<old>-><new>` where `<new>` is terminal
      and `<old>` is not (current config); a candidate earlier than the task's `created` is
      discarded; the result is `min(candidate, updated)`;
   c. otherwise `updated`.
   This covers tasks closed by any yman older than this release without a migration step: the
   subject format `status={}->{}` is unchanged since the first tag (`v0.2.0:src/commands/set.rs:32`,
   now `src/commands/set.rs:46`), and every `set` commits at once (`src/commands/set.rs:195`), so
   the commit time is the close time. A version 1 (flat) tracker works the same way: neither the
   stored key nor the subjects depend on the archive layout.
10. **Cost.** A task with the stored key costs no git. The fallback is one
    `git log --format=%at%x09%s --fixed-strings --grep=status= LOCAL` per command, run only when
    the output needs `closed_at` for at least one terminal task without the key, and zero
    processes otherwise; text `ls` never runs it. Measured on this machine:
    `git log --format=%ct%x09%s` over 1,836 commits took 50 ms (`/pro/Logistic/logistic`,
    commit-graph present), about 27 us per commit including process start; over the 399 commits
    of `/pro/tools/yman-tracker` the grep form took 38 ms. That repository has about 3.5 commits
    per task; at 5 commits per task the server's sizing point of 20,000 tasks is about 100,000
    commits, so the fallback extrapolates to at most about 2.7 s per `ls -a --json` call, and
    only for trackers with tasks closed before this release. One `git log` per task would be
    20,000 processes, at 5 ms or more each over 100 s, which is ruled out.
    Measured afterwards at that scale (2026-11-30, git 2.56.0, the same machine under other
    load): a synthetic history of 100,000 commits with yman's subjects, 40,000 of them matching
    `status=`, repacked and with a commit-graph; the grep form took 1.45 s median and 1.93 s
    maximum over 10 runs. A tracker of that size with one task closed before this release pays
    that on every `ls --json` that prints a terminal task; the server's mirror index is such a
    caller.
11. **Older yman and the stored key.** Every yman from `v0.2.0` on keeps an unknown top-level
    `m.yml` key verbatim through a rewrite (commit `9f9ddd2`, first in `v0.2.0`; at `v0.10.0`:
    `src/yml.rs:331-335` keeps it, `src/yml.rs:65-67` replays it after the known keys,
    `src/task.rs:41-53` documents the invariant). So an older yman never drops `closed`: it keeps
    the line in place (rule 7 puts it where an older binary replays it, so the line does not move
    when binaries alternate and the older driver's text fallback sees no moving line), and it
    never updates it. Consequences, accepted: an older yman's
    reopen leaves a stale `closed` that this release ignores (rule 3); an older yman's reopen
    followed by its re-close leaves the earlier close time in place, and this release reports
    that earlier time. An older yman's merge driver treats `closed` as an unknown block and can
    send a both-sides change to the text merge.
12. **Human `show`.** The text form appends `   closed: <ts>` to the `created: ...   updated: ...`
    line when `closed_at` is non-null; for an open task the output is byte-identical to today.

## Context

yman (`/pro/tools/yman-tracker`, Rust, at `v0.10.0`) stores a task as a folder with `m.yml`
(`Meta`, `src/task.rs:27-39`; hand-written reader and writer in `src/yml.rs`), merged by a
field-wise driver (`src/merge.rs:23-60`). Status changes all go through `set::apply`
(`src/commands/set.rs:27-206`), which knows `was_open` (line 32) and computes `closed` (line 204).
`add` builds `Meta::new` (`src/commands/add.rs:114`). JSON objects start with
`commands::task_json` (`src/commands/mod.rs:65-73`); `ls` and `show` append the rest
(`src/commands/ls.rs:146-171`, `src/commands/show.rs:136-175`). `ls` currently touches no git
(`docs/commands.md:150`, pinned by `a_read_only_command_spawns_at_most_one_git` in
`tests/cli.rs:8017-8047`). The consumer is yman-tracker-server's git mirror, which takes the key
as is (`/pro/tools/yman-tracker-server/docs/git-mirror.md` section 6, `docs/domain-model.md`
section 13) and replaces a `null` on a closed task with `updated_at` itself.

## Approach

Store `closed` in `m.yml` at the moment of close, so the steady state costs nothing, and fall
back to one subject-only `git log` walk for tasks closed before the release. Subjects, not
`m.yml` diffs, because yman's `set` subject already records every status transition in a stable
format, and a walk without diffs is the cheapest history read git offers. The resolver lives in
one new module shared by `ls` and `show`. Rejected: history alone (every call pays the walk
forever); `updated` alone as the fallback (a bulk retag would make every old closed task look
closed today, which breaks the server's "closed in the last 14 days" board column); a cache file
(new per-clone state for a cost that only legacy trackers pay).

Sizing: W = 6

## Global constraints

- The `## Contract` section above is binding for this task and for yman-tracker-server.
- New public names, exactly: `Meta::closed: Option<DateTime<Utc>>` (`src/task.rs`), module
  `src/closed.rs` with `pub fn closed_at(ctx: &Context, tasks: &[&Task]) -> Vec<Option<DateTime<Utc>>>`
  (one entry per input task, same order) and the pure helper
  `pub fn entering_close(subject: &str, is_terminal: impl Fn(&str) -> bool) -> Option<String>`
  (returns the task id when the subject is a `set` that moved an open task to a terminal status).
- Task 113 (`type` field) touches the same `Meta`, `render`, `parse`, `three_way` and JSON
  builders; whichever lands second rebases onto the other. Both ship in one release. The `m.yml`
  order is shared with task 113's Contract rule 2
  (`/home/bronnikov/.claude/plans/ytserver-finish/yman-113-plan.md`): `related, type, closed,
  <unknown>`, whichever lands first.

### Task 1: `closed` key, resolver, `closed_at` in `ls --json` and `show --json`

Size: 6 (files 13; +2 new m.yml key, JSON key and resolver interface; +1 more than ten files read)

Goal: `closed_at` behaves exactly as `## Contract` rules 1-12 say, with integration tests for each
case in "Done when" of the task: closed by `set`/`done`, by `cancel`, created closed, reopened,
closed in another clone and merged, closed by an older yman, version 1 tracker. Docs change in the
same commit. Non-goals: `plan --json`, a release commit (cut with task 113 by the main agent), a
cache, following sync renumbers in the fallback, any write by `ls` or `show`.

Files:
- `src/task.rs`: add `pub closed: Option<DateTime<Utc>>` to `Meta` (after `updated`, with a doc
  comment pointing at the contract); `Meta::new` sets `closed: None`.
- `src/yml.rs`: `render` writes `closed: <format_ts>` only when `Some`, after `related` (after
  `type` if 113 has landed) and before the `meta.unknown` replay loop (`src/yml.rs:62-66`);
  `parse` gains a `"closed"` arm using `opt_scalar_value` (`src/yml.rs:442`) then `timestamp(…,
  "closed")` (`src/yml.rs:914`); the unit-test `meta()` builder (`src/yml.rs:926`) gets the field.
- `src/merge.rs`: `three_way` sets `closed` per contract rule 8; test builder `meta()`
  (`src/merge.rs:150`) gets the field.
- `src/commands/set.rs`: in `apply`, after `t.touch()` (line 186) and before `write_meta`:
  terminal now and `was_open` gives `t.meta.closed = Some(t.meta.updated)`; not terminal now
  gives `None`; terminal to terminal leaves it.
- `src/commands/add.rs`: in `create` after `Meta::new` (line 114), when
  `ctx.config().is_terminal(&spec.status)`, set `meta.closed = Some(meta.created)`.
- `src/closed.rs` (new): `closed_at` and `entering_close`, per contract rule 9, with unit tests
  for `entering_close` (open to done, todo to canceled, done to canceled is `None`, done to todo is
  `None`, `add` subject is `None`, a status name containing `-`, a subject with other tokens before
  and after `status=`).
- `src/main.rs`: `mod closed;` in the alphabetical list.
- `src/commands/ls.rs`: `print_json` gets the resolved values and emits
  `.opt("closed_at", ...)` after `updated`. Resolve only in the JSON branch, so text `ls` stays
  git-free.
- `src/commands/show.rs`: resolve once in `run` for the one task; JSON emits `closed_at` after
  `updated`; text appends `   closed: <ts>` per rule 12 (`src/commands/show.rs:69-73`).
- `tests/cli.rs`: scenarios below; extend `task_json_key_order_is_pinned` (line 7217) with
  `"updated":"…","closed_at":null,"attachments"` for `ls` and the `show` equivalent.
- `docs/commands.md`: add `closed_at` to the key lists at lines 186 and 236-237 with one sentence
  of meaning pointing at `storage.md`; amend line 150 and line 183 ("touches no git", "costs no
  git") to say `--json` may run one `git log` for tasks closed before this release.
- `docs/storage.md`: the `m.yml` example and key list (`docs/storage.md:329-360`) gain `closed`
  with rules 3, 4, 5, 7, 9 (in the example, `closed` follows `related`); the merge table (`docs/storage.md:451-456`) gains the rule 8 row; the
  older-binary paragraph near line 378 gains rule 11's consequences.
- `CHANGELOG.md`: under `## [Unreleased]` an `### Added` entry for `closed_at`.

Reuse: `task::format_ts`, `task::now`, `Config::is_terminal`, `Git::out` (`src/git.rs:240`),
`repo::LOCAL`, `json::Object::opt` (`src/json.rs:72`), fixture helpers in `tests/common/mod.rs`
(`Fx::new`, `shared`, `v1_config`, `v2_config`, `git`, `git_spawns`, `task_dir`, `write`, `read`).

Interfaces: consumes nothing from earlier tasks. Produces the contract keys for
yman-tracker-server and for task 113's rebase.

Steps:
1. `src/task.rs`, `src/yml.rs`: field, render, parse. Proof: yml unit tests for round-trip with
   `closed` set (`parse(render(m)) == m`), render of `closed: None` byte-identical to today's
   output, `closed: null` and missing key read as `None`, a bad value errors with the rule 7 text,
   a file with `closed` followed by an unknown key renders back byte-identical (`closed` stays
   between `related` and the unknown block), and `closed` placed anywhere else by a hand edit is
   read into the field, not into `unknown`.
2. `src/merge.rs`: rule 8. Proof: unit tests next to
   `updated_takes_the_later_value_and_created_the_earlier` (`src/merge.rs:330`): one side closes
   (taken), one side reopens with the other unchanged (`None`), both close with different times
   (the later), one sets and the other clears (the set one).
3. `src/commands/set.rs`, `src/commands/add.rs`: stamping. In `apply` stamp from
   `t.meta.updated` after `touch`, so `closed == updated` at close.
4. `src/closed.rs`, `src/main.rs`: resolver. Collect ids of terminal tasks with `closed == None`;
   when the set is empty return without spawning git. Otherwise run once
   `ctx.wt.out(&["log", "--format=%at%x09%s", "--fixed-strings", "--grep=status=", LOCAL])`; a
   failing call is treated as empty history (reads never refuse). For each line parse `%at` as
   seconds, run `entering_close`, keep the maximum per needed id; then apply the `created` lower
   bound and `min(…, updated)`, and `updated` when nothing was found. Parsing in
   `entering_close`: `subject.strip_prefix("task(")`, `split_once("): set ")`, tokens split on
   `' '`, a token `status=<v>` with `v.split_once("->")`.
5. `src/commands/ls.rs`, `src/commands/show.rs`: emit, per rule 1 and 12.
6. `tests/cli.rs`, scenarios, each asserting the exact `closed_at` value of `ls -a --json` and of
   `show --json` (read times with `fx.read` of `m.yml` or `fx.git(&fx.a.join(".yman"), ["log",
   "-1", "--format=%at", ...])` formatted with `chrono` as `%Y-%m-%dT%H:%M:%SZ`):
   - `done` gives `closed_at == updated` and `m.yml` holds `closed:`; `show` text has `closed:`.
   - `cancel` (v2 config with `statuses.cancel`) likewise; then `move` to another terminal status
     keeps the value.
   - `add --status=done` gives `closed_at == created`.
   - `reopen` gives `null` and removes `closed:` from `m.yml`; `done` again gives the new value.
   - two clones: b closes and syncs, a syncs, a reports b's value; both close the same task
     concurrently and sync, both report the later one and no conflict is left.
   - closed by an older yman: after `done`, rewrite `m.yml` with plain file writes to drop the
     `closed:` line and set `created: 2020-01-01T00:00:00Z` and `updated: 2030-01-01T00:00:00Z`,
     commit in `.yman` with `fx.git`; `closed_at` equals the author time of the
     `status=todo->done` commit (proves history, not `updated`). A second task whose status was
     set to `done` by a hand edit committed as `hand edit` reports its `updated`.
   - version 1 tracker (`fx.v1_config`): the stored and the history case both give the value.
   - cost: in `a_read_only_command_spawns_at_most_one_git` style, `ls -a --json` with only tasks
     closed by this release spawns the same count as `ls`; with a legacy closed task, one more;
     text `ls` with a legacy closed task spawns no extra git.
7. Docs and `CHANGELOG.md` per Files. Proof: `sh scripts/book.sh` passes.

Tests and gates:
- `cargo test closed`, `cargo test --test cli closed_at`, `cargo test merge`, `cargo test yml`
- `cargo test --test cli task_json_key_order_is_pinned a_read_only_command_spawns_at_most_one_git`
- repo gate (`.claude/skills/verify/SKILL.md`): `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings`, `YMAN_TEST_NO_SKIP=1 cargo test`, the symref
  spike, `sh scripts/book.sh`.

## Risks

- Sync renumbers are not followed by the fallback: a task renumbered by a sync collision and
  closed before that sync falls back to `updated`, and the task that kept the id could pick up the
  other task's close time; the `created` lower bound filters most of it. Only legacy tasks are
  affected; new closes use the stored key.
- A status change by hand edit leaves no `set` subject; the fallback gives `updated`, and a later
  `set` that keeps the task closed does not stamp it (terminal to terminal keeps).
- Mixed-version clones (contract rule 11) can report an earlier close time after an older yman's
  reopen and re-close. The server pins one yman, so its own clone is never mixed.
- The fallback cost (up to about 2.7 s at 100,000 commits) is extrapolated, not measured at that
  scale; it is paid only by trackers with tasks closed before this release.
- A config change of which statuses are terminal is applied retroactively to history and to the
  `null` rule; a stored `closed` on a status that stopped being terminal is ignored.

## Open questions

- Should the fallback also be offered as a one-off repair that writes `closed` into old tasks?
  Assumption: no, the task forbids a migration step; the stored key arrives naturally on the next
  close only.
- Should `plan --json` carry `closed_at`? Assumption: no, the server reads only `ls` and `show`;
  a later task can add it after `updated` in the same way.
