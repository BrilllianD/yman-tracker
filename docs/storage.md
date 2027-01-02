# Storage contract

Normative, as-built. Describes where `yman` keeps data and what shape it is in.
Companion documents: [commands.md](commands.md), [errors.md](errors.md).

## 1. Names and paths

| Term | Meaning | Source |
|---|---|---|
| `ROOT` | main repo toplevel | `git rev-parse --path-format=absolute --show-toplevel --git-common-dir --git-dir`, first line; from a linked worktree (`--git-dir` differs from `--git-common-dir`) the parent of an `.yman` toplevel that is ours, else the first record of `git worktree list --porcelain -z` (the main worktree), except that the current toplevel stays `ROOT` when the main repository is bare or when only the current worktree holds our `.yman` |
| `COMMON` | main repo common git dir, absolute | the same call, second line |
| `YDIR` | `ROOT/.yman` | |
| `WT_GITDIR` | private git dir of the `.yman` worktree | read from `YDIR/.git` |
| `LOCAL` | `refs/yman/local` — task history head | |
| `REMOTE` | `refs/yman/remote` — remote-tracking ref | |
| `REMOTE_REF` | `refs/tasks/main` — the ref name on origin | |

Two git runners exist, both over the same object store and refs
(`src/repo.rs`):

- **in main** — `git -C ROOT …`: refs, fetch, push, config, worktree management.
- **in wt** — `git -C YDIR …`: anything touching task files — add, mv, rm,
  commit, merge, status, diff, log.

yman reads the paths git prints as UTF-8. A repository whose path (toplevel,
common dir or git dir) is not UTF-8 is refused by every command that discovers
the repository, with `repository path is not valid UTF-8: <path>`, exit 1; the
path shown has U+FFFD for the bytes that are not UTF-8. A task folder under
`.yman` whose name is not UTF-8 is listed by `ls` as broken, under that lossy
name, which does not exist on disk.

### `WT_GITDIR` is read, never constructed

Git derives a linked worktree's private directory name from the basename and
sanitizes it, so `.yman` becomes `COMMON/worktrees/-yman` — with a leading
hyphen, not the literal name. `repo::read_gitdir_file` follows the `gitdir:`
line in `YDIR/.git` to the real path; `our_worktree_gitdir` is the single test
for "this `.yman` is our worktree" (discovery, `ydir_state`, `init`): the path
must live under `COMMON/worktrees/` and contain a `gitdir` file. Building the
path from the directory name breaks every command with `.yman is not
initialized`.

## 2. The ref namespace

Task commits live on `LOCAL`, outside `refs/heads/`. `.yman` is a linked
worktree whose HEAD is the *symbolic ref* `refs/yman/local`, created as:

```sh
git worktree add --detach .yman refs/yman/local
git -C .yman symbolic-ref HEAD refs/yman/local
```

`scripts/spike-symref.sh` exercises the properties this depends on, and is
re-runnable:

1. `git commit` inside the worktree moves `refs/yman/local`, and HEAD stays
   symbolic. No `update-ref` fixup is needed. Enforced: the script fails when
   the ref did not advance, when it disagrees with the worktree's HEAD, and
   when HEAD is no longer the symbolic ref `refs/yman/local`.
2. `git branch -a` never mentions the ref. Enforced.
3. `git merge --ff-only` works against a ref built with `commit-tree`.
   Enforced.
4. The main worktree's `git status` stays clean. Enforced.

The consequence for everything else: `git status`, `git log`, `git diff`, branch
pickers and CI never see task history, while `git log --all`, `git show-ref` and
`git worktree list` do.

Only one `.yman` per clone is supported. The worktree is added with
`--detach`, and git only guards branches against a second checkout, so `init`
does not rely on git refusing: before creating `.yman` it reads
`git worktree list --porcelain`, and when any worktree is on
`branch refs/yman/local` it stops with `refs/yman/local is already checked out
in another worktree of this repo; …`. That is the case when some worktree
other than ours holds the ref.

Discovery runs one `rev-parse`. In the main worktree its `--show-toplevel`
is `ROOT`. In a linked worktree of the project, whose `--git-dir` differs from
`--git-common-dir`, `ROOT` is the main worktree: first the parent of the
toplevel when that is an `.yman` accepted by `our_worktree_gitdir`, read off
disk at no process cost, otherwise the first record of `git worktree list
--porcelain -z` (one more process). Commands there use the main clone's
`.yman`, and `init` takes the repair path rather than nesting a second
worktree. Two exceptions keep the current toplevel as `ROOT`: the main
repository is bare (it has no toplevel), or only the current worktree holds
our `.yman` (a tracker v0.9.0 created there) while the main checkout has none.

### Refs are read from disk, with `git` as the fallback

Resolving a ref is a file read, and `yman` does it as one (`src/refs.rs`):
`COMMON/<ref>` first, then a scan of `COMMON/packed-refs`, chasing a `ref:`
line up to five hops. `WT_GITDIR/HEAD` is read the same way for the symbolic
HEAD check. Both files are replaced by rename, so a concurrent update is read
as either the old value or the new one, never a torn one, and a loose ref takes
precedence over the packed copy exactly as it does for git.

Anything the reader does not recognise — the `reftable` backend (git 2.45+,
detected as `COMMON/reftable/`), an unreadable file, a value that is not a full
hex object id — is not a failure: the caller falls back to `git rev-parse` or
`git symbolic-ref`, which is always authoritative. An unfamiliar repository is
therefore slower, never wrong. `init`, `status` and the merge and push
bookkeeping of `sync` keep asking git directly (`Git::rev_parse`), because they
read refs that git itself has just moved. Everything else reads through
`Context::resolve_ref`: `push`, which resolves `LOCAL` once and pushes that
commit by sha, the fetch's check for a stale `REMOTE`, autosync, `refresh`, the
walk for ids already taken, and `main`'s before-and-after look at `LOCAL` that
decides whether a failed command still committed. A rename-replaced file is
read as old or new, never torn, so reading it straight after git moved it is
safe.

The visible consequence is the process count: `yman ls` and `yman show` in an
up-to-date repository spawn one `git`, the `rev-parse` above. A repository
holding unpushed commits spawns a second for the ancestry question, which no
file answers. `tests/cli.rs` pins both numbers.

## 3. Repository configuration

`yman init` writes exactly these, all idempotently:

| Location | Value | Purpose |
|---|---|---|
| `COMMON/info/exclude` | `.yman/` | keeps the code worktree's `git status` clean |
| `remote.origin.fetch` (appended) | `+refs/tasks/main:refs/yman/remote` | a plain `git fetch` carries task commits; only added when `origin` exists |
| `yman.refresh` | `lazy` \| `manual` | any other value acts as `manual`, with a warning; see [commands.md §5](commands.md#5-refresh) |
| `yman.autosync` | `off` \| `push` | only when `--autosync` is given; unset means `off`, any other value acts as `off` with a warning; see [commands.md §1](commands.md#1-what-runs-before-a-command-body) |
| `yman.author` | prefix string | only meaningful for the `author` id scheme |
| `merge.ymanmeta.name` | `yman m.yml field-wise merge` | shown by git when the driver runs |
| `merge.ymanmeta.driver` | `'<yman>' merge-driver %O %A %B` — the binary's path single-quoted for `sh`, a `'` in it written `'\''` | `yman status` warns when it is unset or its program does not exist (a package upgrade moved the binary); `yman init` rewrites it; see [Merging `m.yml`](#merging-myml) |
| `.yman/.gitattributes` | `**/d.md merge=union`, `**/m.yml merge=ymanmeta`, `**/decisions.md merge=union` | committed, so every clone inherits it; a tracker created before the last line existed gets it from its first `yman decide` |

`remote.origin.push` is **never** set: that would hijack the user's plain
`git push`. Publishing is always an explicit refspec,
`<sha>:refs/tasks/main` with `<sha>` the commit `refs/yman/local` held when
the push began, pushed with `--porcelain` so that a push
origin rejected because the ref moved (retried) is told apart from one it
refused (not retried) by git's per-ref line rather than by its stderr — see
[commands.md](commands.md#6-sync) step 8.

Every `git` that `yman` runs for itself gets `--noglob-pathspecs` and these
`-c` overrides on its command line, and has `LC_ALL=C` set and
`GIT_LITERAL_PATHSPECS`, `GIT_GLOB_PATHSPECS` and `GIT_ICASE_PATHSPECS`
removed from its environment (`src/git.rs`), so the user's configuration
cannot change what it parses or does:

- `core.quotePath=false`: non-ASCII paths come back unescaped.
- `color.ui`, `color.diff`, `color.status`, `color.branch`, `color.advice`,
  `color.push`, `color.remote` and `color.transport`, all `never`: no ANSI
  escapes in anything yman parses or prints.
- `log.decorate=no` and `log.showSignature=false`: `yman log` stdout carries no
  ref names or gpg lines.
- `status.showUntrackedFiles=normal`: a hand-made folder in `YDIR` counts as a
  change.
- `merge.ff=true`, `merge.verifySignatures=false` and `merge.log=false`: a
  diverged sync merges, whatever the user prefers for their own merges, and the
  merge message stays as git writes it by default. Signing yman's own commits
  stays with the user's `commit.gpgSign`.

`LC_ALL=C` is there because several decisions read git's own English messages
— `couldn't find remote ref` for an origin with no tasks yet, `nothing to
commit` and its two variants for a change that is already in the tree — and a localized git would
turn each of them into a failure. Paths are matched literally, so an
attachment named `[ab].png` is that one file, and `log <id>` marks its two
pathspecs `:(glob)` explicitly. `merge.conflictStyle` is left to the user, and
its diff3 base marker is recognised. Hooks that git fires from yman's own calls inherit what the
calls carry: literal pathspecs (`GIT_NOGLOB_PATHSPECS`) and the pins above
(`GIT_CONFIG_PARAMETERS`). The one exception to all of this is
`yman git`, a raw passthrough that keeps the user's locale, flags, config and
environment.

`Git::without_hooks` adds `-c core.hooksPath=/dev/null`, plus
`-c hook.<name>.enabled=false` for every hook defined in configuration (git
2.54+; those do not look in `core.hooksPath`). The runner in wt is built that
way, so the user's `post-commit`, `post-merge`, `post-checkout` and
`post-rewrite` never run with `YDIR` as their working directory (`--no-verify`
only covers the pre-hooks). `/dev/null` rather than an empty directory under
`WT_GITDIR` because no hook file exists below a device file, it needs no setup,
and it works before `WT_GITDIR` exists. The runner in main keeps the user's
hooks, but every main-repo call that moves a ref or creates the worktree goes
through `without_hooks` as well: `fetch` and `push` and the `update-ref` that
follows each (`src/transport.rs`), the `update-ref`s of `refs/yman/local` in
`init`, and the single `git worktree add` that creates `YDIR`. Those refs and
that checkout are yman's, so a `reference-transaction` or `post-checkout` hook
of the user's is not for them. The hooks `yman hooks install` writes run from
the user's own `git pull` and `git checkout`, never from a call yman makes.

When the repository has no `origin` and `--remote <url>` is given, `init`
creates the remote — `fetch` and `push` address `origin` by name, so reporting
the URL without creating it would lead nowhere.

## 4. Directory layout

```
ROOT/
  .git/
    config                      # + fetch refspec, yman.refresh, yman.autosync,
                                #   yman.author, merge.ymanmeta.*
    info/exclude                # + ".yman/"
    refs/yman/{local,remote}    # remote only once fetched; absent when local-only
    worktrees/-yman/            # git-managed: HEAD, index, MERGE_HEAD; plus yman.lock
                                #   (the per-clone write lock, never removed) and, while a
                                #   sync merge is stopped, YMAN_MARKED
    hooks/{post-merge,post-checkout}   # optional, `yman hooks install`;
                                #   core.hooksPath instead when set
  .yman/
    .git                        # file: "gitdir: <COMMON>/worktrees/-yman"
    .gitignore                  # *.swp  *~  .#*  *.orig
    .gitattributes              # **/d.md merge=union, **/m.yml merge=ymanmeta,
                                #   **/decisions.md merge=union
    config.toml
    state.md                    # only once `yman state set` wrote it
    2.14.fix-login/
      t.md
      m.yml
      d.md                      # only once commented
      decisions.md              # only once a decision was recorded
      f/                        # only once something is attached
        screenshot.png
    done/                       # version 2: one directory per terminal status, made
      5.9.old-thing/            #   when a task is first closed to it (§5)
    cancelled/
```

## 5. Task folder names

Grammar, anchored: `^([0-9])\.([^./\\]+)\.(.+)$` → `priority: u8`, `id: String`,
`slug: String`. Parsed by hand in `task::FolderName::parse`; there is no `regex`
dependency.

- Priority `0`–`9`, `0` highest, so a plain `ls .yman/` sorts urgent work first.
  Only the priority sorts numerically: the listing is lexical, so within one
  priority `5.10.x` comes before `5.2.x`. `yman ls` orders ids properly
  (commands.md §3); zero-padding them here would change the id contract.
- `id` never contains `.`. `FolderName::parse` splits at the *first* dot after
  the priority and only rejects `/` and `\` outright, so a dotted id would be
  silently mis-read rather than refused — `5.v.i-1.slug` parses as id `v` with
  slug `i-1.slug`. `seq` and `random` cannot produce one, and the `author`
  prefix is validated before an id is minted (§8).
- **The folder name is the source of truth** for priority and id. `m.yml` does
  not repeat them, and changing either is a `git mv` so history follows.
- Entries in `.yman/` that are not directories, or whose names do not match, are
  ignored entirely (`config.toml`, `state.md`, `.git`, dotfiles) — except that
  other directories are searched for task folders, because closed tasks live
  in them (below).
- A directory that matches but fails to load is a **broken task**: `ls` prints it
  with a `!` marker and the parse error; commands that target it fail.
- Two folders with the same id is an error — `duplicate task id …` — and can
  only result from a badly resolved merge. The message names paths relative to
  `.yman`, not folder names, because the two copies can differ only in which
  status directory they sit in.

### Closed tasks live one level down

A task in a terminal status (§7) is stored at
`.yman/{status}/{priority}.{id}.{slug}/` instead of at the top level. Only
`version = 2` does this; a version 1 repository keeps every task flat.

- **`m.yml` is the source of truth, not the path.** A task physically under
  `done/` whose `m.yml` says `todo` is listed as `todo`, and the next `set`
  moves it where it belongs. This is what keeps a config change from bricking
  a repository, the same promise §6 makes about unknown status values.
- A *usual* directory is one top-level directory whose name is a legal status
  name. It is found by *grammar*, not by consulting `statuses.terminal`: a task
  archived under a status later removed from the list must still be found.
  Every task folder directly in it is a task, and yman only ever archives into
  usual directories.
- Any other directory is *outside*, nested ones included. yman 0.16.0 archived
  a task closed under a status such as `a/b` or `won't fix` there, so task
  folders in outside directories are found too, and the next `set`, or a verb
  built on it such as `move` or `prio`, moves one where it belongs. No folder
  is moved just for being found, and
  `m.yml` is never rewritten because of where it was. A task folder in an
  outside directory counts as a task when it contains `m.yml`, with two
  exceptions:
  - if any part of the directory's path starts with `.`, its `m.yml` must also
    parse and hold a status equal to that path (so an editor's `.trash/` does
    not bring tasks back);
  - if its id is also at the top level or in a usual directory, it is
    *shadowed*: not a task, but named in a warning by `ls` and `status` when
    its status equals its directory path.
- `.git`, symlinks and everything below a task folder are never entered, and an
  outside directory that cannot be read is skipped.

### `slugify(title, max_bytes)`

1. Unicode lowercase.
2. Alphanumerics (`char::is_alphanumeric`) survive, and so does a combining
   mark (U+0300-U+036F and the other combining blocks) that directly follows a
   kept character, so `e` plus U+0301 stays one accented letter; every other
   character becomes a separator.
3. Separator runs collapse to one `-`; leading and trailing `-` are trimmed.
4. Truncate to `max_bytes` **at a char boundary**, then trim a trailing `-`
   again.
5. An empty result becomes `task`.

Non-ASCII survives: `"Первая задача"` → `первая-задача`.

### Case-insensitive and normalizing filesystems

Only Linux is tested. The guards in the code are for terminal statuses (two
that differ only in ASCII case are rejected, §7, because they would be one
directory) and attachment names (below). Everything else below is known to
behave differently off Linux and is not checked:

- **Case-insensitive filesystems** (the macOS and Windows defaults). Slugs
  cannot collide, because `slugify` lowercases. Attachment names and `author`
  prefixes are not lowercased, though. `attach` compares names ignoring case,
  so it never creates `A.png` beside `a.png`, and `attach --force a.png` over
  an existing `A.png` replaces the file, the entry and the index path (the old
  spelling is dropped from the index first, so a case-only change reaches every clone). A hand edit can
  still bring two such entries together; a merge cannot, since the `m.yml`
  driver treats them as one entry and conflicts (see
  [Merging `m.yml`](#merging-myml)). The files themselves still merge side by
  side under `f/`, so after resolving the conflict the dropped spelling's file
  is left unlisted until removed. Two prefixes that differ only in case (`IV` and `iv`) mint
  ids that name distinct folders on Linux and can fold into one elsewhere.
- **Unicode normalization.** HFS+ stores names in NFD; APFS, the macOS default
  since 2017, keeps whatever form it is given. A Cyrillic slug minted on Linux
  (NFC) and `git mv`'d on an HFS+ volume can come back as a different byte
  sequence unless `core.precomposeunicode` is set, which git on macOS enables
  by default in new repositories.
- **Windows names.** A terminal status called `con`, `nul`, `aux` or another
  reserved device name passes validation but cannot be a directory there, and
  so can an attachment of that name. Otherwise `attach` refuses what Windows
  cannot hold: `:`, `*`, `?`, `"`, `<`, `>`, `|`, control characters
  (including the bidi and invisible marks a title may not carry) and a trailing
  `.` or space.

## 6. File formats

### `t.md`

```markdown
# Fix login

Free-form body. May be empty.
```

The title is the first non-blank line, which after trimming must be `#`,
whitespace, then a non-empty title (so `   # Title` is accepted). Blank lines
before it are skipped; anything else non-blank is a parse error
(`t.md must start with "# Title"`). A leading UTF-8 BOM is skipped, here and
in `m.yml`. The body is everything after the title line with one leading
blank line (`\n` or `\r\n`) stripped. `add --sections` opens a heading by the
same rule. On write, leading and trailing line breaks (`\n` or `\r\n`)
of the body are dropped and exactly one `\n` ends the file; otherwise the body
is kept as is — `#`, `---` and code fences inside it are preserved.

### `m.yml`

```yaml
status: done
tags:
- auth
- bug
assignee: Ivan
created: 2026-09-16T10:00:00Z
updated: 2026-09-16T10:12:30Z
attachments:
- path: f/screenshot.png
  name: screenshot.png
  added: 2026-09-16T10:05:00Z
  by: Ivan
links:
- https://example.com/issues/12
related:
- '5'
type: epic
closed: 2026-09-16T10:12:30Z
```

- Every field but `status`, `created` and `updated` defaults to empty.
- `related` holds task ids and is one-way: relating 14 to 15 says nothing about
  15. An id this clone does not have is kept. `rm` drops the removed id from
  every list, and a sync renumber rewrites it (commands.md). Two readers give
  it more meaning. An epic (`type: epic`, or a legacy tag `epic`, compared
  case-folded, on a task without `type`) is a container:
  it never counts as something a step waits on, and closing it with open tasks
  relating to it warns. A task in the status `blocked` waits on the open,
  non-epic tasks it relates to (§7, "Status roles").
- `type` is one of `bug`, `feature`, `chore`, `epic` (lowercase, in that
  order everywhere), a plain scalar. It sits after `related` and before
  `closed`: an older yman reads it as an unknown key and re-emits it right
  after `related`, so a file rewritten by old and new binaries in turn stays
  stable. The read rule is one function: the key if present (trimmed and
  case-folded, so `Epic` reads as `epic`; bare, `null` and blank mean absent);
  else `epic` when a tag folds to `epic` (legacy); else `feature`. With the
  key present the tag `epic` is an ordinary tag. Any other value makes the
  task broken, `unknown type "<v>"; allowed: bug, feature, chore, epic`, so a
  newer type is never overwritten. Every write of `m.yml` by a command first
  settles the type: a task without the key gets the value the read rule gives,
  and when that came from the legacy tag the `epic` tags are dropped (the
  marker moves into the key; never both). Reads never write, and the merge
  driver does not migrate. No config or storage version bump: a yman
  `<= 0.10.0` keeps `type` verbatim but does not see a migrated task as an
  epic (its `plan` shows the epic under `waits on`, closing it prints
  `no longer waits` notes instead of the open-steps warning, `rm` prints
  freeing notes, `ls -t epic` no longer finds it); upgrade every clone.
- The format has no extension point below the top level. A new attachment
  field, or a relation richer than "relates to" (typed or two-way), needs a new
  top-level key: an older binary keeps an unknown top-level key (below) but
  drops an unknown key inside an `attachments` item, and reads a `related`
  entry as a plain id.
- `closed` is when the task last entered a terminal status; the source of
  `closed_at` in `ls --json` and `show --json`. It is written only when set, so
  an open task's `m.yml`, and that of a task closed before this key existed,
  is unchanged. Every move into a terminal status through `set`, `done`,
  `cancel` or `move` stamps it with that command's time, even from another
  terminal status; a move to a non-terminal status clears it; a `set` that
  leaves the status alone keeps it; `add --status=<terminal>` stamps the
  creation time. It is read as an RFC 3339 timestamp (empty and `null` mean
  unset; anything else makes the folder broken, as for `created`). A value on
  a task whose status is not terminal is ignored and the next `set` drops it.
  For a terminal task without the key, `closed_at` is the latest author time of
  a commit on `refs/yman/local` whose subject is `task(<id>): set` with a token
  `status=<old>-><new>`, `<new>` terminal, discarded when earlier than
  `created` and capped at `updated`; failing that, `updated`. One `git log`
  covers every such task in a command, so `ls --json` and `show` pay for it
  only when they print one. Keys sit in the order `status, tags, assignee,
  created, updated, attachments, links, related, type, closed`, then unknown keys.
- Timestamps are RFC 3339, UTC, **second precision** (`task::now()` zeroes the
  nanoseconds), serialized with a `Z` suffix.
- `attachments[].path` is always `f/<name>`. The reader enforces it: `path`
  is derived from `name` and whatever a hand edit wrote there is ignored, so
  `name` is an attachment's identity and the next write corrects the file. A
  `name` that is not a single plain file name (empty, `.`, `..`, or containing
  `/` or `\`) is kept as read, but `show` reports it missing and `detach`
  refuses it, so nothing outside `f/` is ever touched.
- `tags` entries written by yman are trimmed, lowercased and free of
  whitespace, commas and control characters (see
  [commands.md §4](commands.md#add)). The reader enforces none of that: a
  hand-written `tags: [UI]` loads as it stands, and `ls -t` and `yman tags`
  fold case so it still matches and still counts.
- Unknown top-level keys survive a rewrite. The reader keeps the lines a key
  owns verbatim and the writer replays them after `related`, so a field a newer
  yman writes — or one added by hand — is not destroyed by an older binary.
  That includes `closed`: an older yman keeps it in place and never updates it,
  so after its reopen a stale value stays (ignored while the task is open), and
  after its reopen and re-close the earlier close time is still reported.
  They are preserved, not interpreted: nothing reads them and none of them
  appear in `--json` output. Comments, and unknown keys *inside* an
  `attachments` item, are still dropped. Trailing empty lines after an
  unknown block are dropped too, except under a keep header (`|+`, `>+`),
  where the empty lines directly after the value are part of it and kept, up
  to the first column-0 comment line.
  An indented `#` line inside the block is content and kept.
- `m.yml` is read and written by hand in `src/yml.rs`; there is no YAML
  crate. The writer emits exactly the shape above: block sequences at column
  zero, `[]` for an empty list, `null` for an absent `assignee`, and a scalar
  plain unless that would not read back as the same string. It is
  single-quoted when empty, when it would read back as a number, a boolean or
  null, when it has leading or trailing whitespace (any Unicode whitespace,
  such as U+00A0, since the reader trims all of it), starts with `---` or
  `...`, starts with a YAML indicator (`#,[]{}&*!|>'"%@` and the backtick, or
  `-`, `?`, `:` followed by a space or nothing), or contains `: `, ` #` or a
  trailing `:`. It is double-quoted when it holds an unprintable character. A
  value containing newlines becomes a literal block (`|-`, `|`, `|+`), or a
  double-quoted scalar when a line ends in a space or tab, or holds nothing
  but whitespace (U+00A0 included), which a block would lose or read back
  empty. The preserved unknown blocks follow, which is why a hand-edited file
  that interleaved one comes back with it moved to the end.
- The reader is deliberately wider than the writer, because people edit this
  file and resolve merge conflicts in it: comments (after a quoted scalar
  too, `status: 'todo'  # x`), flow sequences (`tags: [a, b]`), single- and
  double-quoted scalars with the full libyaml escape set (`\a \b \v \f \N
  \_ \L \P` included), folded blocks (`>-`) and sequences indented under
  their key are all accepted. A flow sequence may be followed by a comment
  (`tags: [a, b]  # note`), and folded blocks fold as YAML does: a single
  line break becomes a space, a blank line becomes one newline, and lines
  indented further keep their breaks. One difference from libyaml: a
  whitespace-only line is read as a blank line even when it has more spaces
  than the block indent (libyaml keeps it as more-indented content). An
  explicit block indentation indicator larger than the text's indentation
  (`|3` over two spaces) is a parse error. A key repeated at the top level
  or inside an `attachments` item keeps its **last** occurrence,
  which is the half of a conflict a person usually means to keep. An
  `assignee` that is blank or `-` reads as absent, so a hand edit to `''` and
  the `-` an older `set -a -` stored both mean unassigned. A comment may follow
  `null` or an absent value; `null`, `~` or nothing is no value, so a list item
  is skipped and an attachment field is empty, while a quoted `'null'` or `''`
  is read as text.
- A flow sequence is split on every `,` before its items are unquoted, so a
  quoted item cannot contain a comma: `tags: ['a,b']` is rejected with
  `unterminated single-quoted string: 'a` (and `["a,b"]` with its
  double-quoted counterpart). A flow sequence with no closing `]`, or with
  anything but a comment after it, is rejected (`unterminated flow sequence:
  …`, `text after the closing bracket of a flow sequence: …`). The writer never produces flow form, so this
  only bites a hand edit; write such an item as a block sequence
  (`- 'a,b'`) instead.
- A `status` outside `config.statuses.list` is reported, never a hard error, so
  editing the config cannot brick existing tasks. An *empty* `status` — bare,
  `null`, or whitespace — is a different thing: it reads as a missing field, so
  the task is reported broken rather than loaded with no status at all.

### Merging `m.yml`

`.gitattributes` marks `**/m.yml` as `merge=ymanmeta`, and `yman init` points
that name at `yman merge-driver %O %A %B` in the clone's own config. The
attribute travels in the history; the `merge.ymanmeta.*` config does not, so
every clone registers it for itself. A clone that never did falls back to git's
text merge, which is what `m.yml` got before the driver existed — an
unregistered driver cannot corrupt a file.

A *stale* one is different. The registered path is `current_exe` at the time
of `init`, and an upgrade can remove it (a Homebrew Cellar, a Nix store,
`target/debug`). git then cannot run the driver, records the conflict, and
leaves ours in the file with no markers. `sync` prints git's own complaint and
lists the file as `(no conflict markers: binary, modify/delete, or the merge
driver failed)`, and `--continue` will not take it as resolved — see
[commands.md §6](commands.md#--continue-and---abort). Rerunning `yman init`
registers the current binary again.

Why it exists: the writer emits keys in one fixed order, so a status change on
one clone and a tag change on another land on *adjacent lines* and the text
merge conflicts. `updated` makes it worse — it changes on every edit on both
sides, so it is a permanently-differing line wedged between `created` and
`attachments`, dragging its neighbours into conflicts they do not deserve.

The driver merges field by field:

| Field | Rule |
|---|---|
| `updated` | the later of the two; never conflicts |
| `created` | the earlier of the two; never conflicts |
| `closed` | the side that moved wins; both moved differently, the later value, a set value beating an unset one; never conflicts |
| `type` | absent on all three sides stays absent; otherwise the read values (key or legacy tag) are compared: the side that moved wins, an incidental migration (`None` to `feature`) never conflicts with a real `set --type`, two different moves conflict |
| `status`, `assignee` | the side that moved wins; both moved differently is a conflict |
| `tags`, `links`, `related`, `attachments`, unknown blocks | merged entry by entry (below) |

A list is merged one entry at a time, so a tag added on each clone keeps both.
Each entry is the same three-way decision as a scalar, over "is it there, and
with what value": added on one side stays, removed on one side goes, and only an
entry *changed* differently on both sides conflicts. Entries are identified by
themselves for `tags`, `links` and `related`, by `name` ignoring case (the comparison `attach` uses) for `attachments`, and
by the top-level key for an unknown block — so two clones attaching different
files under one name, two clones attaching `A.png` and `a.png`, or writing the same unknown key with different text, do
conflict. A task that already holds both spellings in one list, which only a
hand edit or a yman older than case-folding `attach` could produce, keeps them
as two entries keyed by exact name; `detach` one of them to clean it up.

The result's **order** is the one thing the driver cannot take from either side.
Git hands `%A` and `%B` over the other way round on the other clone, so anything
derived from "ours first" would give the two clones two orderings of one set,
and they would conflict on that at the next sync. So: entries that were already
in the merge base keep the base's order, and everything new is appended sorted
by key. A merge can therefore reorder a task's tags relative to the order the
user typed them in — only on a merge, and only among newly added entries. A
duplicate entry in a hand-edited list collapses to its first occurrence.

The driver is all-or-nothing. One conflicting field abandons the whole
field-wise merge and hands the three files to `git merge-file`, so what the user
resolves by hand is byte for byte what they would have seen without the driver:
`<<<<<<<` markers in `m.yml`, `yman sync` exiting 3, `yman sync --continue`
after. The two sides are labelled `ours` and `theirs` rather than `HEAD` and
the ref name: the driver is handed three temporary files and never learns what
is being merged into what. The same happens when any of the three versions does not parse — a
half-resolved file, or the empty `%O` git passes when the two sides share no
ancestor.

### `d.md`

Append-only. One entry is exactly:

```markdown
## 2026-09-16T10:10:00Z — Ivan

comment text, possibly several lines

```

i.e. `## {rfc3339} — {author}`, blank line, text, blank line. The separator is
an em dash. The writer puts the author on one line (line breaks and other
control characters become single spaces), and a leading BOM is skipped when
the file is read.

A new entry starts only at a line of exactly that shape: `## `, a timestamp
with no whitespace in it, ` — `, an author. Any other line beginning with `## `
is prose and stays inside the entry it was written in, so quoting a markdown
heading in a comment does not inflate the comment count `ls` reports.
Unparsable chunks are kept as raw text, so a hand-edited or union-merged file
never makes `show` fail; they are not comments, and the count leaves them out.

Two things the writer does to keep that true:

- Body lines whose first non-blank character is `#` are indented by one space.
  Markdown still renders them as headings, and `show` strips the space back off,
  but a comment can no longer contain something that reads as an entry header.
- Before appending, it checks the file already ends with a blank line and
  supplies whatever is missing. Every entry we write ends in `\n\n`; a
  hand-edited tail may not, and a header glued onto the previous line would
  degrade that whole chunk to raw text.

`.gitattributes` marks `**/d.md` as `merge=union`, so concurrent comments merge
without a conflict. The pattern is `**`, not `*`, because a `*` does not cross a
`/` and a closed task's discussion is one level deeper.

A retitle or a close moves the folder, and a comment written on another clone
against the old name still lands in the new one: an existing `d.md` follows the
rename, and a first comment's new `d.md` follows the directory rename, which
sync asks git to apply rather than stop on. Attachments need one more step; see
[commands.md](commands.md#rejoining-a-moved-folder).

A comment or attachment added on one clone to a task the other clone removed
does not conflict either: git sees a delete and an unrelated add, and the
merge leaves a folder holding only the new files, with no `t.md` or `m.yml`.
The removal wins, the same rule `m.yml` follows ("removed on one side goes"),
and ids are never reused, so sync drops the folder with a note rather than
raising a conflict nobody could resolve into a loadable task — see
[commands.md](commands.md#dropping-a-removed-tasks-new-files).

### `decisions.md`

Append-only. One entry is exactly:

```markdown
## 2026-12-04T10:10:00Z — Ivan

phase: -
decision: keep merge=union for decisions.md
why: concurrent decisions on two clones must not conflict
evidence: measured: two clones appended at once, merge was clean
result: keep

```

The header is the [`d.md`](#dmd) header: `## {rfc3339} — {author}`, with the
same shape rule, the same one-line author and the same BOM skip. Then a blank
line, the five field lines in this order (`phase` is `-` when none was given),
and a blank line. Every value is one line.

A chunk (from a header to the next header, or text before the first header) is a decision when its timestamp
parses as RFC 3339 and it has exactly one non-empty value for each of `phase`,
`decision`, `why`, `evidence` and `result`. A field line is `key: value` with a
non-empty key without whitespace. `evidence` splits at its first `:` into a
class (`measured`, `inferred` or `guess`) and a non-empty trimmed text;
`result` is `keep`, `revert`, `open` or `done`. Unknown keys and blank lines
are ignored. Anything else, including any other non-blank line, makes the chunk
unreadable: it is skipped with a warning, never counted and never an error.

`.gitattributes` marks `**/decisions.md` as `merge=union`, so decisions
recorded concurrently on two clones merge without a conflict. The pattern is
`**` for the same reason as for `d.md`. Union merge can interleave lines of
two entries, which is why unreadable chunks are tolerated. On read the
decisions are sorted by timestamp, stable, so equal timestamps keep file order;
the file itself is never rewritten.

Like `d.md`, the file follows a rename of the task folder and loses to a
removal of the task; see
[commands.md](commands.md#rejoining-a-moved-folder) and
[commands.md](commands.md#dropping-a-removed-tasks-new-files).

### `state.md`

An optional free-form markdown file at the top of `.yman/`: a short summary
of the project's situation (in progress, next, blockers) that an agent
rewrites for the next session. `yman state set` replaces the whole file and
commits it as `yman: state`; history is `yman log`. It is ignored by task
discovery, since it matches neither the folder grammar nor the status-name
grammar. It travels with `sync` like any file, and two clones that rewrite it
concurrently meet in a plain text merge: exit 3, resolve the markers in the
file, then `yman sync --continue`.

## 7. `config.toml`

Committed inside `.yman/`, so a project agrees on it once.

```toml
version = 2

[ids]
scheme = "seq"        # "random" | "seq" | "author"
random_len = 4        # hex chars, random scheme only

[statuses]
list = ["todo", "doing", "done", "cancelled"]
default = "todo"
start = "doing"        # default: second entry in list
done = "done"         # default: last entry in list
cancel = "cancelled"       # no default; `yman cancel` needs it
terminal = ["done", "cancelled"]  # closed; archived under .yman/<status>/

[priorities]
default = 5           # 0..=9

[slug]
max_bytes = 200         # hard cap 240

[mirror]
poke_url = "https://ymc.example/api/mirror/poke/<poke_key>"  # the mirror's poke URL; sync POSTs it after a push
```

Validated on every load; each failure is reported as
`invalid .yman/config.toml: <why>`:

| Rule |
|---|
| `version` is `1` or `2` |
| `statuses.list.len() >= 2` |
| every `statuses.list` entry is non-blank, has no edge whitespace or control character, and appears once |
| `statuses.list` contains `statuses.default` |
| `statuses.start`, `.done`, `.cancel`, `.terminal` need `version = 2` |
| `statuses.start`, `.done`, `.cancel` are in `statuses.list` |
| every `statuses.terminal` entry is in `statuses.list` |
| every `statuses.terminal` entry is a usable directory name, and so is the done status when `statuses.terminal` is unset (`version = 2` only) |
| `statuses.terminal` has no repeat, and none differing only in ASCII case |
| `statuses.terminal` contains the done status, and the cancel status when set |
| `statuses.done` is named whenever `statuses.terminal` lists more than one status |
| `statuses.terminal` excludes `statuses.default` and the start status (`version = 2` only) |
| `priorities.default <= 9` |
| `slug.max_bytes` in `1..=240` |
| `ids.random_len` in `2..=16` |
| `mirror.poke_url`, when present, is a string |

`[priorities]`, `[slug]` and `[mirror]` may be omitted entirely.

`[mirror] poke_url` names the mirroring server's poke URL (`yman-tracker-server`,
`docs/git-mirror.md` §5). A `yman sync` that pushed at least one commit (never
`--no-push`) sends it one `POST` with no credential and no body; a failure
prints one `warning:` line and leaves the exit code alone. A build without the
`cloud` feature reads and ignores the key. Any other key under `[mirror]` warns
like any unknown key.

A key outside this file's schema is ignored and reported as
`warning: .yman/config.toml: unknown key <key> ignored`, so a typo such as
`strat` for `start` is visible instead of silently restoring the positional
default.

### Status roles

Three roles name the statuses the verbs move to, and one list says which
statuses count as closed:

| Key | Meaning | When unset |
|---|---|---|
| `statuses.start` | `yman start` | `list[1]` |
| `statuses.done` | `yman done` | `list.last()` |
| `statuses.cancel` | `yman cancel` | the command refuses |
| `statuses.terminal` | closed: hidden by `ls` | `[done status]` |

`blocked` is not a role. It is a fixed status name: `--waits-on` sets it and
`yman plan` reads it as waiting. A project without it in `statuses.list` does
not get `--waits-on`, which is refused before anything is written (see
`errors.md`).

Naming them is what stops a reordered `list` from silently changing what
`yman start` means. For the same reason `statuses.done` is required as soon as
`statuses.terminal` names more than one status: with one closed status the
`done ∈ terminal` rule pins it down, but with two, `list.last()` decides what
`yman done` means and can get it wrong without failing. Leaving them unset reproduces the positional behaviour
exactly, so an untouched file keeps working.

A terminal status doubles as a directory name (see §5), so it is restricted to
letters, digits, `_` and `-`, at most 64 bytes, and must not start with `-`.
That grammar also keeps a status from colliding with `config.toml`, `.git` or a
task folder, since all of those contain a `.`. Two terminal statuses differing
only in ASCII case are rejected because they are one directory on macOS and
Windows.

Two rules — `terminal` excluding `default` and excluding the start status —
apply only at `version = 2`; excluding `default` already keeps one status
open. A version 1 list of `["todo", "done"]` derives
`start == done == the terminal status` and works fine; enforcing the rules
against it would reject a config that ships today.

### Opting in to version 2

`yman init` writes `version = 2` with a `cancelled` status (the config shown at
the top of this section), so a new repository archives closed tasks and
`yman cancel` works at once. A repository created by an older yman still has
`version = 1`; raising the version there is a hand edit, and it is what turns
archiving on:

```toml
version = 2

[statuses]
list = ["todo", "doing", "blocked", "done", "cancelled"]
default = "todo"
start = "doing"
done = "done"
cancel = "cancelled"
terminal = ["done", "cancelled"]
```

From that point an older `yman` refuses the repository outright with
`unsupported version 2 (this yman understands 1)` — which is the intended
failure, because it also would not find the archived tasks. This applies to
every repository `init` creates now: a new tracker cannot be read by a yman
that predates version 2.

When `statuses.terminal` is unset in version 2, the done status is the
terminal one, so it must be a usable directory name too (see "Status roles"
above). If the last status is not usable, first name others in `statuses.done`
and `statuses.terminal`, or rename it.

### Tombstone

When a server converts a tracker, [`yman retire`](commands.md#retire) writes a
tombstone `config.toml` to `refs/tasks/main` of `origin`, in a commit whose only
parent is the converted one: the `version` line becomes `version = 0`, a
top-level `moved_to = "<url>#<KEY>"` follows it above the old tables, an older
`moved_to` line is dropped, and every other byte stays. yman reads the raw TOML
before the typed parse, so every command, the `sync` reload and `init` stop with

```
error: this tracker moved to <url> (project <KEY>); pull the repository to get .yman.toml
```

exit 1 (exit 3, the line first, while a `sync` merge is in progress). `<url>`
and `<KEY>` are the halves of `moved_to` around its last `#`, and both must be
non-empty; anything else — no `moved_to`, no `#`, an empty half, a
non-string `moved_to` — falls back to
`invalid .yman/config.toml: unsupported version 0 (this yman understands 1 and 2)`.
`moved_to` is not a known key on any other version: a config with it and
`version = 1` or `2` loads, and the key is warned about as unknown.

## 8. Id schemes

Chosen at `init`, stored in `config.toml`, identical for everyone on the
project.

| Scheme | Shape | Next id |
|---|---|---|
| `seq` | `1`, `2`, `14` | highest all-digit id taken, plus one |
| `author` | `iv-1`, `an-3` | highest `{prefix}-N` taken, plus one |
| `random` | `t-7f3a` | `t-` plus `random_len` hex chars, redrawn until free |

Ids are classified by shape, whatever the configured scheme, because a tracker
may have switched schemes: all digits is `seq`, `prefix-N` with all-digit `N`
is `author`, and `t-` plus 2 to 16 lowercase hex digits is `random` unless it
is also `t-N` of an author whose prefix is `t` (no letter, no leading zero),
which stays `author` so that scheme never re-mints a taken number. A number
past 64 bits is neither `seq` nor `author`; it sorts with the other ids.

A scheme with no id left fails instead of looping or wrapping: `random` once
every `random_len`-character id is taken, `seq` and `author` past
`18446744073709551615`.

"Taken" means the union of the ids on disk **and every id that ever had a file
added under it** across `LOCAL` and `REMOTE`
(`git log --no-renames --diff-filter=A --name-only -z`). Deleting a task
therefore never frees its id — a later `add` cannot reuse it and confuse the
history. Rename detection is off because a sync renumber is a `git mv`, which
would otherwise read as a rename and hide the id it lands on; `-z` keeps paths
unquoted whatever characters they hold.

The `author` prefix resolves in order: `git config yman.author`, `$YMAN_AUTHOR`,
then the initials of `user.name` (first letter of each word, lowercased, ASCII
letters only). With none of those available, `add` fails rather than guess.
Configuration beats the environment here, the reverse of the comment author
(`$YMAN_ACTOR` before `user.name`, see commands.md `comment`): the prefix is
part of every id this clone mints, so the value `init --author` stored stays in
force, while the author is only a display name a session may override.

The prefix must match `[A-Za-z0-9_-]+`, and whichever source supplies it is
checked every time it is read. A setting that is empty or all whitespace counts
as unset and falls through to the next source; anything else that fails the
grammar fails `add`, naming the value and the source it came from. The reason
is §5: the prefix lands in the folder name, where a `.` is read as the id
separator. `yman init --author` stores the value without checking it, so a bad
prefix surfaces at the first `add`. Ids minted before the rule are left alone —
a collision renumber re-derives the prefix from the id it finds, so an old task
stays renumberable.
