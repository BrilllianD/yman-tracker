# yman task 113: task type field (`bug`, `feature`, `chore`, `epic`)

Repo: `/pro/tools/yman-tracker`, written against `main` at `137f749` (release `v0.10.0`). Line
numbers below are from that commit; re-locate by symbol name if they have moved.

## Contract

This section is the agreed interface. yman-tracker-server cites it (`docs/domain-model.md` section
5, `docs/git-mirror.md` sections 2 and 6, `docs/api.md:365`, `docs/yman-cloud.md`); do not change
any of it without changing those documents.

1. **Enum.** `bug`, `feature`, `chore`, `epic`, always in that order (help text, clap's
   `[possible values: …]`, docs). Lowercase on the wire and on disk.
2. **`m.yml` key** `type`, a plain scalar (`type: epic`). Position: after `related`, before the
   replayed unknown keys. Reason: an older yman reads `type` as an unknown key and re-emits it
   right after `related` (`src/yml.rs:62-66`), so a file rewritten by old and new binaries in turn
   stays byte-stable and git's text-merge fallback sees no moving line.
3. **Read rule** (one function, `Meta::task_type`): key present gives its value; key absent and a
   tag that folds to `epic` (`tags::fold`) gives `epic` (legacy); key absent otherwise gives
   `feature`. With the key present the tag `epic` is an ordinary tag. Reading accepts the value
   trimmed and case-folded (`Epic` reads as `epic`); `type:` bare, `type: null` or blank reads as
   key absent. Any other value makes the task broken (like a bad timestamp) with the error text
   `unknown type "<value>"; allowed: bug, feature, chore, epic`; `ls` lists it as a broken row and
   writes refuse it as for any broken folder, so a newer type never gets overwritten.
4. **Migration on write.** Every write of `m.yml` through `Task::write_meta` first settles the
   type: if the key is absent it is set to the value the read rule gives, and when that value came
   from the legacy tag every tag that folds to `epic` is dropped. Therefore every task yman writes
   from this release on carries `type:`. The merge driver does not migrate (it renders the merged
   `Meta` as merged). Reads never write.
5. **Old yman, decision: drop the tag on the next write; do not write both.** Reasons: the task
   text and the server spec already say so (`domain-model.md:186-190`, `git-mirror.md:337-339`);
   two markers can disagree (an old yman's `--untag epic` against `type: epic`) and would need a
   second migration release to remove; the effect on an old binary is advisory output only, never
   data loss. Effect, documented in `CHANGELOG.md` and `docs/storage.md`: a yman `<= 0.10.0` keeps
   `type` verbatim (`src/task.rs:40-53`, `src/yml.rs:331-335`) but does not see a migrated task
   (`type: epic`, no tag) as an epic: in its `plan` a blocked step shows the epic under `waits on`
   and is not freed until the epic closes; closing the epic prints `no longer waits` notes instead
   of the open-steps warning; `rm` of it prints freeing notes; `ls -t epic` no longer finds it.
   `plan <id>` itself still lists the steps (it does not test the marker). The fix is to upgrade
   every clone of a project.
6. **CLI flags**, all spelled `--type <TYPE>` (long only, no short form, `value_name = "TYPE"`),
   parsed by clap as a value enum:
   - `add --type <TYPE>`: once; absent means the read rule applies at the write, so
     `add -t epic` still creates an epic (stored `type: epic`, tag dropped) and a plain `add`
     stores `type: feature`. With `--type` given, the value is stored and `-t epic` stays a plain
     tag.
   - `set --type <TYPE>`: once; joins the `changes` group, so `set <id> --type bug` alone is a
     valid call. A value equal to the current read value is no change (`no changes` when nothing
     else moved). Otherwise the change token is `type=<old>-><new>` and the printed line
     `<id>: type <old> -> <new>`. Setting the type of a task without the key also drops its
     `epic` tags (the marker moves into the field). It is applied before `--tag`, so
     `--type bug --tag epic` keeps `epic` as a plain tag.
   - `ls --type <TYPE>`: repeatable; keeps a task whose read type is any of the values; ANDs with
     every other filter. Legacy epics match `--type epic`.
   - `edit` takes no field flags and gets no `--type`.
   - A bad value is a usage error, exit `2`, from clap, before anything runs. stderr begins with
     these two lines, the rest is the parser's (it may add a `tip:` line):
     `error: invalid value 'story' for '--type <TYPE>'` and
     `  [possible values: bug, feature, chore, epic]`. Giving `--type` twice on `add` or `set` is
     clap's `the argument '--type <TYPE>' cannot be used multiple times`, also exit `2`.
7. **`--json`.** Key `type`, a string, present on every task object of `ls --json`,
   `show --json` and the `steps` of `plan --json`, placed right after `title`:
   `{id, priority, status, title, type, tags, assignee, …}`. The value is the read value, so a
   legacy epic prints `"type":"epic","tags":["epic"]` (tags as read, not migrated). Broken rows
   (`{id, dir, error}`) get no `type`. The `plan --json` head object is unchanged.
8. **`show` text.** The header line becomes
   `priority: <p>   status: <s>   type: <t>   assignee: <a>   tags: <tags>`. The `ls` table gets
   no column.
9. **"Is an epic"** is `Meta::task_type() == TaskType::Epic` everywhere: `plan::is_epic`
   (`src/plan.rs:57`), which serves waits-on, the close warning, the freeing note and `rm`.
10. **Merge driver.** If the key is absent on all three sides, the result has no key. Otherwise
    the result is `Some(pick(base.task_type(), ours.task_type(), theirs.task_type()))`, the same
    `pick` as every scalar (`src/merge.rs:128`): a side that did not move yields; two different
    moves conflict and the driver falls back to `git merge-file`. Comparing read values (not the
    raw `Option`) means an incidental migration on one side (`None` to `Some(feature)`) never
    conflicts with a deliberate `set --type` on the other. `tags` merge as before.
11. **Versions.** No config or storage version bump: the key lives in `m.yml`, which has no
    version, and every older yman preserves unknown top-level keys. `.yman/config.toml` stays at
    version 2 (`src/config.rs:262-266`).
12. **Release.** Not part of this task's commit. The next minor release (`0.11.0`) ships it, cut
    per `README.md` "Releasing" once task 114 (`closed_at`) is in too, so the server can raise its
    pin from `0.10.0` once.

## Context

Epics are today a tag convention: `plan::is_epic` (`src/plan.rs:56-59`) tests a tag folding to
`epic`, used by `waits_on` (`:84`), `report_closed` (`:115`) and `rm` (`src/commands/rm.rs:33`).
`Meta` (`src/task.rs:27-39`) has no type; `src/yml.rs` renders (`:35-67`) and parses (`:284-366`)
`m.yml` by hand, keeping unknown keys verbatim. The merge driver (`src/merge.rs:25-66`) merges
field by field with `pick`. CLI args are in `src/cli.rs` (`AddArgs:167`, `LsArgs:206`,
`SetArgs:290`); value enums follow the `SchemeArg` pattern (`src/cli.rs:92-108`). JSON objects
start from `commands::task_json` (`src/commands/mod.rs:65-73`). Every `m.yml` write goes through
`Task::write_meta` (`src/task.rs:616-620`), called from `add`, `set`, `edit`, `comment`, `attach`,
`detach`, `rm`, `tags`, and `sync` renumbering.

## Approach

Add a `TaskType` enum and `Meta.kind: Option<TaskType>` (`None` = key absent) in `src/task.rs`,
with the read rule and the migration as `Meta` methods; `write_meta` settles before rendering, so
"next write" needs no per-command code. `is_epic` becomes the read rule. The CLI gets one value
enum used by three flags; `task_json` gains one key. This is the smallest fit: one field, one
read rule, one write hook, and the existing `pick` for merging. One commit (code, tests, docs,
changelog), as the repo's one-task-per-commit rule asks.

Sizing: W = 6

## Global constraints

- The `## Contract` section above is binding for this plan and for yman-tracker-server.
- Rust field name is `kind` (`type` is a keyword); the user-facing name is `type` everywhere.

### Task 1: Task type field with legacy epic tag

Size: 6 (files 19; +2 new type, field, flags and JSON key; +1 more than ten files read)

**Goal.** Everything in `## Contract` holds and is tested. Non-goals: an `ls` table column, a
`--type` on `edit`, a `type` in the `plan --json` head, the release itself, changing the skill
evals (`skills/yman/evals/cases/plan-epic/setup.sh` still uses `-t epic`, which keeps working).

**Files.**
- `src/task.rs`: `TaskType`, `Meta.kind`, `Meta::new` sets `kind: None`, the three methods,
  `write_meta(&mut self)`.
- `src/yml.rs`: render and parse `type`; unit tests.
- `src/merge.rs`: the `kind` rule; `meta()` test helper gets `kind: None`; tests.
- `src/plan.rs`: `is_epic` via `task_type`; module doc (`:1-5`); tests.
- `src/cli.rs`: `TypeArg` value enum and the three flags; `"kind"` in the `SetArgs` group.
- `src/commands/add.rs`, `src/commands/set.rs`, `src/commands/ls.rs`: the flags.
- `src/commands/mod.rs`: `task_json` gains `type`.
- `src/commands/show.rs`: header line (`:57-67`).
- Callers of `write_meta` that need a `mut` binding (compile errors will name them; likely
  `src/commands/attach.rs:115`).
- `tests/cli.rs`: new scenarios, and the assertions the new outputs change.
- `docs/storage.md`, `docs/commands.md`, `docs/errors.md`, `docs/agents.md`, `README.md`,
  `skills/yman/SKILL.md`, `CHANGELOG.md` (`[Unreleased]`).

Reuse: `tags::fold` (`src/tags.rs`) for the legacy test; `opt_scalar_value` in `src/yml.rs` for
the parse; `pick` in `src/merge.rs`; `scalar` in `src/yml.rs` for the render; `SchemeArg` in
`src/cli.rs:92-108` as the enum pattern; the `Change` struct in `src/commands/set.rs:13-16`.

**Interfaces** (new, in `src/task.rs`):

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TaskType { Bug, Feature, Chore, Epic }
impl TaskType {
    pub const ALL: [TaskType; 4];               // Bug, Feature, Chore, Epic
    pub fn as_str(self) -> &'static str;        // "bug" ...
    pub fn parse(s: &str) -> Option<TaskType>;  // trimmed, lowercased
}
// Meta: `pub kind: Option<TaskType>`, declared after `related`, before `unknown`.
impl Meta {
    pub fn task_type(&self) -> TaskType;        // Contract 3
    pub fn set_type(&mut self, t: TaskType);    // if kind is None, drop tags folding to "epic"; kind = Some(t)
    pub fn settle_type(&mut self);              // if kind is None: self.set_type(self.task_type())
}
pub fn write_meta(&mut self) -> Result<()>;     // settle_type, then yml::render
```

Note on `set_type`: dropping the `epic` tags is right only when the key was absent; with the key
present the tags are untouched. `settle_type` on a task with no key and no `epic` tag only sets
`Some(Feature)`.

In `src/cli.rs`: `pub enum TypeArg { Bug, Feature, Chore, Epic }` with
`#[value(rename_all = "lower")]` and `impl From<TypeArg> for TaskType`. Fields:
`AddArgs.kind: Option<TypeArg>` and `SetArgs.kind: Option<TypeArg>` with
`#[arg(long = "type", value_name = "TYPE")]`; `LsArgs.types: Vec<TypeArg>` with
`#[arg(long = "type", value_name = "TYPE", action = ArgAction::Append)]`. Do not give clap a
default value: `add` must see `None` to apply the legacy rule. Help strings: add "Task type
(default: feature)", set "New task type", ls "Only tasks of any of these types (repeatable)".

**Steps.**
1. `src/task.rs`: add the enum, the field, `Meta::new` with `kind: None`, the methods, and change
   `write_meta` to `&mut self` calling `settle_type` first. Unit tests next to the existing ones:
   read rule (key wins over tag; `Epic` tag folds; `epics` tag does not; absent gives feature);
   `set_type` drops the tag only when the key was absent; `settle_type` on a legacy epic gives
   `Some(Epic)` and no `epic` tag. Proof: `cargo test --lib task`.
2. `src/yml.rs`: in `render`, after `seq(... "related" ...)` (`:63`), `if let Some(k) = meta.kind`
   write `scalar(out, "type", k.as_str())`. In `parse`, a `"type"` arm next to `"related"`
   (`:329`): `opt_scalar_value`, blank or null gives `None`, else `TaskType::parse` or
   `bail!("unknown type \"{v}\"; allowed: bug, feature, chore, epic")` (build the list from
   `TaskType::ALL`). Add `kind` to the `Meta` literal (`:353`). Tests: `type: epic` round-trips
   (`parse(render(m)) == m`) and renders after `related` and before an unknown key; `type: Epic`
   reads as `Epic`; `type: null` reads as `None`; `type: story` fails with the exact text; a file
   without the key renders without it. Proof: `cargo test --lib yml`.
3. `src/merge.rs`: `kind` per Contract 10. Tests: one side `None` to `Some(Feature)`, the other
   `Some(Epic)` merges to `Epic` both ways round; `Some(Bug)` against `Some(Chore)` from base
   `Some(Feature)` is `None` (conflict); all `None` stays `None`; legacy base `[epic]`, one side
   migrated (`Some(Epic)`, tags `[]`), other side untagged by an old yman (`None`, tags `[]`)
   merges to `Some(Feature)` with tags `[]`. Proof: `cargo test --lib merge`.
4. `src/plan.rs`: `is_epic` returns `t.meta.task_type() == TaskType::Epic`; rewrite the module
   doc and the `epic_is_a_case_folded_tag` test to cover the field, the legacy tag, and the key
   overriding the tag (`kind: Some(Feature)` with tag `epic` is not an epic). Proof:
   `cargo test --lib plan`.
5. `src/cli.rs`, `src/commands/add.rs`, `set.rs`, `ls.rs`: flags per Contract 6. `add`: carry
   `kind: Option<TaskType>` in `Spec` and assign `meta.kind` directly in `create` (`:114`), not via
   `set_type`. `set`: right after the status block (`:51`), compare `a.kind` with
   `t.meta.task_type()`; on a difference push the `Change` and call `t.meta.set_type`. `ls`: a
   `keep_type` predicate (empty list keeps all). Proof: `cargo build`.
6. `src/commands/mod.rs`: `.str("type", t.meta.task_type().as_str())` after `title` in
   `task_json`. `src/commands/show.rs`: header per Contract 8. Fix every `write_meta` caller the
   compiler flags. Proof: `cargo clippy --all-targets -- -D warnings`.
7. `tests/cli.rs` (use the `Fx` fixture, `tests/common/mod.rs`): new scenarios —
   (a) `add --type bug`, `ls --json` shows `"type":"bug"`, `m.yml` holds `type: bug` after
   `related`; plain `add` stores `type: feature`; (b) `add -t epic` stores `type: epic` and no
   `epic` tag; (c) legacy: write an `m.yml` by hand with tag `epic` and no key, commit it with
   `yman git`, then `ls --json` gives `"type":"epic","tags":["epic"]`, `plan`/close/`rm` treat it
   as an epic, and one `comment` on it leaves `type: epic` and no tag in `m.yml`;
   (d) `set --type epic` prints `<id>: type feature -> epic`, the commit subject carries
   `type=feature->epic`, and a repeat prints `no changes`; (e) `ls --type bug --type chore` keeps
   both types and nothing else, `ls --type epic` finds the legacy epic; (f) `add --type story`
   and `ls --type story` exit 2 with the two pinned stderr lines; (g) `m.yml` with `type: story`
   shows as a broken `ls` row carrying the pinned text; (h) a sync where one clone runs
   `set --type bug` and the other only comments merges clean to `bug` (merge driver).
   Update existing assertions the new outputs change: `show` header at `tests/cli.rs:203`, the
   JSON prefixes at `:7242` and `:8939-8945` (steps gain `"type"`), and the `(&["tags"], "epic")`
   reader at `:2365` (`add -t epic` no longer leaves the tag; assert another reader-visible value
   or add a second tag in the fixture at `:2303`). Keep the `-t epic` fixtures elsewhere: they now
   exercise the migration path. Proof: `cargo test --test cli`.
8. Docs, same commit. `docs/storage.md`: `type` in the `### m.yml` example (after `related`) and a
   bullet with Contract 2-5 and 11; rewrite the epic bullet (`:354-357`) to "an epic
   (`type: epic`, or legacy tag)"; a sentence on `type` under `### Merging m.yml` (`:431`).
   `docs/commands.md`: `ls` gets `--type` (filters paragraph, `:163-173`) and the JSON key lists
   (`:184-186`, `:236-237`); `show` header; `add` and `set` get `--type` and the migration note;
   epic wording at `:265`, `:594-600`, `:660-665`. `docs/errors.md`: rows `:230` and `:248` say
   "an epic"; a row for `unknown type "<v>"; allowed: bug, feature, chore, epic` next to
   `bad status` (`:103`); the usage-error lines. `docs/agents.md`: the flag lists (`:38-40`) gain
   `--type`; `## Plans` (`:46-53`) uses `add --type epic`. `README.md` (`:298-302`, `:339-340`,
   `:429-433`) and `skills/yman/SKILL.md` (`:63`, `:166`, `:196-197`): `--type epic` instead of
   the tag, one sentence that the tag still reads as an epic. `CHANGELOG.md` `[Unreleased]`:
   Added (`type`, flags, JSON key) and a Changed line with the old-binary effect of Contract 5.
   Proof: `sh scripts/book.sh`.

**Tests and gates.**
- `cargo test --lib task::`, `cargo test --lib yml::`, `cargo test --lib merge::`,
  `cargo test --lib plan::` (one filter per run), then `cargo test --test cli type` and
  `cargo test --test cli epic`.
- Repo gate, in the `verify` skill order: `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings`, `cargo test`, `sh scripts/spike-symref.sh`,
  `sh scripts/book.sh`.

## Risks

- `write_meta` migrating means commands that only touch `related` (`rm` cleanup, sync renumber,
  `tags`) now also add `type:` lines; expected, and why the merge rule compares read values.
- A merge can yield `type: epic` while an old-yman side re-added the tag `epic`; harmless (the
  key wins) and left as is.
- clap's exact usage-error tail (tips, blank lines) can differ between clap versions; tests
  assert only the two pinned lines.
- Rejected: writing both the key and the tag for one release (Contract 5 gives the reasons).
  Rejected: placing `type` after `status` in `m.yml`, which old and new binaries would move back
  and forth on every alternate write.
- Task 114 also touches `task_json`; whichever lands second rebases the key order, `type` staying
  after `title`.

## Open questions

- Should a future release add types beyond four? Assumed no; adding one later makes older yman
  report such tasks broken (safe, never overwritten), so it would need its own release note.
- Should `plan --json`'s head carry `type`? Assumed not now (non-goal); the head is always the
  caller's chosen id and the steps carry it.
