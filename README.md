# yman

A task tracker that lives next to the code, travels through the project's own
git remote, and never shows up in `git branch`, your IDE's branch picker, or CI.

No server, no account, no extra remote. Tasks are plain Markdown and YAML in
your repository — but in a namespace ordinary git use never walks into.

```console
$ yman init
initialized .yman
  scheme:   seq
  remote:   git@example.com:team/app.git  (refs/tasks/main)
  refresh:  lazy
  hooks:    not installed
  tasks:    0
$ yman add "Fix login" -p 2 -t auth
added 1  2.1.fix-login
$ yman start 1
1: status todo -> doing
$ yman comment 1 -m "reproduced on staging"
commented on 1
$ yman sync
synced  pulled 0, pushed 3, renumbered 0   refs/yman/local @ 3f2a1c9
```

Your teammate, in their own clone:

```console
$ yman init
initialized .yman
  scheme:   seq
  remote:   git@example.com:team/app.git  (refs/tasks/main)
  refresh:  lazy
  hooks:    not installed
  tasks:    1
$ yman ls
P  ID  STATUS  TITLE      TAGS  F  C
2  1   doing   Fix login  auth     1
```

---

## Contents

- [Install](#install)
- [Why it stays out of the way](#why-it-stays-out-of-the-way)
- [How tasks are stored](#how-tasks-are-stored)
- [Command reference](#command-reference)
- [Configuration](#configuration)
- [Sharing work: sync, refresh, hooks](#sharing-work-sync-refresh-hooks)
- [When two people collide](#when-two-people-collide)
- [Troubleshooting](#troubleshooting)
- [Limits and future work](#limits-and-future-work)
- [Development](#development)
- [License](#license)

---

## Install

Requires Rust 1.89 or newer (`rust-version` in `Cargo.toml`) and a `git`
binary, 2.42 or newer. Nothing checks the git version at run time; CI runs
the suite against the git that GitHub's `ubuntu-latest` image ships.

```sh
cargo install yman-tracker      # from crates.io
cargo install --path .          # from a checkout
```

The binary is called `yman`. It must be on your `PATH` for the optional git
hooks to find it.

Shell completions and man pages come from the binary itself, for example:

```sh
yman completions bash > ~/.local/share/bash-completion/completions/yman
yman completions zsh  > ~/.zfunc/_yman        # a directory on your $fpath
yman completions fish > ~/.config/fish/completions/yman.fish
yman man --dir ~/.local/share/man/man1
```

To build a release tarball and an Arch Linux package from a checkout, run
`scripts/package.sh`. It writes both to `dist/` (the package is built whenever
`makepkg` is installed; `--no-arch` skips it, `--arch` requires it), then:

```sh
sudo pacman -U dist/yman-bin-<version>-1-x86_64.pkg.tar.zst
```

Then, in any repository with an `origin` you can push to:

```sh
yman init
```

That is the only setup step. It creates `.yman/`, adds a fetch refspec, the
refresh policy and the `m.yml` merge driver to the repository config, and
excludes `.yman/` from the code worktree. Everyone else
on the project runs the same command and gets the existing tasks.

A repository with no `origin` gets a local-only tracker: everything except
`yman sync` works, and `yman init --remote <url>` connects it later. The next
sync publishes the tasks you made in the meantime.

---

## Why it stays out of the way

A task tracker inside a repository usually means a branch, and a branch means a
CI run, an entry in every branch picker, and a merge conflict waiting to happen.

`yman` stores the task history under **`refs/yman/local`** — a ref outside
`refs/heads/`. Git is perfectly happy to keep commits there; almost nothing goes
looking for them:

| Command | Sees the task history? |
|---|---|
| `git branch -a` | no |
| `git status`, `git log`, `git diff` | no |
| your IDE's branch list | no |
| your CI provider | no — `refs/tasks/main` is not a branch |
| `git log --all`, `git show-ref`, `git worktree list` | yes |

`.yman/` is a **linked git worktree of the same repository** whose HEAD is that
symbolic ref, so your code worktree keeps a clean `git status` no matter how
many tasks you write.

| Thing | Where it lives |
|---|---|
| Task history, locally | `refs/yman/local` |
| What origin last told us | `refs/yman/remote` |
| The ref on the server | `refs/tasks/main` — never a branch |
| Working copy of the tasks | `.yman/`, listed in `.git/info/exclude` |

The setting that matters here is the fetch refspec `yman init` appends to the
repository config:

```
remote.origin.fetch = +refs/tasks/main:refs/yman/remote
```

so an ordinary `git fetch` or `git pull` brings task commits along at no cost.
(`init` also sets `yman.refresh` and registers the `m.yml` merge driver as
`merge.ymanmeta.*`; [docs/setup.md](docs/setup.md#3-what-init-changes) lists
everything it touches.)
Pushing is always explicit — `git push origin refs/yman/local:refs/tasks/main`.
`remote.origin.push` is never set, so your plain `git push` keeps doing exactly
what it did before.

---

## How tasks are stored

One task is one folder:

```
.yman/
  config.toml              # committed; shared by everyone on the project
  .gitignore
  .gitattributes           # **/d.md merge=union, **/m.yml merge=ymanmeta,
                           #   **/decisions.md merge=union
  2.14.fix-login/
    t.md                   # "# Title" plus a free-form Markdown body
    m.yml                  # status, tags, assignee, timestamps, attachments…
    d.md                   # discussion, append-only  (only once commented)
    decisions.md           # decisions, append-only (only once decided)
    f/                     # attachments               (only once attached)
      screenshot.png
  done/                    # version 2 only: closed tasks, out of the way
    5.9.old-thing/
```

### The folder name is the data

`{priority}.{id}.{slug}` is the source of truth for the priority and the id —
`m.yml` does not repeat them. Changing either is a `git mv`, and `yman log <id>`
follows the rename, so history is never lost to a retitling.

Priority runs `0`–`9` with `0` highest, which means a plain `ls .yman/` already
sorts the most urgent work to the top. The slug is the title lowercased with
every non-alphanumeric run collapsed to `-`; Unicode survives intact
(`1.1.первая-задача`).

### `t.md`

```markdown
# Fix login

Anything you like down here. Headings, code fences, checklists — it is
just Markdown, and it is written back verbatim.
```

The first `# ` line is the title. A file without one is a broken task: `yman ls`
prints it with a `!` marker and the parse error instead of failing, and commands
that target it say so.

### `m.yml`

```yaml
status: doing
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
```

Timestamps are RFC 3339, UTC, second precision. Top-level keys yman does not
know survive a rewrite: they are kept verbatim and written back after `related`
([storage.md §6](docs/storage.md#myml)). Unknown keys inside an `attachments`
entry are dropped.

### `d.md`

Append-only, one entry per comment:

```markdown
## 2026-09-16T10:10:00Z — Ivan

reproduced on staging
```

`.gitattributes` marks `**/d.md` as `merge=union`, so two people commenting on
the same task at the same time merge cleanly instead of conflicting. That holds
when one of them retitled or closed the task meanwhile, too: a comment or an
attachment written against the old folder name follows the task into the new
one.

### `decisions.md`

Append-only, one entry per decision:

```markdown
## 2026-12-04T10:10:00Z — Ivan

phase: -
decision: keep merge=union for decisions.md
why: concurrent decisions on two clones must not conflict
evidence: measured: two clones appended at once, merge was clean
result: keep
```

It is `merge=union` too, so decisions recorded on two clones at once merge
cleanly. The format is specified in [storage.md](docs/storage.md#decisionsmd).

`m.yml` gets a merge driver of its own, `merge=ymanmeta`, which merges the file
one field at a time instead of one line at a time: a status change on one clone
and a tag change on another no longer collide just because they sit on adjacent
lines. Lists go one entry further and merge per entry, so two clones each adding
a tag keep both. Two edits to the *same* field — or the same tag, or the same
attachment — still conflict, and land in the file as the usual markers.

---

## Command reference

### Creating and reading

```sh
yman add <title> [-p 0-9] [-s <status> | --waits-on <id>...] [-t <tag>]...
         [-m <body> | --body-file <path>] [-e]
         [-a <who>] [--link <url>]... [--relate <id>]...
yman add --sections <path|-> [same flags, minus the title, -m, --body-file, -e]
```
Creates a task and commits it. `-t`, `--link`, `--relate` and `--waits-on`
repeat; `--waits-on <id>` is `--relate <id>` plus `-s blocked`. Relating
to an id this clone does not have warns on stderr and commits anyway — another
clone may not have synced yet.
`--body-file -` reads the body from stdin. `-e` opens `$VISUAL` or `$EDITOR` on a temp file
holding the new `t.md` first, starting from the `-m` body when both are given — whatever title you type there wins, and the folder is named after
it. `--sections plan.md` creates one task per `# Title` section of a markdown
file instead, each with the text up to the next heading as its body (a `#`
line inside a code fence does not count) and every other flag applied to
each — the steps of a plan in one call, one commit apiece.

```sh
yman ls [-s <status>]... [-t <tag>]... [-a] [--assignee <who>] [-p 0-9]
        [--related <id>] [-q <text>] [-n <N>] [-l] [--json]
                         # alias: yman list
yman tags [--json]
yman tags rename <old> <new>
yman tags rm <tag> [-f]
```
Lists tasks sorted by priority, then status order, then id. Tasks in a closed
status are hidden unless you pass `-a` or name that status with `-s`. `-t`
requires *all* the tags given and matches case-insensitively. `--assignee -`
means unassigned, `--related <id>` keeps the tasks that relate to that id, `-q`
is a case-insensitive search over title and body, `-n` caps the task rows after
sorting (broken folders are still listed), and `-l` prints each task's body
indented under its row.
Column headers appear only when stdout is a terminal, so `yman ls | grep` stays
predictable. `yman tags` is the inventory of the tags in use, one row per tag
with the number of tasks carrying it — closed tasks included, since the
question is what exists rather than what is open. `yman tags rename` and
`yman tags rm` edit that vocabulary across every task carrying the tag, in one
commit; `rm` confirms first, like `yman rm`. `--json` prints one object per
task — including its `links` and `related` ids — plus `{id, dir, error}` for
anything broken; `-l` adds each task's `body`.

```
P  ID  STATUS  TITLE       TAGS      F  C
2  1   doing   Fix login   auth,bug  1  3
5  2   todo    Write docs
```

`F` is the attachment count, `C` the comment count; both blank at zero.

```sh
yman show <id> [-n N] [--json]   # everything about one task; -n keeps the last N comments
yman plan <id> [-a] [-n N] [-l] [--json]   # a task and the tasks relating to it
yman path <id>     # just the absolute path:  cd $(yman path 14)
yman log [<id>] [-n N]
yman decisions [--task <id>] [--tail N] [--json]   # decisions, one task or all, by time
```
`yman show` lists the task's own `related` ids and, as `related by:`, the tasks
that relate to it (`related_by` in `--json`), so an epic sees its steps without
being edited. `yman plan <id>` reads a whole plan at once: the task, a
count per status over every task relating to it, and the open ones sorted like
`ls`, a `blocked` one followed by `waits on <ids>` — what it relates to that is
still open, its epic (type `epic`) aside. `yman log <id>` follows the task across every rename it has been
through.

### Changing things

```sh
yman set <id> [--status S] [--priority 0-9] [--title T]
              [--assignee A | --no-assignee]
              [--tag X]... [--untag X]...
              [--link URL]... [--unlink URL]...
              [--relate ID]... [--unrelate ID]... [--waits-on ID]...
              [--body <text> | --body-file <path>] [-m <comment>]
yman claim <id> [-a <who>]  # start it and assign it, or exit 6 when it is taken (-a: git mode only)
yman start <id>...          # = set --status <start status>
yman done  <id>...          # = set --status <done status>     (alias: yman close)
yman move <id>... <status>  # = set --status <status>
yman cancel <id>...         # = set --status <cancel status>   (`cancelled` out of the box)
yman reopen <id>...         # a closed task back to the default status
yman prio  <id>... <0-9>    # = set --priority
                            # every one of these also takes -m <comment>
yman edit  <id>          # $VISUAL, else $EDITOR, else vi (vi only on a terminal)
yman rm    <id> [-f]
```

List fields keep their insertion order. Adding a value that is already there is
not a change and commits nothing; removing one that was never there is quietly
accepted. A `set` that changes nothing prints `no changes` and leaves the
history alone. `-m` appends a comment in the same commit, so
`yman done 14 -m "fixed in 3f2a"` closes and explains in one step. `--body`
rewrites the description without an editor; `--body ""` clears it. The verbs
take several ids — `yman done 14 15 16` — and commit each task on its own,
stopping at the first error.

`--waits-on <id>` marks a dependency in one step: it relates to the task
waited on and sets status `blocked`, which has to be in `statuses.list`.
Closing a task then says what it freed, on stderr — a blocked task left
waiting on nothing open gets
`note: 34 no longer waits on anything open: yman move 34 todo`. Nothing moves
by itself; epics (`--type epic`; the old tag `epic` still reads as one) are containers and never count as something to
wait on. Closing an epic with open steps still goes through, but warns:
`warning: 30 closed with open tasks relating to it: 35, 36`.

`yman claim <id>` is for several people or agents picking from one list. It takes in what origin
has, checks that the task is not started, blocked, closed or somebody else's, and publishes the
claim at once; when two clones race, one gets the task and the other exits 6 with
`task 14 is taken: doing, assigned to mira` and no change. If origin cannot be reached, nothing is
claimed. `set` and `start` still overwrite. In cloud mode `claim` is one request to the server: it
takes no `-a`, the task goes to the token's user, and every status of the category `started` counts
as taken.

`yman rm` asks for confirmation on a terminal and refuses outright without `-f`
when there is no terminal to ask at. It also drops the removed id from every
other task's `related` list in the same commit, reporting the count on stderr.

`related` is one-way — relating 14 to 15 says nothing about 15 — and only the
`related` field is maintained: an id written into the text of `t.md` or `d.md`
is prose, and is never checked or rewritten.

### Attachments and discussion

```sh
yman attach <id> <file>... [--name <n>] [--force]
yman detach <id> <name>
yman cat <id> <name>
yman comment <id> [-m <text> | -e]
```

`--name` renames a single file on the way in. `--force` replaces an attachment
that already exists. Files over 5 MiB get a warning, never a refusal. `yman cat`
writes an attachment to stdout byte for byte, so
`yman cat 14 shot.png > shot.png` gets a binary file back; the name matches as
in `detach`, ignoring case. With
neither `-m` nor `-e`, `yman comment` reads the comment from stdin until end of
file when stdin is not a terminal — so `git log -1 | yman comment 14` works,
but a caller whose stdin is a pipe it never closes waits forever; typed at a
terminal, it fails with `empty comment`. `-e` edits a private temp file that is
removed unless the comment could not be added after the editor; then it is kept
and named. No other command waits while you type.

### Decisions

```sh
yman decide <id> -m <decision> --why <text> --evidence "<class>: <text>"
            [--phase <text>] [--result keep|revert|open|done]
```

Record a decision when someone could reasonably have chosen differently;
routine edits stay in git. Every value is one line (no stdin, no editor).
`--why` says why it was chosen; `--evidence` is `measured: ...` for something
actually run or counted, `inferred: ...` from reading code or docs, or
`guess: ...`; `--phase` is free text; `--result` is `keep`, `revert`, `open`
or `done` and defaults to `open`. A decision that belongs to no single task
goes on its epic. A changed result is a new `decide`, never an edit. Read them
with `yman decisions`. Both commands work in git mode and in cloud mode, with
the same output.

### Plumbing

```sh
yman init [--remote <url>] [--offline] [--id-scheme random|seq|author]
          [--author <prefix>] [--hooks] [--refresh lazy|manual]
          [--autosync off|push]
yman status [--json]     # where everything stands; never changes anything
yman state               # the project state summary; empty, with a note, until written
yman state set -m <text> | --body-file <path|->   # replace it, one commit
yman refresh [--quiet]   # fast-forward onto already-fetched task commits
yman sync [--continue] [--abort] [--no-push]
yman hooks install|remove|status
yman git [--] <args>...  # raw git, run inside .yman
yman guide               # the short manual for scripts and agents; works anywhere
yman completions <shell> # bash, zsh, fish, elvish or powershell; works anywhere
yman man [--dir <dir>]   # the man page in roff, or every page written to <dir>
```

```console
$ yman status
.yman  refs/yman/local @ 3f2a1c9   (refresh: lazy, hooks: installed)
remote: refs/tasks/main @ 9b8c7d6   ahead 2, behind 1   → run: yman sync
worktree: clean
tasks:   todo 2, doing 1, done 0, cancelled 0
```

`yman init` sets the tracker up, or joins one another clone already published;
its flags and every change it makes are in [docs/setup.md](docs/setup.md).

`yman status --json` reports the same facts — refs, ahead/behind, the merge
state and the per-status counts — as one object, for a script that would
otherwise parse those four lines.

### Exit codes

| Code | Meaning |
|---|---|
| `0` | success |
| `1` | error — the message says what happened |
| `2` | usage error, from the argument parser |
| `3` | a sync merge is waiting to be resolved |
| `4` | no task has that id |
| `5` | cloud mode only: the server could not be reached or answered `5xx` |
| `6` | `claim`: the task is taken, nothing changed |

Errors go to stderr prefixed `error: `, warnings `warning: `, notes `note: `.
Everything a script would want to read goes to stdout.

### Scripts and agents

`yman guide` prints [docs/agents.md](docs/agents.md), a one-page manual for a
reader that pays per token: which calls to make, what `ls` columns mean, the
exit codes, and how to recover from a stuck sync. It starts with a block to
paste into a project's `CLAUDE.md`. The short version: filter with `ls -n`, skim
bodies with `ls -l -n`, read with `show -n` (and an attached file with
`cat <id> <name>`), take a task with
`yman claim <id>` (exit 6: taken, pick another), close with `done <id> -m`, run
`yman sync` before any other status change, then re-`show` the task and stop if somebody else has taken or closed
it, and sync again after the change (the after is
automatic under `yman.autosync = push`), never open an editor, always give
`comment` its text with `-m` (without it the comment is read from stdin until
end of file, which blocks on a pipe left open), read `yman state` at session
start and rewrite it with `yman state set --body-file - <<'EOF'` when the
situation changed (short: in progress, next, blockers; never edit
`.yman/state.md` by hand), and set `YMAN_ACTOR` so the work is attributed to the
agent. Parallel writing calls on one clone queue instead of colliding (a waiting
one prints a note on stderr; reads never wait). Big work is a plan: an epic task
plus steps that `--relate` it (`add --type epic`), read from the epic with `yman plan <id>`
(progress and open steps in one call, enough to pick the next step without a
`show` per step) and created in one go with
`add --sections plan.md --relate <id>`, so the epic is never edited; a step that
waits sits in `blocked` and relates to what it waits on.

Three refusals to expect. `rm` and `tags rm` need `-f` off a terminal, and
without it fail with `refusing to remove without -f`. In git mode, exit 3 means
a sync merge is unresolved, and every command that changes a task exits 3 until
`yman sync --continue` or `--abort` settles it; the guide and the skill give
the recovery for each case. `cancel` exits 1 where `statuses.cancel` is unset
(every version 1 config): close with `yman done <id> -m "cancelled: <why>"`
instead, and never edit `config.toml` to add a cancel status.

In cloud mode, exit 5 means the server gave no usable answer: it could not be
reached, or it answered `5xx`. Retry later, and before repeating an `add`, a
`comment`, a `decide` or a `claim`, check with `ls` or `show` whether the
first try landed. For a `decide`, `yman decisions --task <id>` lists the records.
Git mode never exits 5.

A cloud tracker is a `.yman.toml` at the repository root (`backend = "cloud"`,
`url`, `project`); without the file, both `YMAN_URL` and `YMAN_PROJECT` select
it, and each variable overrides its key. The token comes from `YMAN_TOKEN`, else
the one `yman login` stored — pipe it, because on a terminal `login` prompts
without echo: `printf %s "$TOKEN" | yman login`; `login --logout` forgets it. In
a new repository, `yman init --cloud <URL> --project <KEY>` checks the server
and writes the file to commit; plain `init` only checks and prints a summary.
After a server converted a repository's git tracker, `yman retire` points the
old clones to it. `yman inbox` lists your notifications and `inbox read` marks
them read. There is no `.yman`, no merge and no exit 3; `sync` prints and exits
0. `path`, `git` and `hooks install|remove` refuse, exit 1. `yman guide` and
[docs/commands.md](docs/commands.md) carry the rest.

For a harness that loads skills, [skills/yman/](skills/yman/) is the fuller
version of the same rules as a Claude Code skill — the task-list procedure,
the commands never to run and why, and recovery from each exit-3 case — so it
arrives without anyone pasting anything.
Copy the whole directory into any project that tracks its work with `yman`,
because `SKILL.md` links to the files next to it; it assumes nothing about
where the yman source tree is. `cargo install` puts only
the binary on `PATH`, but the crate ships the skill, unpacked under the
registry cache:

```sh
src=$(ls -d ~/.cargo/registry/src/*/yman-tracker-$(yman --version | cut -d' ' -f2)/skills/yman)
cp -r "$src" .claude/skills/        # this project
cp -r "$src" ~/.claude/skills/      # every project
```

[skills/yman-task/](skills/yman-task/) sits next to it and installs the same
way: `/yman-task <text>` files the user's own words as tasks tagged
`user-request` and `needs-agent`, with the original quoted, and leaves them
unassigned so the next agent re-checks each claim against the code before
claiming it.

Setting a tracker up from scratch is [docs/setup.md](docs/setup.md).

---

## Configuration

`.yman/config.toml` is committed, so a project agrees on these once:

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
```

This is what `yman init` writes. `statuses.list` is yours to change. Without
the role keys (a `version = 1` config, as older trackers have) the order is
meaningful: `yman start` moves a task to the second entry, `yman done` to the
last, and `yman ls` hides the last one by default. A status that is no longer
in the list never breaks a task; it is reported, not rejected.

Those last three are *derived from position*, which means inserting a status
quietly changes what `yman start` does. At `version = 2` you name them
instead, and say which statuses count as closed:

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

`ls` then hides every terminal status, not just the last one. All four keys are
optional; leaving them out reproduces the positional behaviour exactly.

Version 2 also **files closed tasks one directory down**, at
`.yman/done/5.1.fix-login/`, so the top level only ever holds open work.
`yman done` moves the folder there in the same commit as the status change, and
setting the task back to an open status moves it out again and takes the
emptied directory with it. `m.yml` stays the source of truth: a task in the
wrong directory is still listed correctly, and the next `set` puts it where it
belongs.

A tracker created by an older yman stays at `version = 1`, where `yman cancel`
has no status to use; raising the version is a hand edit. Existing closed tasks are not moved for you — `yman done <id>` on each
one does it, and reports `folder <old> -> <new>`.

Two people closing the *same* task to *different* statuses is the one case that
gets harder: git keeps both folders, and `yman sync` names the pair, lists
the kept `m.yml` among the unmerged files, and asks you to delete one folder
and settle that file. `yman sync --continue` refuses until you have.

### Choosing an id scheme

Pick this at `yman init`; it is stored in `config.toml` and cannot be changed
per-clone afterwards.

| Scheme | Ids look like | Best when |
|---|---|---|
| `seq` (default) | `1`, `2`, `14` | Small team, short ids worth typing |
| `author` | `iv-1`, `an-3` | Several people adding tasks offline a lot |
| `random` | `t-7f3a` | Ids must never collide, at any cost |

`seq` and `author` can mint the same id on two machines at once; `yman sync`
sorts that out (see below). `random` cannot collide in practice, at the price of
ids nobody remembers.

The `author` prefix comes from `git config yman.author`, else `$YMAN_AUTHOR`,
else the initials of your `user.name`.

### Repository-local settings

| Key | Values | Set by |
|---|---|---|
| `yman.refresh` | `lazy` (default), `manual` | `yman init --refresh` |
| `yman.autosync` | `off` (default), `push` | `yman init --autosync` |
| `yman.author` | letters, digits, `_` or `-` | `yman init --author` |

Two environment variables, easy to confuse:

| Variable | Used for |
|---|---|
| `YMAN_AUTHOR` | fallback id prefix for the `author` scheme, after `yman.author` |
| `YMAN_ACTOR` | display name on comments and attachments, before `user.name` |

`YMAN_ACTOR` is meant for an agent or a script working under a person's git
account. The git committer is never changed by it.

---

## Sharing work: sync, refresh, hooks

**`yman sync` is the command that talks to the network** (`yman init` does
too, once, unless given `--offline`, and so does every change under
`yman.autosync = push`, below). It snapshots any
uncommitted edits in `.yman`, fetches, merges, and pushes:

```console
$ yman sync
snapshotted 1 local change(s)
synced  pulled 0, pushed 1, renumbered 0   refs/yman/local @ 3f2a1c9
```

Publishing your own changes can happen without a sync too. With
`yman init --autosync push` (stored as `yman.autosync`), every command that
changes a task pushes it to origin once it has committed, and says so on
stderr with `note: pushed N task commit(s)`. It only pushes: when someone else
pushed first it warns `origin has new task commits; run: yman sync` and leaves
the merge to you, and when the network is down it warns and the command still
succeeds. This is the setting to turn on when agents work the backlog, since
they close tasks and rarely remember to sync.

Getting *other* people's tasks does not need a sync at all, because they arrive
with any ordinary fetch:

| `yman.refresh` | What happens |
|---|---|
| `lazy` (default) | Every read or write command fast-forwards `.yman` onto whatever `refs/yman/remote` already holds |
| `manual` | Only `yman refresh` and `yman sync` move `.yman` |

A refresh is always a fast-forward, never touches the network, and backs off
silently when `.yman` has uncommitted changes or local commits you have not
pushed, or while another yman command in the clone is writing. `yman refresh`
explains all three reasons, `yman status` the first two.

`yman hooks install` adds `post-merge` and `post-checkout` hooks that run
`yman refresh --quiet`, so a plain `git pull` updates your tasks as a side
effect. Hooks somebody else wrote are reported and left alone, never overwritten
or deleted — yman tells you the one line to add instead; a hook it cannot read
is refused the same way. A hook that already runs `yman refresh` counts as
installed, and `yman hooks remove` leaves a yman hook you edited in place.
`core.hooksPath` is honoured, `~/` included.

---

## When two people collide

### Same id, two machines

With `seq` or `author`, two people working offline will both mint id `2`. On
sync, whoever is *behind* renumbers their own new task, because the other side's
id is already published:

```console
$ yman sync
note: rewrote 1 reference(s) to renumbered ids
renumbered 2 -> 4  (id taken on origin)
synced  pulled 1, pushed 4, renumbered 1   refs/yman/local @ 1f7d06f
```

References to the old id in other tasks' `related` lists follow the move, in the
same commit as the rename.

### Same field, two edits

Two people setting the same field of the same task (the assignee, say) to
different values conflict like any other git conflict. Sync stops with exit
code 3 and tells you which files:

```console
$ yman sync
note: unmerged files:
  5.1.fix-login/m.yml
error: conflicts in 1 file(s); edit them, remove markers, then: yman sync --continue  (or: yman sync --abort)
```

Edit the files and remove the markers — staging is yman's job, not yours — then:

```sh
yman sync --continue     # or: yman sync --abort
```

The one exception is a file `sync` lists as `(no conflict markers: …)`: a
binary attachment, an edit to what the other side deleted, or an `m.yml` whose
merge driver could not run. There is nothing to edit, so pick a side with
`yman git checkout --ours|--theirs -- <file>` and `yman git add <file>`
before continuing.

`--continue` refuses while any conflict marker is still in place, and checks
that every task the merge touched still parses before it commits. Until the
merge is settled, commands that would change a task exit 3 rather than build on
a half-merged state. `yman status` shows the same information at any time.

Comments never conflict: `merge=union` keeps both sides. Edits to different
fields of one task's `m.yml` do not conflict either, and neither do two clones
adding different tags: `merge=ymanmeta` merges that file field by field, and its
lists entry by entry.

The exception is closing one task to two *different* statuses at version 2.
Each side moves the folder somewhere else, git keeps both, and `yman sync` says
so:

```console
$ yman sync
note: unmerged files:
  5.1.fix-login/m.yml
  5.1.fix-login/t.md
  cancelled/5.1.fix-login/m.yml
  cancelled/5.1.fix-login/t.md
  done/5.1.fix-login/m.yml
  done/5.1.fix-login/t.md
note: task 1 was closed to two different statuses; keep one of cancelled/5.1.fix-login, done/5.1.fix-login
error: conflicts in 6 file(s); edit them, remove markers, then: yman sync --continue  (or: yman sync --abort)

$ rm -rf .yman/cancelled/5.1.fix-login
$ $EDITOR .yman/done/5.1.fix-login/m.yml   # keep one of each key, drop the markers
$ yman sync --continue
synced  pulled 1, pushed 2, renumbered 0   refs/yman/local @ 3f2a1c9
```

`--continue` refuses while both folders are there, so the tracker cannot end up
with two folders for one id. The folder you keep still has a conflict in its
`m.yml`, around `status` (through `updated` when the two `updated` times
differ, so those keys appear twice), which is yours to settle like any other:
keep one of each key.

---

## Troubleshooting

**`git clean -fdx` deleted `.yman/`.** Nothing is lost — the history lives in
`refs/yman/local`, which is not in the worktree. Run `yman init` again and
everything comes back, including tasks you had never pushed.

**`.yman is not initialized; run: yman init`.** Either this clone has never run
`init`, or `.yman/` was removed. Same fix.

**`refs/yman/local is already checked out in another worktree`.** One `.yman`
per clone is supported. Remove the other worktree, or use a separate clone.

**`git identity missing`.** yman commits like any other tool; set `user.name`
and `user.email`.

**`yman path` prints a different path than it used to.** At version 2 a closed
task lives in `.yman/<status>/`. Shell bookmarks to the old location break;
`yman path <id>` always knows where it is now.

**A task shows as broken.** Its `t.md` lost its `# Title`, or its `m.yml` will
not parse — usually a hand-edit or a merge resolved carelessly. `yman ls` shows
the error; fix the file and the task comes back. Nothing else is affected.

**Your tasks are not on origin.** Nothing ran `yman sync`: `yman status`
shows `ahead N`. Run `yman sync`, or `yman init --autosync push` so every change
publishes itself.

**Tasks are not appearing after someone else pushed.** You have not fetched
(`yman refresh` never uses the network on its own), or `yman.refresh` is
`manual`, or your `.yman` has uncommitted changes. `yman status` says which.

---

## Limits and future work

- A merge can reorder a task's `tags`, `links` or `related` relative to the
  order they were typed in: entries new on either side are appended sorted by
  key, because that is the only ordering both clones agree on.
- Attachments go straight into git; there is no git-lfs integration.
- **`add` slows as the project ages.** An id is never reused, which means
  reading every id the history ever assigned before minting one. Measured with
  `scripts/synthetic-project.sh` on a Ryzen 7 4700U, git 2.55.0, release build:
  32 ms on an empty tracker, 157 ms at 1000 tasks over 1081 commits — a linear
  18 ms + 0.13 ms per existing task.
- A ref is resolved by reading its file, not by spawning `git`; only a layout
  `src/refs.rs` does not recognise falls back to `rev-parse`. On that same
  repository `yman ls` costs 1 process and 18 ms, `yman show` 1 and 6 ms,
  `yman add` 4. A clone holding unpushed commits pays one more, for the
  ancestry question no file answers.
- `yman log <id>` finds a task's history by a pathspec on its id, so a task
  with fewer commits than `-n` still walks the whole history: 125 ms for a
  17-commit task on the same repository, down from 400 ms when it rebuilt the
  rename graph. There is no index to make that cheaper.
- One `.yman` worktree per clone.
- Windows is untested. Deep task paths may need `core.longpaths`.
- No colour, no TUI, no web UI, no GitHub Issues bridge.

---

## Development

```sh
cargo test                                  # unit tests + the two-clone suite
cargo clippy --all-targets -- -D warnings
sh scripts/spike-symref.sh                  # the git invariant this rests on
sh scripts/synthetic-project.sh             # a 1000-task repository, driven (~3 min)
sh scripts/book.sh                          # the documentation site, into target/book
```

The integration suite builds a bare remote and two clones in a temp directory
and drives both through init, add, sync, id collisions, conflicts and hooks.
Nothing touches the network or your real git configuration.

`scripts/synthetic-project.sh` covers what a suite of short-lived fixtures
cannot: it builds four clones and a thousand tasks over a couple of thousand
commits, churns them, closes them, crosses them in and out of the archive
directories, and then reports what `add`, `ls` and `log` cost on the result.
The repository is regenerated rather than committed — it lands in
`target/synthetic`, is kept so you can `cd` in and poke at it, and is replaced
by the next `--force` run. Run it before a release; it is deliberately not part
of CI.

`skills/yman/evals/run.sh` tests the agent-facing side: it hands a headless
agent one prompt per case against a throwaway tracker, then grades the repo it
leaves behind *and* the commands it reached for — so a run catches the skill
drifting from the CLI, not just the CLI breaking. Its ten cases run from
claiming and closing a task to `plan`, `--waits-on`, `add --sections`, the
task-list procedure and recovering from an exit-3 merge. It spends real tokens, so it
is not part of CI either; see [skills/yman/evals/](skills/yman/evals/).

Layout:

| Path | What it holds |
|---|---|
| `src/git.rs` | the `git` runner; every invocation goes through it |
| `src/repo.rs` | repository discovery, `.yman` state, preflight checks |
| `src/task.rs` | folder names, slugs, `t.md`/`m.yml`, load and save |
| `src/yml.rs` | the `m.yml` reader and writer, hand-written |
| `src/ids.rs` | id generation and what counts as taken |
| `src/refresh.rs` | the fast-forward policy |
| `src/commands/` | one module per subcommand |
| `scripts/spike-symref.sh` | checks the git behaviour the `.yman` worktree depends on |
| `scripts/synthetic-project.sh` | builds a large repository and measures what commands cost on it |
| `scripts/book.sh`, `book.toml`, `docs/SUMMARY.md` | the documentation site |
| `skills/yman/` | the agent skill, and the evals that keep it honest |
| `skills/yman-task/` | the skill that files the user's words as unverified tasks |
| `docs/` | the normative specification |

`docs/` holds the normative, as-built specification — [storage.md](docs/storage.md)
for the ref and on-disk contract, [commands.md](docs/commands.md) for per-command
semantics, [errors.md](docs/errors.md) for exit codes and the pinned messages,
and [setup.md](docs/setup.md) for getting from no `.yman` to a working tracker —
plus [agents.md](docs/agents.md), the short manual `yman guide` prints.
They describe what the code does, so a disagreement between them and the code
is a bug in one or the other.

The same files are published as a documentation site at
<https://brillliand.github.io/yman-tracker/>. `scripts/book.sh` copies them
under `target/book-src`, rewrites the links that only work in the repository
layout, builds with [mdBook](https://rust-lang.github.io/mdBook/) and fails on
any local link or anchor that leads nowhere. It needs `mdbook` on `PATH`
(`cargo install mdbook`, or a release binary); `mdbook serve` previews the
result after a build, though edits to the sources need the script run again.
`.github/workflows/ci.yml` runs it as part of the gate, and
`.github/workflows/pages.yml` builds it on every push and deploys it from
`main`. Adding a page means adding it to `docs/SUMMARY.md`; the script fails
when a `docs/*.md` is missing from it. `docs/SUMMARY.md` is mdBook's table of
contents rather than a page: its links to `README.md`, `skill.md`, the skill's
sibling pages (`cloud.md`, `exit-3.md`, `first-setup.md`) and `CHANGELOG.md`
name the copies the script makes under `target/book-src`, so they do not
resolve when GitHub renders the file.

### Releasing

Versions follow semver and are tagged `vX.Y.Z`. [CHANGELOG.md](CHANGELOG.md)
collects user-visible changes under `[Unreleased]` as they land; a release
freezes that section. To cut `X.Y.Z`:

1. Branch `release/X.Y.Z` from `main`.
2. In `CHANGELOG.md`, rename `[Unreleased]` to `[X.Y.Z] - YYYY-MM-DD`, open a
   fresh empty `[Unreleased]` above it, and update the compare links at the
   bottom.
3. Bump `version` in `Cargo.toml`; `cargo build` updates `Cargo.lock`.
4. Run the full gate (`cargo fmt --check`, clippy, `cargo test`,
   `scripts/spike-symref.sh`, `scripts/book.sh`) and
   `scripts/synthetic-project.sh`.
5. Run the client check. Build both binaries (`cargo build --release` here,
   `cargo build` in `server/` of the server repository), then run
   `/pro/tools/yman-tracker-server/scripts/yman-check.sh <server binary> <yman binary>`
   with the release build of this version.
   The check runs green before every release of the server and of yman.
   The last line on stderr must be `YMAN-CHECK: PASS`.
6. Commit as `chore: release X.Y.Z` and merge into `main` with `--no-ff`.
7. Tag the merge: `git tag -a vX.Y.Z -m "yman X.Y.Z"`, then push `main` and
   the tag.
8. `cargo publish --dry-run`, then `cargo publish`. A published version can be
   yanked but never replaced, so the dry run is the last look.

The package on crates.io is `yman-tracker` and the binary `yman`. `exclude`
in `Cargo.toml` keeps the agent configuration, the CI workflow and the skill
evals out of the tarball; `cargo package --list` shows what ships.

---

## License

MIT. See [LICENSE](LICENSE).
