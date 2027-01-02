# Command semantics

Normative, as-built. Companion documents: [storage.md](storage.md),
[errors.md](errors.md).

## 1. What runs before a command body

`main` does four things in order before the body, and one after it (`src/main.rs`). Before
step 1, it selects the backend; in cloud mode none of the steps in this section run (see
*Backend selection: .yman.toml* below).

1. **Discover** the repository. Failure is `not inside a git repository`,
   followed by git's own reason.

   A command that waits for a person or a pipe does its reading here, before
   step 2: `comment` without `-m`; `add` with `-e`, `--body-file` or
   `--sections` (any path, since it can name a pipe); `set` and `state set`
   with `--body-file`; `rm` and `tags rm` without `-f`. It first runs the
   preflight, the lazy refresh and the checks that can refuse it (the task
   exists, the arguments and the status are valid; what `rm` and `tags rm`
   will ask about), then reads stdin, the editor or the answer with no lock
   held, then starts again at step 2, and the body loads the task again. This
   first look takes the lock only when it is free, and releases it before
   anything is read; when another command holds it and a check fails, the look
   waits for the lock and checks once more before it refuses. The second pass
   repeats no unknown-key, refresh-policy or refresh-failure warning. `edit`
   is the one exception: it edits `t.md` in place, so it holds the lock while
   its editor is open.
2. **Lock**, for the mutating commands (listed below) and `sync`: an advisory
   lock on `yman.lock` in the `.yman` worktree's private git dir, held until
   the command exits, autosync included. A command that finds it held prints
   `note: waiting for another yman command in this clone to finish` and
   waits, with no timeout. Readers and `refresh` never wait for it; they take
   it only for a fast-forward (step 4), and only when it is free (an open
   editor under `edit` keeps other writers waiting).
   A crashed process releases it with the process. The commands that wait for
   the lock print `warning: cannot lock <path>: <why>; not serialising with
   other yman commands` on a filesystem that cannot lock, and run
   unserialised.
3. **Preflight**, for every command except `init`, `hooks` and `git`:
   `.yman` must be a linked worktree of this repo; its HEAD must be the
   symbolic ref `refs/yman/local`; for *mutating* commands, an unresolved
   sync merge stops the command with exit 3; then `config.toml` must load and
   validate. The merge check comes first so that a merge which conflicted in
   `config.toml` still exits 3. While a merge is pending and `config.toml`
   does not load, `sync` is let through without a config, because `--abort`
   and `--continue` are how that state ends. The read-only commands (`status`,
   `ls`, `show`, `plan`, `log`, `decisions`, `path`, `cat`, and `state` and `tags` without an
   action) run on the config committed at `HEAD` and print `note: sync merge
   in progress; using config.toml as committed at HEAD` on stderr. Every other
   command fails with the load error. A key `config.toml` does not define is
   ignored and reported once per command that loads the config (not `init`,
   `hooks`, `git`, `guide`, `completions`, `man`, `merge-driver`) as
   `warning: .yman/config.toml: unknown key <key> ignored` (never under
   `refresh --quiet`).
4. **Lazy refresh**, when `yman.refresh` is unset or `lazy`, for every command
   except `init`, `sync`, `refresh`, `status`, `hooks` and `git`. A failure here
   is downgraded to a `warning:` on stderr and the real command still runs.
   While another yman command holds the lock, the fast-forward is skipped
   without a message, `refs/yman/local` stays where it is, and the command
   runs on the tasks as they are.
   Any other `yman.refresh` value acts as `manual`, and wherever the policy
   is read yman prints `warning: git config yman.refresh "<v>" is not lazy or
   manual; using manual`.
   When it fast-forwards, `config.toml` is loaded again, so the command runs
   on the rules of the history it now stands on; a config that arrived and
   does not load is not downgraded: the command fails with exit 1 and
   `invalid .yman/config.toml: <why>`.
5. **Autosync**, after a mutating command made at least one commit, including
   one that then failed part-way (a multi-id verb stopping at a missing id,
   `add --sections` stopping at a bad task), when `yman.autosync` is `push`
   and there is an `origin` (any other `yman.autosync` value acts as `off`,
   with `warning: git config yman.autosync "<v>" is not off or push; using
   off`); the push runs before the error is printed, and
   the exit code stays the failure's: one push of `refs/yman/local` to
   `refs/tasks/main`, skipped when `LOCAL` already equals `REMOTE`. It never
   fetches or merges. A push reports `note: pushed N task commit(s)`; a push
   rejected because origin moved (the race in [`sync`](#6-sync) step 8) prints
   `warning: origin has new task commits; run: yman sync`; any other failure,
   a push origin refused included, prints git's stderr and then
   `warning: autosync failed: <why>; run: yman sync`. None of these
   change the exit code: the change is already committed.

Mutating commands, for the purposes of step 3: `add`, `edit`, `set`, `claim`, `start`,
`done`, `move`, `cancel`, `reopen`, `prio`, `rm`, `attach`, `detach`, `comment`, `decide`,
`tags rename`, `tags rm` and `state set`. Bare `yman tags` is a listing and is
not mutating. `sync` is excluded because it handles `MERGE_HEAD` itself (it
still takes the lock). The same list decides when step 5 runs, and, together
with `sync`, when step 2 runs.

When a mutating command fails, nothing it staged stays staged. If `.yman` had no
uncommitted changes when the command started, the files it wrote are put back to
the last commit (commits it already made stay). If `.yman` already had
uncommitted changes, or the command is `edit`, its files are only unstaged and
left on disk, with these exceptions: `add` still removes its new folder,
`attach` still puts back `m.yml` and `f/`, and `rm` leaves its folder deleted
but unstaged. If the undo itself fails, this is printed and the exit code stays
the failure's:
`warning: could not undo the failed change: <why>; run: yman status`

`guide`, `completions` and `man` run none of these steps. They are
documentation compiled into the binary and are answered before the repository
is looked for, so they work from any directory. `merge-driver` skips all
of them as well: git calls it from inside a merge with three temp files, and
preflight would refuse on the `MERGE_HEAD` that is always present then.

`retire` is answered before backend detection. It runs step 1 only: no lock, no
preflight, no refresh and no autosync, because it changes nothing in `.yman`
(see [`retire`](#retire)).

### Backend selection: .yman.toml

Before discovery, `main` picks the backend from a `.yman.toml` at the root of the repository,
or from two environment variables. This costs one directory walk and starts no git process.

The file has three string keys:

```toml
backend = "cloud"                      # "cloud" or "git"; a missing file means git mode
url     = "https://tracker.example.com"
project = "LGT"
```

The walk starts at the physical current directory and climbs to the first directory that holds
`.yman.toml`, stopping after the first directory that holds `.git` (a directory or a file, valid or
not); a file above that point is never seen. A submodule is its own root. A linked work tree is
followed to its main checkout through its `.git` file, the `commondir` file and the parent of the
main `.git`, again without a git process.

- `backend = "cloud"`: cloud mode. `YMAN_URL` and `YMAN_PROJECT` override the matching key, each on
  its own; an unset, empty or non-UTF-8 variable counts as unset. `url` must be
  `https://<host>[:<port>]`, with no path, query or trailing slash; `http` is accepted only for
  `localhost` and `127.0.0.1`.
- `backend = "git"`: git mode, whatever the environment says.
- No file, and both `YMAN_URL` and `YMAN_PROJECT` set: cloud mode with those values, unless the
  walk met a repository that holds `.yman` (the main checkout reached from a linked work tree
  included). In a repository with a git-mode tracker this is refused with
  `YMAN_URL and YMAN_PROJECT select the cloud backend, but this repository keeps its tasks in
  git (.yman); unset them, or add a .yman.toml`, exit 1.
- No file and at most one of the two variables: git mode. When git mode then fails with
  `not inside a git repository`, a `note:` names the variable that is missing.

Any other `backend` value is `invalid <path>: unknown backend "<v>"; allowed: git, cloud`. A
cloud file without `url` or `project` is `invalid <path>: backend "cloud" needs <key>`; a key
that is not a string is `invalid <path>: <key> must be a string`; a file that does not parse is
`invalid <path>: <first line of the TOML error>: <message>`, folded into one line. A key other
than the three is ignored and reported as `warning: .yman.toml: unknown key <key> ignored`.

A `.yman` work tree left over from git mode prints
`warning: .yman.toml selects the cloud backend; .yman is left over from git mode, remove it with:
git worktree remove --force .yman` on stderr before the command, except under `refresh --quiet`.

A build without cloud support refuses every cloud command with
`this repository keeps its tasks at <url> (project <KEY>), and this yman was built without cloud
support; reinstall without --no-default-features: cargo install yman-tracker`, exit 1, except
`guide`, `completions`, `man`, `merge-driver` and `refresh --quiet`; `refresh --quiet` stays
silent and exits 0, a detection error included. The default build serves `status`, `login`,
`inbox`, `inbox read`, `ls`, `show`, `plan`, `log`, `tags`, `state`, `add`, `set`, `start`, `done`,
`move`, `cancel`, `reopen`, `prio`, `rm`, `attach`, `detach`, `cat`, `comment`,
`decide`, `decisions`, `edit`,
`tags rename`, `tags rm`, `state set`, `claim` and `init` from the server (see their sections below; the tag
edits, `state set`, `attach` and `detach` write through the server). `sync`, `refresh` and
`hooks status` succeed
without a request, and `path`, `git`, `hooks install` and
`hooks remove` refuse with their own lines ([errors.md](errors.md)).

### Token

Cloud commands send a token, taken from the first source that has one:

1. `YMAN_TOKEN`, when set and non-empty. The file is never opened then, even if it is insecure
   or malformed.
2. The `token` of the table named exactly by the target `url` in
   `$XDG_CONFIG_HOME/yman/credentials.toml`, or `~/.config/yman/credentials.toml` when
   `XDG_CONFIG_HOME` is unset, empty or not absolute. There is one table per server url:

   ```toml
   ["https://tracker.example.com"]
   token = "yms_..."
   ```

   A missing table, an entry without `token` and `token = ""` all count as no token.

With neither source the command fails before any request with
`no token for <url>; set YMAN_TOKEN or run: yman login`, exit 1. On Unix the file must be private:
any of the bits `0o077` set is refused with `<path> is readable by others; run: chmod 600 <path>`
before the file is read; other platforms have no such check. `yman login` writes this file: it
checks the token with the server, then stores it under the server's table with mode 0600.

### `login`

`yman login` stores the cloud token for the target server (cloud mode only). It reads the token
from stdin to EOF when stdin is not a terminal; on a terminal it asks with a no-echo `token: `
prompt. The token is trimmed, and an empty one is `empty token`, exit 1, before any request. The
token is checked with `GET /api/auth/me` before anything is written; a rejected token keeps the usual
`401` line and writes nothing.

The credentials file is then rewritten atomically with the token in the server's table, keeping
every other table; on Unix the file is created `0600` and a missing parent directory `0700`. The
rewrite goes through a temp file and a rename, so a failed write leaves the old file alone. Hand
edits and comments in the file are not kept. Success prints `logged in to <url> as <handle>`,
where `<url>` is the configured target, exit 0.

`yman login --logout` removes the server's table only, makes no request and creates no missing
file; it prints `logged out of <url>` and exits 0, whether or not a token was stored.

Git mode refuses either form with `yman login needs cloud mode; git mode uses no token`. A build
without the `cloud` feature refuses it with the built-without-cloud-support line above.

### `inbox`

`yman inbox` lists your cloud notifications (cloud mode only). The listing is
one page of `GET /api/inbox/list`, newest first, at most 50 by default: the query carries
`unread=true` unless `--all`, and `limit=<N>` when `-n` is given (`N` is 1 to
200). There is no paging through `next`; `--all` includes the notifications
already read. The notifications of every project the token can see are listed,
not only the configured one. A server that has no inbox yet answers the listing
and `inbox read` with `route <path> not found`.

One line per notification, in the server's order, two spaces between fields:

```
<id>  <created_at>  <reason>  <event kind>
```

`<created_at>` is parsed as RFC 3339 and printed in UTC as
`<YYYY-MM-DDTHH:MM:SSZ>`. A notification already read gains a trailing
`  (read)`; the unread count and the `next` id are not printed in text mode. An
empty page prints nothing, exit 0.

`--json` prints the server's answer as one line through yman's own JSON writer:
the top-level keys `notifications`, `unread`, `next`, and for each item `id`,
`reason`, `event_seq`, `project_id`, `task_id`, `created_at`, `read_at`,
`event`, in api §18's order. Inside `event` every object's keys are sorted, at
every depth, and arrays keep their order; the times stay the server's text as
received.

`yman inbox read <id>...` marks the listed notifications read and
`yman inbox read --all` marks every unread one the list would return. Either is
one `POST /api/inbox/mark-read`, with `{"ids":[...]}` or `{"all":true}`, and prints
`read <n>, unread <m>` where `<n>` changed and `<m>` remains. Ids the server
skips — not yours, already read, or outside the token's projects — are not an
error. The two forms are exclusive and at least one is required (`inbox read`
with neither, and `inbox read <id> --all`, are usage errors, exit 2), as is a
flag before the subcommand (`inbox --all read <id>`).

Git mode refuses every form with
`yman inbox needs cloud mode; notifications live on the server`, exit 1,
before any repository discovery. A build without the `cloud` feature refuses a
cloud target with the built-without-cloud-support line above.

## 2. Commit messages

Every mutation commits immediately. The user's own hooks (possibly under
`core.hooksPath`, and knowing nothing about `.yman`) cannot interfere: every
`git` that `yman` runs in `.yman` gets `-c core.hooksPath=/dev/null`, so no
hook is found for its commits, merges and fast-forwards — `post-commit`,
`post-merge`, `post-checkout` and `post-rewrite` included, which `--no-verify`
(also passed) would not stop. The `git worktree add` that creates `.yman` runs
from the main repo and fires `post-checkout` inside it, so that one call gets
the same override. A hook that writes files would otherwise leave `.yman`
dirty, and refresh would back off until the next snapshot committed the junk.
The main repo's runner keeps the user's hooks, so they — and [`yman hooks`](#hooks)
— still fire for the user's own git commands. Hooks a newer git
(2.54+) defines in configuration (`hook.<name>.command`) do not look in
`core.hooksPath`, so the same calls also pass `-c hook.<name>.enabled=false`
for every such name, read once per command with `git config --get-regexp` and
only when a `.yman` call is made. The `update-ref`, `fetch` and `push` yman
runs in the main repo on its own refs get the same treatment, so a
`reference-transaction` hook never sees `refs/yman/*` or `refs/tasks/main`.
GPG signing is deliberately left to the user's configuration. A failed
signature exits 1 with nothing staged, like any failed commit.

| Command | Subject |
|---|---|
| `init` | `yman: init` (empty root commit, only when `refs/yman/local` does not exist yet), then `yman: init (<scheme>)` |
| `add` | `task({id}): add "{title}"` |
| `edit` | `task({id}): edit` |
| `set`, `start`, `done`, `move`, `cancel`, `reopen`, `prio` | `task({id}): set {pairs}` |
| `rm` | `task({id}): remove "{title}"` |
| `attach` | `task({id}): attach {name}[, {name}…]` |
| `detach` | `task({id}): detach {name}` |
| `comment` | `task({id}): comment` |
| `decide` | `task({id}): decide` |
| `tags rename` | `yman: tags rename {old} -> {new} ({n} tasks)` |
| `tags rm` | `yman: tags remove {tag} ({n} tasks)` |
| `state set` | `yman: state` |
| `sync` snapshot | `yman: snapshot local changes` |
| `sync` renumber | `yman: renumber 2->3, 7->8 (sync collision)` |
| `sync` merge | `yman: merge origin refs/tasks/main` |

In both `tags` subjects `{n} tasks` is `1 task` when there is exactly one.

`{title}` has `"` replaced by `'`. `{pairs}` is space-joined, e.g.
`status=todo->doing priority=5->2 title tags=+ui,-auth comment` — a changed
title contributes the bare word `title`, a move with no field change
contributes `folder`, list fields contribute `+added,-removed`, a changed
body contributes the bare word `body`, and `-m` contributes the bare word
`comment`.

`Git::commit` treats git's three ways of saying nothing is staged
(`nothing to commit`, `nothing added to commit`, `no changes added to commit`)
as success: re-applying an identical change stages nothing, whatever else is
untracked or unstaged in `.yman`, and the tree already says what the caller
asked for.

## 3. Reading

Every task path yman prints (`added`, `edited`, `show`'s `folder:`,
`attached … -> …`, `note: task folder is now …`, the task paths in `attach`'s
`warning: cannot restore|remove …` lines and every `--json` `dir`) is
relative to `.yman`, the directory `yman git` runs in. The one exception is
[`yman path`](#path), which prints the absolute path so `cd $(yman path 14)`
works anywhere.

### `ls`

`yman list` is an alias: same flags, output and exit codes, in both modes.

Touches no git itself; only the lazy refresh of §1 may, and `--json` may run one `git log` when it
prints a task closed before `closed` was stored (below). Filters, then sorts by
`(priority, status index, id)`, where the status index is the position in
`config.statuses.list`. Ids order as plain numbers first (numerically), then
`prefix-N` ids by prefix and numeric tail, then random ids (`t-` and 2 to 16
lowercase hex digits holding a letter or starting with `0`) by their hex, then
everything else lexically. A random id of decimal digits only and no leading
zero (`t-1234`) cannot be told from an author id whose prefix is `t`, and
sorts as one.

Default filtering hides tasks in any **terminal** status — `statuses.terminal`,
or the done status when that key is unset; `-a` includes them, and naming one
with `-s` includes it too. `-t` requires **all** the tags given, compared
lowercase on both sides — the tag yman writes is lowercase anyway, and one
written into `m.yml` by hand is still found. An invalid tag at `-t` is the same
error `add` gives.
`--type TYPE` (repeatable; `bug`, `feature`, `chore`, `epic`) keeps a task whose
type is any of the values; a legacy epic (tag `epic`, no `type` key) matches
`--type epic`, while `-t epic` finds only tasks that still carry the tag, which
the next write of a task replaces with `type: epic`.
`--assignee WHO` keeps one assignee (the value is trimmed, and blank or `-`
keeps the unassigned, the rule `add -a` uses, which includes an `m.yml` value
that is blank or `-`), `-p N` one
priority, `--related ID` the tasks whose own `related` list carries that id
(exactly as `--relate` wrote it; never the task itself, the rule `show`'s
`related by:` and `plan` use; an id nothing relates to is an empty listing,
not a warning), and `-q TEXT` the tasks whose title or body contains the text,
compared lowercase; all of these AND together with the status and tag
filters. `-n N` keeps the first N task rows **after** sorting. None of the
filters touches git or reads anything `ls` did not already read. Broken folders
are listed after the tasks regardless of filters and of `-n`, so a tracker with
a broken folder can print more than N rows. Column headers are printed only
when stdout is a terminal. Trailing empty columns are omitted, and zero counts
render blank rather than `0`.

`-l` prints each task's body under its row, every line indented by four spaces
and blank lines left empty, so a row is still the only line starting in column
0. A task with no body gets no extra lines. The body is the one `ls` already
read for `-q`, so `-l` costs no git either. `--json` is the one exception, for a
closed task without a stored `closed` key: see `closed_at` below.

`--json` emits one object per task —
`{id, priority, status, title, type, tags, assignee, links, related, created, updated, closed_at, attachments, comments, dir}` —
and `{id, dir, error}` for broken folders, `id` parsed from the folder name.
`closed_at` is when the task last entered a terminal status, an RFC 3339 string, or `null` for a
task whose status is not terminal; [storage.md](storage.md#myml) says where the value comes from.
Text `ls` never needs it. With `-l` each task object also carries `body`, the same trimmed text `show --json` gives; without it the key is
absent. `dir` is relative to `.yman` and names the status directory for a closed task (`done/5.1.fix-login`). `attachments` and
`comments` are counts here, not lists, and the attachment count comes from
`m.yml` alone: an entry whose file has been deleted outside yman still counts,
because `ls` stats nothing under `f/`. Use `show` to see which one is gone. The
writer is `src/json.rs`: the escaping is hand-rolled and there is no
`serde_json` dependency. The `comments` count reads each `d.md` as `show`
does: invalid UTF-8 is counted with U+FFFD and a warning on stderr, an
unreadable file counts as 0 with a warning, and only a missing `d.md` is
silently 0.

In cloud mode `ls` sends one `POST /api/tasks/list`, a read, with `project` and the flags in a JSON
body (`statuses`, `tags`, `types`, `assignee`, `priority`, `related`, `q`, `all`, `limit`, `long`),
and the server filters, sorts and limits (cloud §9.3). `-t` is still checked here first, so an
invalid tag is the git-mode error before any request. An unknown `-s` status is refused by the
server, since only it knows the project's statuses, and `yman` words the refusal
([errors.md](errors.md#cloud-refusals)). There are no broken-folder rows. Text and `--json` print
through the git printers, with the same columns, keys and order.

### `show`

`yman show <id>... [-n N] [--json]` takes several ids. Text prints each task
as for one id, in the given order, blocks separated by one empty line.
`--json` prints the object for one id and an array for two or more. A repeated
id prints once. At the first missing id the tasks before it are printed, then
`task <id> not found` and exit 4.

Prints the header block (`priority: <p>   status: <s>   type: <t>   assignee: <a>   tags: <tags>`), then the body, then `attachments` and `discussion`. The
`created: ...   updated: ...` line of a closed task ends with `   closed: <time>`.
Several ids resolve `closed_at` together, so a history walk (storage.md) runs at most once.
Empty sections are omitted entirely, including `links`, `related` and
`related by`. A task with readable decisions (see [`decisions`](#decisions))
gets a `decisions: <n>` line right before `folder:`; at 0 the line is absent.

A `d.md` that is not valid UTF-8 is shown with U+FFFD for the bad bytes and a
warning on stderr; one that exists but cannot be read counts as no discussion,
also with a warning. Only a missing `d.md` is silently empty. `decisions.md` is
read the same way for the `decisions:` count and raises the same three
warnings as [`decisions`](#decisions).

`related by:` is the other end of the one-way `related` field: the ids of
every task whose `related` carries this one, in id order, closed tasks
included. It is computed by reading every `m.yml` in the tracker — the one
place `show` pays for a full scan — and is never stored. A broken folder
cannot relate to anything and is skipped, as in `rm`.

An attachment whose file is gone — deleted outside yman, since `detach` takes
the entry with it — is still listed, with ` (missing)` after the
`(added … by …)` parenthesis. The test is a plain existence check on
`f/<name>`, one per attachment and only in `show`; it never errors and never
rewrites `m.yml`. `detach` drops such an entry as usual (§4).

The discussion is shown in timestamp order, not file order: `merge=union`
places the other side's lines after ours in a conflicting hunk, so two
comments written concurrently on two clones can sit in `d.md` out of time
order. Only comments whose timestamp parses as RFC 3339 are reordered, among
their own positions; a chunk `d.md` could not parse, and a comment with an
unreadable timestamp, keep their place in the file. Comments from the same
second keep file order. The file itself is never rewritten.

`-n N` keeps only the last N discussion entries after that ordering (a chunk
`d.md` could not parse counts as one) under the header `discussion (last N of M):`; `-n 0`
drops the section. When N is not smaller than the number of entries the
output is identical to the default, header included.

`--json` emits one object —
`{id, priority, status, title, type, tags, assignee, links, related, related_by,
created, updated, closed_at, dir, body, attachments, discussion, discussion_total, decisions}`. `closed_at`
is as in [`ls`](#ls): the time of the last move into a terminal status, or `null`. `attachments` is
`[{name, added, by, missing}]`, where `missing` is the same existence check the
text form marks, always present as `true` or `false`; `discussion` is
`[{ts, author, text}]`, with an
unparsable chunk appearing as `{raw}`; `discussion_total` is the count before
`-n` trimmed anything; `decisions` is the count of readable decisions in
`decisions.md`, always present, `0` when there are none. Unlike the text form nothing is omitted: an empty
section is an empty array and an absent assignee is `null`, so a script never
has to branch on a missing key. `dir` is relative to `.yman`, as in `ls --json`
and as the text form's `folder:` line (`2.1.fix-login`).

In cloud mode `show` asks the server: one `GET /api/tasks/get?task=<id>&project=<KEY>` for one id,
or `GET /api/tasks/get-many`, with one `task` parameter per id and `project`, for several, at most
100 ids per request and one further request for each remaining batch in order (cloud §6.1, api
§8.5). `-n N` travels as `comments_last=N`, for the single-id and the `ids` form alike. At the first
id the answer lists as missing the tasks before it are printed, then `task <id> not found`, exit 4;
a later batch is not requested. A repeated id, or two spellings of one task, print once. The actor
names — `assignee`, a comment's author and an attachment's `by` — come from one
`GET /api/actors/list?disabled=true` when a detail carries a uuid: the handle is printed, else the
raw name the server kept, else `-`. The `decisions:` line and `decisions` in `--json` are the
server's `decision_total`, 0 when an older server sends none; at 0 the text has no such line. As
cloud §5 lists, there is no ` (missing)` mark, and `missing` of each JSON attachment is always
`false`.

### `plan`

`plan <id>` reads a plan in one call: the task, how far its steps have got,
and what is left. A step is any task whose `related` carries the id — the set
`ls --related <id>` filters and `show`'s `related by:` lists. It is built from
the same single read of every `m.yml` that `show` makes; broken folders are
skipped.

    30  Ship sync v2
    status: doing   steps: 7   todo 2, doing 1, blocked 1, done 3
    2  32  todo     Rewrite merge driver
    3  34  blocked  Drop old ref            waits on 32

The second line counts **every** step, closed ones included, per status in
`statuses.list` order; a status the config does not list comes last, and a
zero count is left out. With no steps it reads `steps: 0` and no rows follow.
Rows are the open steps, sorted as `ls` sorts (`P ID STATUS TITLE`, no header
line); `-a` adds the closed ones and `-n N` keeps the first N after sorting.
A step in status `blocked` gets a last column, `waits on <ids>`: the tasks in
its own `related` that exist here, are open, and are not epics (type `epic`) — so
the epic a step belongs to never reads as something it waits on. `-l` prints
each step's body under its row, indented as in `ls -l`.

`--json` emits one object —
`{id, priority, status, title, counts, steps}`, where `counts` maps each
non-zero status to its number (`{}` when there are no steps) and `steps` is
`[{id, priority, status, title, type, tags, assignee, waits_on, dir}]` in row order;
`waits_on` is `[]` for a step that is not `blocked`, and `-l` adds `body`.
An unknown id is exit 4, as everywhere.

In cloud mode `plan` sends one `GET /api/tasks/plan` with `task` and `project`, plus `all`, `limit`
and `long` when set; the server applies the rule above. `total` is the sum of the counts, so hiding
a closed step does not shrink it. A step of another project prints as `<KEY>-<id>`. When the id
given on the command line now lives in another project, the task prints under its new project and
stderr carries `note: <id> moved to <KEY>-<local id>` before any output; an unknown id is
`task <id> not found`, exit 4.

### `status`

Reports and never changes anything: the local ref and its short head, the
remote ref with `ahead`/`behind` when it has been fetched, the refresh policy,
the autosync setting (the text form names it only when it is not `off`),
whether the hooks are installed (the refresh policy and autosync setting
shown are the ones in effect: an invalid value shows its fallback, with the
warning above on stderr), the number of uncommitted changes under
`.yman`, an unresolved merge with its unmerged files, and the task counts per
configured status. A merge driver that is not set (or empty), or whose program
does not exist or is not executable, is reported on stderr as `warning: merge
driver merge.ymanmeta.driver is not set; run: yman init` or `warning: merge
driver merge.ymanmeta.driver runs <program>, which does not exist; run: yman
init` (`which is not executable` for a file without the exec bit). A program
written with a leading `~`, `$` or `"`, or as a relative path, is not judged:
git's shell resolves those differently from `yman`. With the hooks installed
and no `yman` on `PATH` it prints `warning: yman is not on PATH, so the
installed hooks do nothing`.

`--json` emits one object —
`{local: {ref, head}, remote: {ref, fetched, head, ahead, behind, origin}, refresh,
autosync, hooks, worktree: {dirty}, merge: {in_progress, unmerged}, tasks: {by_status,
other, broken}}`. Before the first fetch `fetched` is `false`, `head` is `null`
and both counters are `0`. `origin` is `false` for a local-only tracker, whose
text form prints `remote: none (no "origin"; tasks are local only)` instead of
`not fetched yet`. The per-status counts are nested under `by_status`
so a status named `other` or `broken` cannot collide with the two totals beside
it.

In cloud mode `status` answers from the server instead: three requests
(`GET /api/server/meta`, `GET /api/auth/me`, `GET /api/projects/get?project=<KEY>&counts=true`),
then four lines —

```
backend: cloud  <url>  (server <server version>)
project: <KEY>  <name>
actor:   <handle> (<kind>, token "<token name>")
tasks:   <status> <n>  <status> <n>  ...
```

The actor line drops `, token "<name>"` when the server reports no token. The tasks
line lists the counts per status in `statuses.list` order and appends `other
<n>` when tasks sit in unlisted statuses; there is no `broken` note. `--json`
keeps every git-mode key with a neutral value (`local` and `remote` null,
`refresh` `"manual"`, `autosync` `"off"`, `hooks` false, `worktree.dirty` 0,
`merge.in_progress` false with no unmerged files, `tasks.broken` 0) and adds
`cloud: {url, project, actor, server_version}`. An unreachable server or any
`5xx` answer exits 5 ([errors.md](errors.md#exit-codes)).

### `state`

Prints `.yman/state.md` verbatim: the project state summary an agent wrote with
[`state set`](#state-set). Touches no git. With no summary yet, stdout is empty,
the exit code is 0 and stderr carries
`note: no project state yet; write one with yman state set -m <text>`. Bare
`state` is not mutating, so it still works while a sync merge is unresolved.
There is no `--json`.

In cloud mode `state` reads `state_md` from the server
(`GET /api/projects/state/get?project=<KEY>`) and prints it the same way: the text plus one newline
when it does not end in one. Whitespace-only text counts as no state and prints the note
above. `state set` writes through the server, under [§4](#4-writing).

### `tags`

An inventory of the tags in use: one row per tag with the number of tasks
carrying it, sorted by name. Touches no git, and counts **every** task on disk
— closed ones included, unlike `ls`, because the question is what tags exist,
not what is open. Tags are folded to lowercase before counting, so a hand-written
`UI` lands in the same row as `ui`, and a task that spells one tag two ways
counts once. Column headers follow the `ls` rule: terminal only.

    TAG   N
    auth  1
    ui    3

`--json` emits `[{tag, tasks}]` in the same order. It belongs to the listing:
given with `rename` or `rm` it is a usage error, exit 2. Folders that would not load
are skipped with `warning: skipped <n> unreadable task folder(s): <rels>` on
stderr; `ls` is the command that lists them properly.

`tags rename` and `tags rm` edit the vocabulary itself; they are under
[§4](#4-writing).

In cloud mode `tags` and `tags --json` read the server's folded, sorted counts
(`GET /api/projects/tags/list?project=<KEY>`) and print the same table or array, in the server's order.
`tags rename` and `tags rm` write through the server, under [§4](#4-writing).

### `path`

Prints the absolute folder path and nothing else, so `cd $(yman path 14)` works.
The lazy refresh still runs, silently.

In cloud mode there is no folder: `path` exits 1 with
`no task folder in cloud mode (<full> is at <url>/tasks/<full>)`, where `<full>` is `<KEY>-<id>`
when the id is all ASCII digits and the id as given otherwise.

### `cat`

Writes the file under `f/` to stdout exactly as stored: no newline is added
and nothing is decoded, so a binary comes out byte for byte. The name matches
exactly first, then ignoring case, as `detach` does. It is a reader like
`show`: the lazy refresh runs, and during a pending merge it uses the config
committed at `HEAD`.

In cloud mode `cat` reads the task, resolves the name the same way, and
streams the server's file to stdout with no size limit and a 10-minute
timeout. Nothing is written before the server answers, so a failed lookup
leaves stdout empty; a transfer cut midway leaves a partial file on stdout and
exits 5.

### `log`

`-n` defaults to 20. With an id, the log is limited to the pathspecs
`:(glob)[0-9].<id>.*/**` and `:(glob)**/[0-9].<id>.*/**`. The id is in the folder
name through a priority change, a retitle and a move into or out of a status
directory, so those keep the task's full history without consulting git's
rename detection, and `-n` stops the walk once enough commits are found.
A task removed with `rm` keeps its history: `log <id>` prints it from the same
pathspecs and exits 0; only an id no commit ever touched is
`task <id> not found` (exit 4).
The wrapper matches every other path literally (`--noglob-pathspecs`), and a
`GIT_LITERAL_PATHSPECS` in the environment is removed, so these two patterns
glob whatever the user's setting.

A sync renumber is the one move that changes the id, and `log` reads it from
the commit subject (`yman: renumber 2->3, …`):

- For a task that *arrived* at its id by a renumber, the log continues from
  the renumber's parent under the old id, and `-n` counts across both.
- For a task that *kept* an id another task was renumbered away from, every
  such renumber commit is excluded with `^<commit>`, together with its
  ancestry: the moved task was not in the merge base, so all it did under the
  id is behind the renumber, and none of the kept task's history is. An
  excluded revision makes git walk the whole range before `-n` applies.

In cloud mode `log` answers from the server: with an id, `GET /api/tasks/log` with `task`, `project`
and `limit=<n>`, which alone answers for a task removed with `rm` and carries the commits from
before a conversion; without one, `GET /api/sync/events?project=<KEY>&limit=<min(n, 200)>`, because
there is no project log route. The feed pages with `before=<next>`; `-n 0` sends nothing.
Each line is `<time>  <actor>  <subject>` (two spaces), the time in UTC at
second precision and the actor `-` when the server names none; an entry that
carries a git commit prints `<short hash> <subject>` as git mode does. `-n`
counts printed lines, so the task log re-reads with a doubled `limit` and the
feed reads further pages until `n` lines print or the feed ends. One event is
one line (`set -m` prints a `set` line and a `comment` line), and an event with
no git counterpart (`blocked_by`, the step counts, `parent_id`, `category`,
`closed_at`) prints nothing. The subject follows the commit grammar above, with
the cloud-only rows: a deletion is `remove "<title>"`, an attachment is
`attach <name>` or `detach <name>`, a change of relations is
`related=+2,-3` as in git mode (`<KEY>-<id>` for a task of another project; nothing in the log of a
task that another one starts to wait on), a new decision is `task(<id>): decide` as in git mode and
a deleted one prints nothing (yman 0.14 and 0.15 print the kind itself, `decision.added` or
`decision.deleted`, for both), any other kind of a task event is `task(<id>): <kind>`
(the row's local id, `-` when the event names none and the id it was read under
for the task log), and any other kind without a task is `yman: <kind>`. The
actor list is read only for the uuids a printed line names. An id the server
answered with neither the task nor events is `task <id> not found` (exit 4).

### `decisions`

`yman decisions [--task <id>] [--tail <N>] [--json]` lists the decisions
recorded by [`decide`](#decide). Without `--task` it reads every task folder,
open and closed, a broken one (no `m.yml`) included; with `--task` only that
task (an unknown id is `task <id> not found`, exit 4). The decisions are merged
and sorted by timestamp, stable: equal timestamps keep folder order, then file
order. `--tail N` keeps the last N after sorting; the default is all.

Text prints one block per decision, blocks separated by one empty line, and
nothing at all when there are none (exit 0):

```
2026-12-04T00:42:27Z  1  Ivan  open  -
  decision: use union merge
  why: concurrent writers never conflict
  evidence: measured: two clones, no conflict
```

The first line is `<ts>  <id>  <author>  <result>  <phase>`, with `-` when
no phase was given. `--json` prints one array, `[]` when empty, of
`{id, ts, author, phase, decision, why, evidence_class, evidence, result}`;
`phase` is `null` when it is stored as `-`, every other value is a string.

A `decisions.md` that is not valid UTF-8 is read with U+FFFD for the bad bytes
and a warning on stderr; one that exists but cannot be read counts as no
decisions, also with a warning. A chunk that is not a decision is skipped with
`warning: skipped <n> unreadable chunk(s) in <rel>/decisions.md`, never an
error: `merge=union` and hand edits can leave such chunks (the parse rule is in
[storage.md](storage.md#decisionsmd)). Like `log`, `decisions` runs during a
pending sync merge, on the config committed at `HEAD`.

In cloud mode `decisions` is one `GET /api/tasks/decisions/list` with the
query `project=<KEY>`, plus `task=<id>` for `--task` and `tail=<n>` for
`--tail`. The text and `--json` output are git mode's. The records print in
the server's order, never sorted again; the server applies `--tail`. Times are
cut to whole seconds. The author is named as in cloud [`show`](#show): the
handle of the actor, else the raw name the server kept, else `-`. A task of
another project prints as `<KEY>-<local id>`, and when the task named by
`--task` moved, `note: <id> moved to <new>` goes to stderr (only when there is a
record to take the new id from). An empty `--task` is `task  not found`, exit
4, before any request. A server without the route answers `route
/api/tasks/decisions/list not found`, exit 1.

### `guide`

Prints [agents.md](agents.md) — the short manual for scripts and agents — to
stdout, byte for byte, via `include_str!`. Needs no repository. The top-level
`yman --help` ends by pointing at it; the per-command help pages do not.

### `completions`

`yman completions <bash|zsh|fish|elvish|powershell>` prints a completion
script for that shell to stdout, generated by `clap_complete` from the same
`src/cli.rs` definition the binary parses with, so it cannot drift from the
CLI. The hidden `merge-driver` is left out. An unknown shell is a usage error,
exit 2. Needs no repository.

### `man`

`yman man` prints the `yman(1)` page in roff to stdout, generated by
`clap_mangen` from the same definition; its SUBCOMMANDS section refers to
`yman-<name>(1)`. `yman man --dir <DIR>` creates `DIR` if needed and writes
`yman.1` plus one page per visible subcommand, nested ones included
(`yman-tags-rename.1`), and prints nothing. Needs no repository.

## 4. Writing

### `init`

Creates the tracker: the ref, the `.yman` worktree, the repository
configuration and the first commits. Its flags, what it changes and the
local-only case are specified in [setup.md §2](setup.md#2-yman-init) and
[setup.md §3](setup.md#3-what-init-changes).

In cloud mode `init` creates nothing, on the server or in git or on disk. It makes the same three
requests as `status` — `GET /api/server/meta`, `GET /api/auth/me` and
`GET /api/projects/get?project=<KEY>&counts=true`, in that order — and only after all three succeed prints
this summary on stdout:

```text
initialized cloud tracker
  server:   <url>  (<server_version>)
  project:  <KEY>  <name>
  actor:    <handle>
  tasks:    <N> open
```

`<N>` is the number of open tasks: the sum of `task_counts` over the project's listed statuses
whose category is neither `done` nor `canceled`. A status without a category counts as open, and a
count for a status the project does not list is not included. The git-mode flags (`--id-scheme`,
`--author`, `--remote`, `--offline`, `--hooks`, `--refresh`, `--autosync`) are accepted and
ignored. A failed request prints its error with no summary and keeps its exit code: 1 for
`project_not_found` or `git_project`, 5 when the server is unreachable or answers 5xx.

`yman init --cloud <URL> --project <KEY>` names its cloud target directly and is answered before
backend detection. It runs these checks in order, sending no request and writing nothing until all
pass:

1. the URL must be `https://<host>[:<port>]`, with `http` accepted only for `localhost` and
   `127.0.0.1`; otherwise `invalid --cloud: url "<v>" is not https://<host>[:<port>] (http is
   allowed only for localhost and 127.0.0.1)`;
2. the repository the walk reaches must have no `.yman` entry, a linked work tree's main checkout
   included; otherwise `.yman holds a git-mode tracker; it is converted on the server, not by
   init --cloud`;
3. an existing `.yman.toml` must select `backend = "cloud"` with exactly this URL and project;
   otherwise `<path> already exists and selects another backend, url or project; edit or remove it
   first`. Other keys in the file are allowed.

An identical `.yman.toml` is accepted and left byte for byte: the three reads still run and the
summary still prints, but no note. Otherwise, once the reads succeed, the file is created with
`create_new`:

```toml
backend = "cloud"
url = "<URL>"
project = "<KEY>"
```

Then `note: wrote <path>; commit it so every clone uses cloud mode` follows on stderr. The file
goes to the repository root, or to the current directory outside one; a linked work tree writes
into its own root. `YMAN_URL` and `YMAN_PROJECT` are not consulted. `--cloud` conflicts with the
git-only flags at the clap level (usage error, exit 2), and the server errors are those of plain
cloud `init`. Even a converted clone that still has a left-over `.yman` is refused; plain
`yman init` serves that clone (and warns about the left-over `.yman`).

### `retire`

`yman retire [--cloud <URL> --project <KEY>]` is run once after a server converted a repository's
tracker. It publishes a tombstone `config.toml` ([storage.md](storage.md#tombstone)) to
`refs/tasks/main` of `origin`, so that every old clone stops at `sync` with the `moved to` line. It
needs a server that answers `GET /api/projects/conversion/get`, and a token.

The target is the two flags, which go together and take no empty value (usage error, exit 2), or
else `.yman.toml` with `backend = "cloud"`. `YMAN_URL` and `YMAN_PROJECT` are not read. With
neither: `no .yman.toml here; name the server: yman retire --cloud <URL> --project <KEY>`, exit 1.
A `.yman` work tree is not needed, and one left over prints no warning.

In order, stopping at the first failure:

1. the repository and its `origin`; without one, `no "origin" remote; retire publishes to origin`;
2. the token;
3. the server's answer: the converted commit (40 hex digits) and `moved_to` for this project.
   Anything else is `unexpected answer from <url>; …`. A project that was not converted is
   `project <KEY> was not converted from git; nothing to retire`;
4. `git ls-remote origin refs/tasks/main`, then a fetch of it that moves no ref and does not write
   `FETCH_HEAD`;
5. the comparison. The head is the converted commit: go on. It is the tombstone already (one parent,
   the converted commit, and a `config.toml` that names this `moved_to`):
   `<KEY> is retired already: refs/tasks/main points clones to <URL>`, exit 0, nothing pushed.
   Anything else, a tombstone with another address included, is refused with the commits the server
   does not have, and nothing is pushed;
6. a commit whose only parent is the converted commit and whose only change is `config.toml`:
   `version = 0` with `moved_to` below it, the rest byte for byte;
7. a plain `git push` of it, with `--no-follow-tags`. It is never forced and runs no hooks, so
   origin accepts it only while `refs/tasks/main` is the converted commit or an older one. A push
   that succeeds moves `refs/yman/remote`;
8. after every push the head is read and compared again, and only it says what happened: a push may
   go to another address than the fetch reads (`pushurl`, `pushInsteadOf`), and a push may land and
   the connection still drop. The tombstone there prints
   `retired <KEY>: refs/tasks/main now points clones to <URL>`, exit 0. The converted commit still
   there is exit 1: when the two addresses of `origin` differ, the line says that `origin` pushes to
   another address than it fetches from; when they are equal, it says to run `yman retire` again.

Every git call of `retire` ignores replacement objects (`git replace`), so the tombstone is built on
the commit itself.

`.yman`, `refs/yman/local`, the index, `FETCH_HEAD` and an open sync merge are left as they are.
Commits of this clone that were never pushed, and uncommitted changes in `.yman`, are not on the
server: `retire` names them in a warning and exits 0.

**When the head is not the converted commit.** An old clone pushed after the conversion. `retire`
has no switch to override this; a person does the following, in order:

1. enter the changes of the listed commits on the server by hand;
2. keep the extra commits: `git push origin <head>:refs/heads/yman-before-retire`;
3. put the ref back:
   `git push --force-with-lease=refs/tasks/main:<head> origin <converted>:refs/tasks/main`;
4. run `yman retire` again.

`<head>` and `<converted>` are the two hashes of the refusal. Step 3 removes the listed commits
from `refs/tasks/main`, which is why it is done by a person and never by `yman`.

### `add`

Mints an id (see [storage.md §8](storage.md#8-id-schemes)), validates the status
against the config, normalizes the tags, dedupes them together with the
`--link`s and `--relate`d ids while keeping their order, then writes `t.md` and
`m.yml` with `created == updated`. A tag is trimmed, lowercased, and refused
when it is empty or carries whitespace, a comma or a control character — the
comma separates the `ls` TAGS column and the flow sequence `m.yml` accepts, and
whitespace makes `-t` unusable without quoting. Tags are checked before the
editor opens, before `--body-file` reads stdin and before an id is minted, so a
typo costs neither an id nor a half-written folder. The status is checked at the
same point. `-t UI -t ui` is one tag.
The title is trimmed and refused, at the same point, when it is empty
(`title must not be empty`) or still contains a control character — a newline,
a carriage return, a tab, an escape, anything `char::is_control` matches, and
also the Unicode line and paragraph separators U+2028 and U+2029, the bidi
controls U+202A-U+202E and U+2066-U+2069 and the invisible marks U+061C,
U+200B, U+200E, U+200F, U+2060-U+2064 and U+FEFF (not ZWNJ or ZWJ) — with
`invalid title "<t>"; titles must not contain line breaks or other control
characters`, `<t>` being the trimmed title with those characters escaped
(`\n`, `\t`, `\u{1b}`, `\u{202e}`). Tags apply the same rule and show a refused
tag escaped the same way. A newline would otherwise leave `t.md` with a one-line
title and the rest as body, and split the commit subject. `set --title` and
every `--sections` heading apply the same rule with the same message.
`-a/--assignee` is trimmed; blank or `-` means unassigned (`-` is the
sentinel `ls --assignee -` uses, so nobody can be assigned under that name).
An assignee, a `--link` or a `--relate`/`--waits-on` value with a character of
that set is refused before anything is written, with
`invalid <kind> "<v>"; <kind>s must not contain line breaks or other control
characters`. `--relate` and
`--waits-on` values are trimmed and a blank one is refused (`related id must
not be empty`); `set` refuses the task's own id, and `add` the id it is about
to mint (every id of a `--sections` run is minted before the first task is
written, so a refusal creates none of them). `--relate` to an id no
folder here carries warns exactly as `set --relate` does, before the id is
minted. `--waits-on ID` (repeatable) is `--relate ID` plus `-s blocked`, and
excludes `-s`; it refuses, before anything else is read, when `blocked` is not
in `statuses.list` (see `set`). `--type TYPE` (once; `bug`, `feature`, `chore`,
`epic`; default `feature`) stores the type in `m.yml`. Without it the task gets
the type its tags give: `add -t epic` creates an epic, stored as `type: epic`
with the tag dropped. With `--type` given, `-t epic` stays a plain tag. A bad
value is a usage error, exit 2. The body comes from `-m`,
or from `--body-file PATH` (`-` reads stdin); the two exclude each other and
`-e`. `--body-file` and `--sections` are read before the lock
([§1](#1-what-runs-before-a-command-body)). With `-e`, the editor also runs
before the lock, on a temp file outside `.yman` named
`yman-add-<pid>-<nanos>-<n>.md` (created exclusively, mode 0600 on unix) that
holds the `t.md` yman would write; the folder is named after the title typed
there, so the placeholder never enters git history. If the editor cannot be
started, exits non-zero or is killed, the temp file is removed and nothing is
created: `editor exited with status N; task not added`. Every later failure —
text that no longer parses or whose title the rule above refuses
(`t.md invalid after edit: <why>; task not added`), a sync merge started
meanwhile, a failed commit — keeps the file and prints
`note: your text is kept in <path>` on stderr before the error. A failed write
or commit also removes the task folder, along with a status directory created
for it (`done/` under an archive config), and the id is not spent.

`--sections PATH` (`-` reads stdin) creates one task per section of a markdown
file instead of one from a title; it excludes the title, `-m`, `--body-file`
and `-e`, and every other flag applies to each task. A line that, after any
leading whitespace, is `#` alone or `#` followed by whitespace opens a section
and is its title, trimmed (the `t.md` heading rule); a leading BOM is skipped;
the body is
everything up to the next such line, with blank lines at either end dropped.
Inside a fenced block — opened by a line starting, after any indentation, with
three or more backticks or `~` (a backtick run whose info string holds a
backtick is text, as in CommonMark; unlike CommonMark, four or more spaces of
indentation do not make it indented code, a deliberate simplification), or by
such a line after one or more list markers, closed only by a run of the same
character at least as long with nothing after it — a `# ` line is body text,
and `##` and deeper headings are always body text. A list marker is `-`, `+`,
`*`, or one to nine digits and `.` or `)`, each followed by a space or tab.
Markers may be nested and indented any amount. A task box `- [ ] `, a quote
`> `, ten digits, or a marker with no space after it are not markers. A block
opened on a list item ends at the first line that is not blank, is indented no
deeper than the item's first marker, and is not the closing fence (a tab
reaches the next multiple of four); a line between the marker and the text of
the item still belongs to the block, and the closing fence may have any
indentation. CRLF
reads like LF. The whole file is read and parsed before the first id is
minted, and these refuse it, `<source>` being the path or `stdin`:

- `<source>: line <n>: text before the first "# " heading` — anything but
  blank lines above the first heading;
- `<source>: line <n>: empty title`;
- `<source>: no "# " heading, so no tasks`;
- `<source>: line <n>: unclosed code fence` — `<n>` is the opening line.

Then every title is checked against the control-character rule above, still
before the first id is minted, so a bad heading anywhere in the file creates
no task at all; the refusal names the title, not a line.

Tasks are then created in file order, one commit and one `added <id>  <dir>`
line each, exactly as separate `add` calls would make them, except that the
history is walked for taken ids once for the whole file rather than per task; the first failure
stops the run with the tasks before it committed. Under the `seq` scheme ids
follow file order, so a plan listed with equal priorities reads in that order;
under the other schemes, order steps with `prio` afterwards.

In cloud mode `add` sends one `POST /api/tasks/create` with `project` and the task's fields, or
`POST /api/tasks/create-from-sections` with `project` and `sections` among them, and prints one
`added <id>  <dir>` line per created task from the answer, so the id is final at
once; a `--sections` file creates all of its tasks in that one request or none of
them. The server splits a `--sections` file by its own rules; a server that
predates the list-item fence fix does not know a code block opened on a list
item. The checks that need no project config — title, tags, links,
assignee, related ids and the whole `--sections` file — run before the
request, with the messages above; the status, whether `--waits-on` has a
blocked role, and the ids `--relate`/`--waits-on` name the server answers.
With `-e`, the editor is resolved before any request, then a temp file named
`yman-add-<pid>-<nanos>-<n>.md` (created exclusively, mode 0600 on unix)
holding the `t.md` git mode would write is opened. A failed editor removes it
with `editor exited with status N; task not added`, as in git mode. Text that does not parse keeps the file: the note
`note: your text is kept in <path>` prints on stderr, then
`t.md invalid after edit: <why>; task not added`. Otherwise the edited title
and body go in the one `POST`; a request failure keeps the file and prints
the note before the error. Apart from the editor, no failure removes it, and
the note prints whenever the file still exists. When `YMAN_ACTOR` is set and names
neither the token actor's handle nor one of its aliases, the first write
prints `warning: YMAN_ACTOR "<v>" ignored in cloud mode; acting as <handle>`
once. A note the server sends prints on stderr as `<level>: <message>`, in
order, after the `added` lines.

### `edit`

Opens `$VISUAL`, else `$EDITOR`, else `vi`, split on whitespace so
`EDITOR="code --wait"` works. The `vi` fallback is taken only when stdin is a
terminal; otherwise the command fails at once with
`no terminal for vi; set $EDITOR, or use yman set <id> --body / --body-file`
rather than leaving a `vi` waiting on a pipe. The same rule covers `add -e`
and `comment -e`, whose messages name `-m / --body-file` and `-m` instead. A
non-zero editor exit aborts and leaves the file alone (under `add -e` and
`comment -e` it removes the temp file instead; see `add` and `comment`).
`edit` holds the lock while its editor is open, so other writers wait for it. While the editor runs, yman ignores SIGINT and SIGQUIT on Unix, so
a Ctrl-C reaches only the editor and is reported as a failed editor run, and the
cleanup under `add` and `comment` still runs; yman killed by another signal
(SIGTERM, SIGKILL), or a power loss, leaves the temp file of `add -e` or
`comment -e` behind. If the file no longer parses, or its title carries a control character
(the rule under `add`), the command fails with
`t.md invalid after edit: <why>; fix the file then run: yman edit <id>`,
commits nothing and **does not revert the user's text**; the next `sync`
snapshots it. When nothing changed, it prints
`no changes` and commits nothing. A changed title re-slugs the folder with
`git mv`.

In cloud mode `edit` reads the task with
`GET /api/tasks/get`, writes `render_md(title, body)` into a temp
file named `yman-edit-<label>-<pid>-<nanos>-<n>.md` — created exclusively, mode
0600 on unix, exactly as under `comment -e`, and opened in the editor by the
same rules. `<label>` is the id with every character other than an ASCII
letter, digit or `-` replaced by `_`, cut to 40 characters. It then parses the
title and body and sends at most one `POST /api/tasks/update` with `task` (the
id as typed), `project` and only what changed: `title` when the cleaned title differs
from the read one, `body_md` (edge newlines trimmed) and `base_rev` (the read
`rev`) when the trimmed body differs. `base_rev` guards only the body, so a
title-only edit carries no revision. Nothing changed prints `no changes` and
sends no update. Otherwise the answer prints `edited <id>  <dir>` (the
server's display id, or `edited <id>` without a folder), or `no changes` when
the server reports `changes: {}`, then the notes on stderr. The temp file is
removed only on success. From the moment it exists, no failure removes it,
and when the file still exists `note: your text is kept in <path>` prints on
stderr before the error, which keeps its exit code: a failed editor
(`editor exited with status N; file left as is`), text that does not parse
(`t.md invalid after edit: <why>`, without git mode's advice), and any request
error. When the body changed on the server after the read, the server refuses
the whole patch and the command fails with
`<id> changed on the server while you were editing`, exit 1, the user's text
left in the file the note names. A task the server moved prints
`note: <id> moved to <KEY>-<local id>` right after the read.

### `claim`

`yman claim <id> [-a <who>] [-m <text>]` takes one task: the start status, the assignee and the
comment in one commit, or nothing at all. `set` and `start` overwrite whatever is there; `claim`
fails when the task is taken.

The assignee is `-a`, trimmed and checked as `set` does, else the actor (see `comment`). A blank or
`-` value is `claim needs an assignee; pass -a <who>`.

A task is taken when its status is the start status, `blocked` or a closed one, or when it is
assigned to somebody else. A started task is refused for its own assignee too, because several
sessions can share one name. The answer is exit 6 and
`task <id> is taken: <status>, assigned to <who>` (or `<status>, unassigned`). There is no
`--force`: `yman set` takes a task over.

With an `origin`:

1. Uncommitted edits in `.yman` are snapshotted, then what origin has is fetched and merged, as
   `sync --no-push` does. A conflict is exit 3: the merge stays in progress, nothing is claimed.
2. When that merge gave the id to somebody else's task, `claim` stops with
   `nothing claimed: task <old> is now <new>; run: yman claim <new>`.
3. The task is checked, then the claim is committed and pushed, whatever `yman.autosync` says. Other
   unpushed task commits go with it. stderr carries `note: pushed N task commit(s)`, and a
   configured mirror is poked as after `sync`.
4. When origin moved in between, the push is rejected, the claim commit is dropped and step 1 runs
   again, three attempts in all; then `nothing claimed: origin keeps moving; retry yman claim <id>`.
   Any other failed push also drops the commit: `nothing claimed: push failed`. An origin that
   cannot be reached is `nothing claimed: fetch failed`. All three are exit 1.

Without an `origin` only this clone is checked, under its lock.

What it does not guarantee: `set`, `start` and versions without `claim` still overwrite a claim; a
claim never expires (`yman set <id> --status todo --no-assignee` frees one); when the connection
breaks during the push, origin may have accepted the claim that was dropped here, which the next
`sync` shows; and a `claim` killed during the push leaves its commit unpublished, for the next `sync`
to push.

In cloud mode `claim` is one request, `POST /api/tasks/claim`, with the id, the project and the `-m`
comment. The task goes to the token's actor, so `-a` is refused before any request, exit 1:
`claim takes no -a in cloud mode, the task goes to the token's actor; run: yman claim <id>`.
Success prints the change lines of git mode; the assignee is the handle the server answers with, or
its id when the answer carries none. A taken task is exit 6 and the same line as in git mode,
`task <id> is taken: <status>, assigned to <who>` or `task <id> is taken: <status>, unassigned`.
What counts as taken differs: git mode knows only the start status, `blocked` and closed ones, the
server refuses every status of the category `started`. A retry inside the call reuses its
`Idempotency-Key`, so it never claims twice. After exit 5 the claim may have been applied, and a new
`yman claim` would then exit 6 naming the caller, so read the task first.

### `set` (and `start`, `done`, `move`, `cancel`, `reopen`, `prio`)

`yman close` is an alias of `done`: same arguments, output and exit codes, in both modes.

At least one flag is required, enforced by the argument parser. Changes are
applied in memory first, then:

1. A changed priority, slug, **or terminal boundary** renames or moves the
   folder with `git mv`. Crossing the boundary also prints
   `note: task folder is now <rel>` on stderr — stdout stays data, but someone
   who had `cd`'d into the folder needs to hear that it moved.
2. `updated` is touched; `m.yml` is rewritten; `t.md` too when the title or
   the body moved. With `-m`, the text is appended to `d.md` exactly as
   `comment` would, with the same actor.
3. One commit, one printed line per change (`14: status todo -> doing`,
   `14: commented`).

List fields (`--tag/--untag`, `--link/--unlink`, `--relate/--unrelate`) are set
semantics with insertion order preserved: adding a value already present is not
a change, and removing one that was never there is quietly accepted. Both
`--tag` and `--untag` normalize their values the way `add` does, and both refuse
an invalid one — nothing yman wrote can look like that, so such a value is a
typo rather than something waiting to be removed. `--title` is trimmed and
refused exactly as `add` refuses a title — empty, or carrying a control
character — before anything is written. `-a/--assignee` is trimmed the same
way `add` trims it, and a blank or `-` value clears the assignee like
`--no-assignee`. An assignee, `--link` or `--relate` value is refused as `add`
refuses it, while `--no-assignee`, `--unlink` and `--unrelate` still remove a
value already stored, whatever it holds. `--type TYPE` (once) sets the
type: a value equal to the current one is no change, otherwise the change token
is `type=<old>-><new>` and the line `14: type feature -> epic`. Setting the type
of a task that has no `type` key also drops its `epic` tags (the marker moves
into the field); it applies before `--tag`, so `--type bug --tag epic` keeps
`epic` as a plain tag. `edit` takes no `--type`. When
nothing at all changed, `set` prints `no changes` and commits nothing. `-m`
always counts as a change; an empty message is the `empty comment` error.

`--relate` to an id no folder here carries prints
`warning: task <id> does not exist here; relating anyway` on stderr and commits
regardless. It is not a refusal because a concurrent `add` on another clone can
legitimately race it, and the id becomes real the moment that clone's work
arrives. Re-adding an id the task already relates to is not a change and warns
about nothing.

`--waits-on ID` (repeatable) says the task waits on another: it is `--relate
ID` plus `--status blocked`, in the same commit and with the same printed
lines, and the argument parser refuses it together with `--status`. `blocked`
is a status name, not a config role; when `statuses.list` lacks it the flag
fails with `--waits-on needs a "blocked" status; add it to statuses.list in
.yman/config.toml` before anything is written.

`related` is **one-way**: relating 1 to 2 says nothing about 2. yman maintains
the field in exactly three places — here, the renumber rewrite in §6, and `rm`
below — and nowhere else. In particular, an id written into the prose of `t.md`
or `d.md` is text; it is never checked and never rewritten.

`--body TEXT` and `--body-file PATH` (`-` for stdin) replace the body of
`t.md`; they exclude each other. The comparison ignores leading and trailing
newlines, as `t.md` is rendered that way, so re-applying the same text is
`no changes`. `--body ""` clears the body. The line is `<id>: body updated`
and the token `body`; a body change alone never renames the folder. A source
that cannot be read fails with `cannot read <path>: <why>` before anything is
written. `--body-file` is read before the lock, after the checks that can refuse
the command ([§1](#1-what-runs-before-a-command-body)).

`start` and `done` resolve to `statuses.start` and `statuses.done`, falling back
to `list[1]` and `list.last()` when those are unset.

The folder's location is recomputed on every `set`, before the "nothing
changed" exit. Setting a task's status to the one it already has therefore
relocates a task that is in the wrong place — a hand edit, a resolved merge, or
a repository that raised its version with closed tasks already on disk — and
reports it as `folder <old> -> <new>`, with `folder` as the commit-subject
token. There is no separate repair command.

In cloud mode `set` sends one `POST /api/tasks/update` with `task`, `project` and the changed
fields, and prints the change lines git mode would print, built from the answer's `changes`: one
`[old, new]` pair per changed field, so `<id>: status todo -> doing` and `<id>: tags +a -b` read the
same, and `no changes` when `changes` is `{}`. The
status is checked by the server, which knows the project's list. A task the
server answered from another project prints as `<KEY>-<id>`, with
`note: <id> moved to <KEY>-<id>` on stderr. The server's `folder_moved` note
(`note: task folder is now <dir>`) and the notes after a close print on stderr
after the lines, as in git mode. `--relate` and `--waits-on` naming an id that
does not exist are exit 4, where git mode only warns. With `-a` or
`--no-assignee` one `GET /api/actors/list?disabled=true` names the assignee a `changes`
entry reports, before the patch. The checks that need no project config — the
empty id, title, assignee, tags, links, related ids, `--body-file` and a blank
`-m` — run before the request, and a failed request applies nothing.

The remaining verbs are `set --status` with the status looked up for you:

| Command | Status | When it refuses |
|---|---|---|
| `move <id>... <status>` | the one you name | unknown status, as for `set` |
| `cancel <id>...` | `statuses.cancel` (`cancelled` in the config `init` writes) | the key is unset, which includes every version 1 config |
| `reopen <id>...` | `statuses.default` | the task is not in a terminal status |

Every verb, and `prio <id>... <0-9>`, takes several ids and `-m <text>` like
`set`. Ids are processed in the order given, one commit each, printing the
same lines `set` would. The first failure stops the run with that error; the
tasks before it are already committed, and what their closes freed is reported
(below) before the error. `set`, `edit`, `show`, `plan`, `path`, `cat`, `rm`,
`attach`, `detach`, `decide` and `comment` take exactly one id, and `log` at most one.

In cloud mode one id is one request: `start`, `done`, `cancel` and `reopen` send
`POST /api/tasks/<verb>`, while `move` and `prio` send a plain `POST /api/tasks/update` with
`status` or `priority`; the body names `task` and `project`, and `comment` under `-m`. Several ids
are one `POST /api/tasks/bulk` with `project`, `tasks`, `atomic: false` and `comment` under `-m`,
carrying the verb as `op` or, for `move` and `prio`, `op: "set"` with its fields under `set`. The
change lines of the applied ids print in request order, then the server's notes, then the error of
the id that stopped the run, with git mode's exit codes. The server checks the cancel status, the
reopen and the status name, and `yman` words those refusals
([errors.md](errors.md#cloud-refusals)). An empty id or a blank `-m` is refused before any request,
for every id at once.

`cancel` has no fallback on purpose: picking one of several closed statuses by
position is the guesswork the named roles exist to remove.

**What a close changed.** When `set` or a verb moves a task from an open
status into a terminal one, yman reads every task once more and reports on
stderr, after the last id of the call (so `done 32 33` judges a task waiting
on both after both closed) — or, when an id fails, after the last one that
completed (`done 32 99` reports what closing 32 freed, then fails on 99).
Exit status and stdout are unaffected. If the tasks cannot be read back,
`warning: committed, but could not read the tasks it affects: <why>` replaces the
report and the exit code stays 0: the change is already committed.

- A closed epic (type `epic`) that open tasks still relate to gets
  `warning: <id> closed with open tasks relating to it: <ids>` (id order).
  The close is already committed; the warning is there so a plan is not
  closed by accident with work left. Closing it frees nothing: its steps
  relate to it as a container, not a blocker.
- Otherwise, a task in status `blocked` whose `related` carries a closed id,
  and which now relates to nothing open except epics, gets
  `note: <id> no longer waits on anything open: yman move <id> <default
  status>`, one per task in id order. Nothing is moved. A task that also
  relates to a task folder that does not load and is not under a closed status
  directory gets no note: the close prints
  `warning: skipped N unreadable task folder(s): <rels>` naming that folder
  instead, before the notes, sorted and deduplicated across the call. A broken
  folder under a closed status directory such as `done/` counts as closed, so
  it holds nothing back.

A follow-up that relates to an ordinary task is not a step and is never
reported. A `set` that changes nothing, or that leaves the task closed,
reports nothing.

### `tags rename` / `tags rm`

The two edits that only make sense across every task at once. Both normalize
their arguments the way `add` does, match stored tags folded, and touch only
`m.yml` — a tag never names the folder, so nothing is renamed or moved.

`tags rename <old> <new>` replaces `old` in place, keeping its position in the
list; a task carrying `old` in several spellings (`UI` and `ui`, by hand) ends
with `new` once, where the first was. A task already carrying `new` loses `old`
rather than gaining a duplicate,
so its line reads `<id>: tags -<old>` where the others read
`<id>: tags +<new> -<old>`. `old` and `new` that normalize to the same value is
`no changes`.

`tags rm <tag>` drops it. On a terminal it prompts
`remove tag "<tag>" from <n> tasks? [y/N] ` (`1 task` for one) on stderr — asked only once the count is
known, since confirming a removal without knowing it touches forty tasks is not
consent. Anything but `y`/`Y` aborts. Without a terminal and without `-f` it
refuses with `refusing to remove without -f`, the same wording as `rm`. The
prompt holds no lock, and the answer counts only for the number it showed: when
the tag is on another number of tasks by then, it refuses with
`tag "<tag>" is now on <n> task(s), not <m>; nothing removed, run it again`.
Only the number is compared, not which tasks carry the tag.

Both are **one** commit for every task they touch: renaming a tag is a single
decision, and a half-applied rename would leave the vocabulary in a state
nobody chose. No match is `no changes` and no commit, as in `set`. A folder
that does not load cannot be rewritten either, so it is reported on stderr with
the same `warning: skipped …` the listing prints rather than silently left out
of the count.

In cloud mode each edit is one `POST /api/projects/tags/rename`
(`{project, from, to}`) or `POST /api/projects/tags/remove`
(`{project, tag}`). The command prints git mode's lines, one per changed task in
the server's order: `<id>: tags +<new> -<old>`, `<id>: tags -<old>` for a task
that already carried `new`, and `<id>: tags -<tag>` for a removal. A changed
task without a local id gets no line. When the server changed nothing, the
command prints `no changes`. The pure checks — normalizing both tags, equal
tags, an empty tag — run before any request, with git mode's errors. `tags rm`
without `-f` reads `GET /api/projects/tags/list?project=<KEY>` first, so the
confirmation carries the known count; a tag nobody carries is `no changes` and
sends no write. `-f` skips the read. The printed lines are always the answer's,
which another writer can make differ from the count the prompt showed.

### `state set`

`state set -m <text>` or `state set --body-file <path|->` (`-` reads stdin to
end of file); exactly one of the two, else a usage error, exit 2. The text is
trimmed and written, plus a final newline, over `.yman/state.md` — the whole
file is replaced — and committed as `yman: state`. Blank text is
`empty state`. `--body-file` is read before the lock
([§1](#1-what-runs-before-a-command-body)). The same text again stages nothing and is not an error. Prints
`state updated`. Mutating: refused with exit 3 while a sync merge is unresolved.

In cloud mode `state set` sends one `POST /api/projects/state/update` with
`{project, state_md}`; the trimmed text is sent without the newline that
`state` prints back, so the output matches git mode. Blank text is `empty
state` before any request. The server refuses text over 1 MiB, which prints
`state_md: too_long`, exit 1.

### `rm`

On a terminal, prompts `remove task 14 "Fix login"? [y/N]` on stderr; anything but `y`/`Y`
aborts. Without a terminal and without `-f`, it refuses rather than assume
consent. The prompt holds no lock, and the answer counts only for the title it
showed: a task renamed meanwhile is refused with
`task <id> is now "<new title>", not "<asked title>"; nothing removed, run it
again`, and one removed meanwhile is `task <id> not found`, exit 4.

The removal is staged first: `git rm` refuses a folder with local edits, and that
refusal stops the command before any other task's `related` is rewritten.
Every other task's `related` loses the removed id in the **same commit** as the
removal, so a task that is gone and a reference still naming it are never two
states of the repository anyone can observe. The count goes to stderr as
`note: dropped N reference(s) to <id>`, and is omitted when there was nothing to
drop. A folder that does not load cannot be rewritten, so it is reported with
the same `warning: skipped N unreadable task folder(s): …` the listing prints —
a reference inside one survives the removal.

`git rm` removes only what git tracks, so an ignored file (`.t.md.swp`) or an
untracked one (a note in `f/`) keeps the task folder on disk after the task is
gone. yman removes an empty `f/` and the emptied folder, and when anything else
is left it prints
`warning: <rel> still holds what git does not track, so yman ls lists it as
broken; move out what you need and delete <rel> before the next yman sync`.
The leftover's files are untouched — they can hold unsaved text — and the
folder is not counted as unreadable in the skipped warning. `ls` lists it as
broken until the person deletes the folder; a file that is not ignored would be
committed by the next `sync`. A leftover in an outside directory has no `m.yml`
and is not listed, so there the warning omits `, so yman ls lists it as broken`.

Removing an open task that is not an epic frees its waiters the way
closing it would: after `removed <id>`, a task in status `blocked` that lost
the reference and now relates to nothing open except epics gets
`note: <id> no longer waits on anything open: yman move <id> <default status>`
(see "What a close changed" under `set`). Nothing is moved. Removing a closed
task or an epic frees nothing, as closing one does not. As with a close, if the
tasks cannot be read back the same warning replaces the note and the exit code
stays 0. A waiter that also relates to a broken folder that may be open gets
no note: `rm` has already printed its `warning: skipped` line naming every
broken folder.

In cloud mode `rm` sends one `POST /api/tasks/delete` with `{task, project}`; the answer's
notes print on stderr as `<level>: <message>`, before `removed <id>`, as in git
mode. With `-f`
that is the only request. Without it the task is read first, so a missing id is
`task <id> not found` (exit 4) before the terminal check, and a task the server
moved prints `note: <id> moved to <KEY>-<id>`; the confirmation then runs as
above, and `y` sends the one delete request. `removed <id>` prints the id as given,
even for a task the server moved.

### `attach` / `detach`

Each source must be an existing, readable regular file. `--name` applies to a
single file only, and must not contain a path separator. Every name, given or
taken from the source, must also be portable: no `:` `*` `?` `"` `<` `>` `|`
or control character (the set a title may not carry), no trailing `.` or
space, not empty, not a reserved
device name (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`, any
case, with or without an extension) — the names a Windows checkout cannot
hold. Names compare ignoring case throughout (`a.png` and `A.png` are one
file on macOS and Windows), in the `m.yml` merge driver too, so two clones
attaching one name in two cases conflict on `sync` (exit 3). Two sources
that would land under the same name are refused with `attachment "<name>"
given more than once`, `--force` or not. Every source is checked before any
is copied, so a refusal leaves nothing behind: no file under `f/`, no
`m.yml` entry, no commit. A copy that fails anyway (a full disk) is rolled
back: files already copied are removed, files `--force` was replacing are
restored, and `m.yml`, written only after every copy has landed, is left as
it was. The `by` recorded in `m.yml` is
the actor (see `comment`). An existing attachment of the same
name needs `--force` — an `m.yml` entry, even one whose file is gone, or a file
under `f/`. With `--force` the entry is replaced in place, and a file whose
name differs only in case is removed, so the task keeps one of each. Files over 5 MiB produce a warning, never a refusal. An
attachment listed in `m.yml` whose file is already gone can still be detached —
the entry is simply dropped. `detach` finds the entry ignoring case (an exact
match wins if a task holds both spellings) and removes, reports and commits it
under the name stored in `m.yml`, so `detach 3 A.png` drops an `a.png`. An entry whose `name` a hand edit made something other than a plain file name (`../t.md`, `a/b.png`) is refused. Each copied file is staged with `git add -f`, so a
name matching `.yman/.gitignore` (`*.swp`, `*~`, `.#*`, `*.orig`) is committed
like any other: naming a file to attach overrides the ignore rule. The
`attached <name> -> <path>` lines are printed only after the commit succeeded; a
failed commit puts back `m.yml` and the files and prints nothing on stdout.

In cloud mode the same checks run before any request, then the task is read once
(`GET /api/tasks/get`) for the moved note, the folder and the names already taken; without `--force`
an existing name is refused before any upload. The files go up in one multipart
`POST /api/tasks/attachments/upload` with `task` and `project` in the query (`--force` adds
`replace=true`), one `file` part per source, in argument order, named by its `filename`. Each `attached` line names the attachment the
server answered with and the task's folder; a task the server sends without
one prints `attached <name>`. A body over 1 MiB is checked against the
server's advertised `max_upload_bytes` first, so a file over the limit, or a
set whose body is more than 64 KiB over it, is refused without an upload (the
server may still answer `413` for a request a proxy cut short). There is no
5 MiB warning: a git-mirrored project's server sends its own note instead,
printed like any other. An upload may take up to 10 minutes. `detach` reads the
task, resolves the name as above (exact spelling first, then case-folded) and
sends one `POST /api/tasks/attachments/delete` with `{task, project, name}`,
`name` being the stored one, then
prints `detached <stored name>`.

### `comment`

Text comes from `-m`, or from the editor (`$VISUAL`, else `$EDITOR`) with `-e`
(`-m` and `-e` exclude each other, exit 2), or — when neither is given
and stdin is not a terminal — from stdin, read until end of file. That last
form waits for EOF: a caller whose stdin is an open pipe it never closes (a
harness, a CI step) blocks, so a non-interactive caller passes `-m`, or gives
stdin a definite end (`< note.md`, a pipe from a command that exits,
`< /dev/null`, which is then an empty comment). At a terminal with neither
flag the command fails with `empty comment` without reading. Empty after
trimming is an error.

Under `-e` the editor is resolved first (the rule under `edit`), then handed a
new, empty file in the temp dir (on unix `$TMPDIR`, else `/tmp`) named
`yman-comment-<id>-<pid>-<nanos>-<n>.md`. It is created exclusively, mode 0600
on unix: an existing path, a symlink included, is never opened, truncated or
followed — another name is tried instead. While the editor runs, yman ignores
SIGINT and SIGQUIT on Unix, so a Ctrl-C reaches only the editor and the cleanup
below still runs; yman killed by another signal (SIGTERM, SIGKILL), or a power loss,
leaves the file behind. It is removed after the comment is committed, when the
editor fails (`editor exited with status N; comment not added`) and when the
text is empty. Every later failure (the task removed or a sync merge started
while the editor was open, the entry cannot be written, the commit fails) keeps
it and prints `note: your text is kept in <path>` on stderr before the error,
which keeps its own text and exit code. Ctrl-C while the command waits for the
lock leaves the file without naming it. The editor and stdin are read before
the lock, and the task is loaded again under it, so what others changed in the
task meanwhile stays. Text from stdin is not saved when a later step fails.
Another case that keeps the file is an unreadable text: when the editor's text cannot be read back
(it saved Latin-1, say) the command fails with
`cannot read the comment from <path>: <why>; the file is kept`,
names the file, keeps it and commits nothing. A temp file the editor
removed counts as empty text (`empty comment`). A refused editor creates no
file at all. The author is `$YMAN_ACTOR` (non-empty after trimming), else
`git config user.name`, else `unknown`; line breaks and other control
characters in it become single spaces, so the author is always one line. This
is the display name written into `d.md` only; the git committer is whatever git
resolves. The id prefix of the `author` scheme resolves the other way round,
config first; see [storage.md §8](storage.md).

In cloud mode `comment` sends one `POST
/api/tasks/comments/create` with `{task, project, body_md}`, the text trimmed,
then prints `commented on <id>`. The text comes from `-m` or
from non-terminal stdin as above; blank text is `empty comment` before any
request, so `comment 99 -m " "` is exit 1 even when task 99 does not exist. A
task the server cannot find is `task <id> not found`, exit 4. A comment over
256 KB is refused by the server (`comment is longer than 256 KB`, exit 1); a
request body over 4 MiB is refused earlier, before validation, as
`413 request.payload_too_large` (`payload too large, at most 4194304 bytes`, exit 1).

With `-e`, the task is read first, so an unknown id is `task <id> not found`,
exit 4, before the editor opens; the editor is resolved before that read. It
opens a temp file named `yman-comment-<label>-<pid>-<nanos>-<n>.md` (created
exclusively, mode 0600 on unix), where `<label>` is the id with every character other
than an ASCII letter, digit or `-` replaced by `_`, cut to 40 characters. Git
mode's editor rules apply: a failed editor removes the file with
`editor exited with status N; comment not added`, empty text is
`empty comment`, and unreadable text keeps the file with
`cannot read the comment from <path>: <why>; the file is kept` (no note; the
line names the path). The trimmed text is posted; a request failure keeps the
file and prints `note: your text is kept in <path>` before the error. A
successful comment removes the file.

### `decide`

`yman decide <id> -m <decision> --why <text> --evidence "<class>: <text>"
[--phase <text>] [--result keep|revert|open|done]` appends a decision to the
task's `decisions.md` (format: [storage.md](storage.md#decisionsmd)). `-m`,
`--why` and `--evidence` are required (missing: exit 2). `<class>` is
`measured`, `inferred` or `guess`. `--result` defaults to `open`; `--phase`
defaults to `-` (none). Every value is one line and is stored trimmed: there is
no `-e`, no stdin and no `--body-file`, so the command never waits for input.
Longer reasoning goes into a [`comment`](#comment) or the body. A decision
that belongs to no single task goes on its epic.

It works on open and closed tasks. The author is the one `comment` writes. A
changed result is a new entry; nothing is edited in place. On success it prints
`decided on <id>` and commits `task(<id>): decide`.

A value that is empty after trimming fails with `empty --message`,
`empty --why` or `empty --evidence`; a line break or other control character
fails with `invalid --<flag> value <v>; it must be one line with no control
characters`; a bad class or empty evidence text fails with `invalid evidence
<v>; expected "<class>: <text>" with class measured, inferred or guess` (all
exit 1).

The first `decide` in a tracker whose `.yman/.gitattributes` lacks
`**/decisions.md merge=union` adds the line (creating the file if it is
missing, adding a missing final newline first) and commits it with the
decision, so every clone gets it on sync. `init` does not backfill.

In cloud mode `decide` runs the same checks before any request, then sends one
`POST /api/tasks/decisions/create` with an `Idempotency-Key` and the body
`{task, project, decision, why, evidence_class, evidence, phase, result}`;
`phase` is left out when there is none. It prints `decided on <id>` with the id
as typed, and commits nothing. When a value is wrong and the id is unknown, the
value is reported (exit 1), where git mode reports the id (exit 4). The server
limits `--phase` to 200 characters and the other values to 8,000, in cloud mode
only: `--<flag> is longer than <n> characters`, exit 1. A server without the
route answers `route /api/tasks/decisions/create not found`, exit 1.

## 5. Refresh

`refresh(quiet)` never touches the network. In order:

1. Either ref missing, or both equal → nothing to do.
2. `LOCAL` is not an ancestor of `REMOTE` → skip. Only `yman refresh`
   reports it, as `note: local has unpushed commits; run: yman sync`; the lazy
   path stays silent. `yman status` shows the same situation as
   `ahead N, behind M` with `→ run: yman sync`.
3. Take the clone lock unless this command holds it, without waiting. Busy:
   skip; only `yman refresh` reports it, as
   `note: another yman command in this clone is running, refresh skipped`.
   Taken: steps 1 and 2 are asked again. A filesystem that cannot lock: go
   on. A lock file that cannot be opened is a failure.
4. The worktree is dirty → skip. Only `yman refresh` reports it, as
   `note: .yman has uncommitted changes, refresh skipped`; the lazy path
   stays silent.
5. Otherwise fast-forward (`merge --ff-only`) and report
   `note: refreshed N new commit(s)` unless quiet.

`yman refresh` additionally prints `up to date` when there was nothing to do.

`yman refresh --quiet` where there is no tracker (not in a repository, or
`.yman` missing or not a yman worktree) exits 0 and prints nothing; the hooks
run it in every checkout. Plain `yman refresh` there fails with
`.yman is not initialized; run: yman init`.

In cloud mode `refresh` sends no request: it exits 0 with
`note: cloud mode, nothing to refresh` on stderr. `refresh --quiet` stays silent.

| `yman.refresh` | Effect |
|---|---|
| `lazy` (default) | every non-exempt command fast-forwards first |
| `manual` | only `yman refresh` and `yman sync` move `.yman` |

On the lazy path the policy is consulted between steps 2 and 3, not before
step 1: it can only change the outcome for a repository that is actually
behind, and reading it costs a `git` process. A repository that is up to date
or holds unpushed commits reaches the same answer without it.

### Hooks

`yman hooks install` writes `post-merge` and `post-checkout`, each carrying the
marker line `# yman-hook v1`:

```sh
#!/bin/sh
# yman-hook v1
command -v yman >/dev/null 2>&1 && yman refresh --quiet
exit 0
```

A hook without the marker that already runs `yman refresh` (a non-comment
line containing it) is `chained`: never touched, counted as installed, and
`install` reports `hook <name>: already runs yman refresh`. `remove` deletes a
marked hook only when it is exactly the script above; one the user edited is
left with `hook <name>: edited, left alone` and a note naming its path.
`status` reports `installed`, `chained`, `foreign`, `unreadable` or `absent`.

The script needs `yman` on `PATH`; `install`, `status` and `yman status` warn
with `warning: yman is not on PATH, so the installed hooks do nothing` when it
is not.

The target directory is `core.hooksPath` when set, as git resolves it with
`rev-parse --git-path hooks` (`~/` expanded, a relative value relative to the
toplevel), and the install warning names the resolved path; otherwise
`COMMON/hooks`. An empty
`core.hooksPath` turns git's hooks off, so `install`, `remove` and `status`
refuse with `core.hooksPath is empty, which turns git hooks off; unset it or
point it at a directory`, and `yman status` reports hooks `not installed`; a
whitespace-only value is a directory name like any other and is not trimmed. A hook that exists
**without** the marker is never touched: the command prints the one line to
add and exits non-zero after processing both hooks. A hook yman cannot read —
permission denied, content that is not UTF-8, a dangling symlink — is refused
the same way, since it cannot tell whose it is: `install` prints
`warning: hook <name>: cannot read <path>: <why>; not replacing it` and counts it among
the hooks not installed, and nothing is written through a dangling link. A
symlink to a readable file is judged by its target. `remove` deletes only
marked files (a marked symlink loses the link, not its target); `status`
reports `installed` / `foreign` / `unreadable` / `absent`, and both say why a
hook is `unreadable` with `warning: cannot read <path>: <why>` on stderr. The hooks fire for the user's own `git
pull` and `git checkout` in the project, never for yman's own merges in
`.yman`, which run without hooks (see [§2](#2-commit-messages)).

In cloud mode `hooks status` prints `hooks: not used (cloud mode)` and exits 0.
`hooks install` and `hooks remove` exit 1 with `hooks are not used in cloud mode`.

## 6. Sync

One of two commands that use the network; the other is `init`, which fetches
and pushes unless given `--offline` (see [setup.md §2](setup.md#2-yman-init)).
Preflight runs with `mutating = false`;
`sync` inspects `MERGE_HEAD` itself. Except for `--abort`, it first requires an
`origin`: a local-only tracker (see [setup.md §2](setup.md#2-yman-init)) fails
with `no "origin" remote; tasks are local only. Connect one: yman init --remote <url>`,
exit 1.

In cloud mode `sync` and `sync --no-push` send no request: they print
`synced  pulled 0, pushed 0, renumbered 0   cloud <url> <KEY>` and exit 0.
`sync --continue` and `sync --abort` exit 1 with `no merge in progress`, since
cloud mode keeps no local merge.

### Normal path

1. A merge already in progress → exit 3.
2. A dirty worktree is committed as `yman: snapshot local changes`, reporting
   `snapshotted N local change(s)` on stdout, a summary line like
   `renumbered …` and the final `synced …`, not progress.
3. Fetch `+refs/tasks/main:refs/yman/remote`, with `--no-write-fetch-head`
   so the main repository's `FETCH_HEAD` stays the user's. A stderr mentioning
   `couldn't find remote ref` means origin simply has no tasks yet; if we had a
   `REMOTE` before, it is deleted and the disappearance is reported. Any other
   failure is fatal, with git's stderr passed through.
4. No `REMOTE` → straight to the push. This read is the only one: the merge
   base, the fast-forward, the renumber and the merge all use the commit it
   returned, so a `git fetch` running alongside cannot move them.
5. No merge base → fatal: the histories are unrelated, and the message spells
   out the re-init recipe.
6. `base == remote` → nothing to merge. `base == local` → `merge --ff-only`
   and loads `config.toml` again. If the config the fast-forward brought does
   not load, `sync` exits 1 with `invalid .yman/config.toml: <why>`, or with
   `this tracker moved to <url> (project <KEY>); pull the repository to get
   .yman.toml` when it is a tombstone (see
   [storage.md §7](storage.md#tombstone)); `refs/yman/local` has already
   moved to origin's commit, and no push and no `synced` summary follow.
7. Otherwise **renumber collisions** (below), then
   `merge --no-commit --no-ff --no-edit --no-verify` with
   `merge.directoryRenames=true`. `m.yml`
   goes through the field-wise merge driver
   ([storage.md](storage.md#merging-myml)), so edits to different fields of one
   task settle on their own; anything it cannot settle falls back to the text
   merge. Conflicts print `note: unmerged files:`, then each file indented by
   two spaces, and exit 3; if yman cannot list or record them, it still exits 3,
   with `merge stopped with conflicts, but yman could not list them: <why>`. A
   clean merge stays uncommitted while the merged `config.toml` is loaded and
   the **rejoin**, the **drop** and the duplicate-id check (all below) run on
   it, and is then committed with its `-m` subject. A `config.toml` that does
   not load stops it there, like any failure from that point: the merge stays
   in progress with exit 3, and `sync --continue` reruns the repairs and the
   check. A tombstone among the merged files prints the moved line instead of
   `invalid .yman/config.toml: <why>`.
8. Push, unless `--no-push`: resolve `LOCAL` once and push that commit,
   `<sha>:refs/tasks/main`, with `--porcelain`, and read git's verdict from
   the `refs/tasks/main` line on stdout. Four reasons on a `!` line mean
   origin moved after our fetch — the race: `[rejected] (fetch first)`,
   `[rejected] (non-fast-forward)`, and the two ways receive-pack's own
   compare-and-swap fails because the ref changed between its advertisement
   and its update, `[remote rejected] (incorrect old value provided)` and, for
   a push that creates the ref, `[remote rejected] (reference already
   exists)`. Older git reports both as `failed to update ref`. A race loops back
   to step 3, at most three attempts, then fails with `origin keeps moving`.
   Any other `!` — `pre-receive hook declined`, a protected or denied ref, and
   the ambiguous `failed to update ref` and `failed to lock`, which can mean a
   moved ref but also a server-side fault — is a refusal: it is not retried,
   and fails with `push failed` after git's stderr and its
   `  ! [remote rejected] refs/yman/local -> refs/tasks/main (<reason>)` line.
9. Report `synced  pulled N, pushed N, renumbered N   refs/yman/local @ <sha>`.
10. When `[mirror] poke_url` is set and step 8 pushed at least one commit (never
    with `--no-push`): one `POST` to it with no credential and no body, after
    the `synced` line, using the config as it stands after the sync. A failure
    prints `warning: cannot poke <url>: <why>` and the exit code stays 0; any answer
    but `200` is a failure. A
    build without the `cloud` feature ignores the key.

After a successful push, `REMOTE` is set to the commit that was pushed, so
`status` and `refresh` agree with what origin now holds. A commit another
command made while the push was in flight stays ahead of `REMOTE` and goes
out with the next push.

### Collision renumbering

`seq` and `author` mint the same id on two machines working offline. The side
that is behind moves, because the other side's id is already published.

- Candidates are ids of tasks **created locally since the merge base** that also
  exist on the remote. All three sets are read from folder names in
  `ls-tree -r` — of the base, of `LOCAL` and of `REMOTE`, by the rules of
  [storage.md §5](storage.md#closed-tasks-live-one-level-down) for which folder
  is a task (shadowing aside), so a task-named folder in a person's own
  directory without `m.yml` is not one — and an id created
  locally is one `LOCAL` has that the base does not. Nothing here consults
  git's rename detection: adding a comment or an attachment to an existing task
  does not mint an id, and neither does a retitle or a close, both of which move
  the folder while the id stays in its name.
- The replacement comes from the same scheme, avoiding everything on disk, on
  the remote, and everything ever assigned on either ref. For `author`, the
  original prefix is kept.
- Each rename is a `git mv`, the task's `updated` is touched, and one commit
  covers the batch. Every replacement id is chosen and every task loaded
  before the first move; a failure part-way through the moves resets `.yman`
  to the commit before the renumber and fails with
  `renumber aborted; .yman restored`.
- Each move prints `renumbered {old} -> {new}  (id taken on origin)` once the
  batch is committed.
- `related` references to the old id are rewritten to the new one, in the
  same commit as the moves, and `note: rewrote N reference(s) to renumbered
  ids` reports how many changed. A folder that does not load is left alone.
  The rewrite covers the renumbering clone's own tree, which is the pre-merge
  one, and that is every reference that can mean the moved task: a candidate
  is absent from the merge base, so it never reached origin and no other
  clone has seen it. A reference on the remote side, including one arriving
  in the same merge, names the remote's task, which keeps its id.

### Rejoining a moved folder

A retitle or a close moves a task's folder, and a file the other clone added
under the old name belongs in the new one. `merge.directoryRenames=true` has
git move it — but only when something was also added directly in that folder,
so a first comment's `d.md` follows and an attachment on its own, `f/<name>`,
does not. The merge then succeeds with the task split across two folders.

So after the merge, before it is committed, any folder that shares its id with exactly one folder
carrying an `m.yml`, and has none itself, is emptied into that folder with
`git mv`, printing `note: moved N file(s) left under <old> into <rel>`. A file
whose destination already exists stays put, with
`warning: <path> not moved; <dest> already exists`; the other files still move,
and the merge then stops with
`task <id> is split: <old> holds file(s) <live> already has; keep one copy of each in <live>, delete <old>, then: yman sync --continue  (or: yman sync --abort)`
(exit 3). Keep one copy, delete the old folder, then `--continue`. The moves go
into the merge commit, in a clean merge and under `--continue` alike.

0.16.0 gave some ids out twice, so an id does not always identify a task. Where
the merge base had an id in more than one folder, two folders are the same task
only when `created` in their `m.yml` is equal too, or the receiving one has a
`created` that no folder of that id had in the base, which a person corrected by
hand; an `m.yml` that is missing or does not parse proves nothing. A folder in an outside directory
([storage.md §5](storage.md#closed-tasks-live-one-level-down)) that has no
`m.yml`, or that is shadowed, is joined with another only when `created` is
equal, however often the base had the id, and the base had the `m.yml` of the
folder to be emptied and none in the receiving one. Without
that proof nothing is moved and the pair is not reported as split. A shadowed
folder receives files only when no other folder of the id has an `m.yml`.

### Dropping a removed task's new files

`rm` on one clone and a first comment or an attachment on the same task on
the other merge without a conflict into a folder that holds only the new
files: no `t.md`, no `m.yml`, nothing any command can load. (When the other
side also changed `m.yml`, git raises a modify/delete conflict instead and
the merge stops as usual.) After the merge, a task folder with neither file
whose task the merge base had and one side no longer has, in any folder, is
removed with `git rm`. The task is the one whose `m.yml` the base had in that
folder, told apart as in the rejoin; where the base had none there, it is any
task of that id, and one side must lack them all. An `m.yml` that does not
parse, one whose `created` no folder of that id had in the base, a folder with a `t.md` and no `m.yml`, and any file a side still has in
that very folder, such as a draft `rm` left there, count as the task still
being there. A task created at the same moment under an id the base did not have
may be the same one, renamed as the warning about a hidden task advises: then
the folder stays, with
`warning: <rel> holds N file(s) of a task that may now be <other rel>; move out what you need and delete <rel>`.
The removal prints
`note: dropped <rel>: task <id> was removed on one side; N file(s) added on the other are gone`.
A folder broken by hand, whose task both sides still have, is left alone and
listed as broken. Untracked and ignored files stay on disk, and with them the
folder; one holding nothing tracked at all — what `rm` leaves behind around a
`*.swp` — has nothing to remove from git and is passed over without a note.
The parents compared are the merge commit's own. The removal goes into the
merge commit, in a clean merge and under `--continue` alike. Under
`--continue` the drop never discards what the user touched: a folder whose
tracked file the merge base had (a modify/delete conflict settled by keeping
it), whose staged version is neither side's, or whose file differs from the
index, is not dropped; the sync stops with exit 3 and
`<rel> holds file(s) that are in no commit or that you staged by hand; delete <rel> to let the removal of task <id> win, then: yman sync --continue  (or: yman sync --abort)`.

### `--continue` and `--abort`

Both require a merge in progress.

`--continue` treats a file as unresolved while it still carries conflict
markers — a line starting with `<<<<<<< `, `>>>>>>> ` or `|||||||` (the base
section of `merge.conflictStyle=diff3` and `zdiff3`). A bare `=======` is
ordinary content (a setext heading, a separator) and counts only in a file git
left unmerged that holds more of them than its sides could (theirs plus ours,
minus the base's, never fewer than either side), i.e. a separator left behind. Staging is yman's job, since the message tells the user to edit and
rerun, not to run `git add`. The exception is a conflict git never marked up:
a binary file, a change on one side to what the other deleted, or an `m.yml`
whose merge driver could not run. The file on disk is then simply ours, and
taking it would drop theirs. When the merge stops, yman records in
`WT_GITDIR/YMAN_MARKED` which unmerged files carried markers; an unmerged file
that has both sides' versions (or a base and one side) and is not on that list
stays unmerged until the user stages a version, and `--continue` says so:
`still unmerged: <files>; no markers to remove in <files>, stage the version to keep: yman git checkout --ours|--theirs -- <file> && yman git add <file>`.
`sync` prints git's stderr from the failed merge, so a driver's
`No such file or directory` is not lost. It then checks that `config.toml` loads, that
every task folder the merge touched is marker-free and, if it counts as a task,
still loads, that no
id has two folders, stages
everything, commits with `--no-edit` (through the same commit path as every
other yman commit, so a missing identity gets the same hint), and pushes;
that push then pokes the mirror as in [step 10](#normal-path), unless
`--no-push`, and only when it sent at least one commit. Its
summary counts as `pulled` the commits the merge brought in
(`HEAD..MERGE_HEAD`); `renumbered` is always 0, since any renumber was done,
and printed, by the `sync` that stopped. The marker scan skips symlinks.

The folder list comes from both `HEAD..MERGE_HEAD` and the unmerged paths,
because a rename conflict names paths that survive in neither tree.

### A task closed to two different statuses

Closing one task to `done` on one clone and `cancelled` on another renames it
two ways, and git resolves that by keeping **both** folders. Both load, so
the load check passes, and the duplicate-id check is the only thing between
that state and a pushed task no command can touch afterwards. (When both sides
changed the status through yman, the kept `m.yml` also carries conflict markers
around `status`, and through `updated` when the two `updated` times differ, so
each key between them appears twice; `--continue` refuses with
`still unmerged: <folder>/m.yml` until they are gone, then goes on to the
duplicate-id check. Only a hand `git mv` leaves no marker.) The duplicate-id
check reports

```
duplicate task id 1: cancelled/5.1.fix-login, done/5.1.fix-login; delete one folder, then: yman sync --continue
```

with exit 3, and `sync` names the same pair on stderr when the merge fails:

```
note: task 1 was closed to two different statuses; keep one of cancelled/5.1.fix-login, done/5.1.fix-login
```

When `created` in the two `m.yml` differs, the folders are two tasks that got
one id, and the message advises
`they are different tasks, rename one folder to a free id` in place of
`delete one folder`. When only one of the two has an `m.yml`, it advises
`<rel> has no m.yml, move out what you need and delete it`.

The check runs on every sync merge, clean or resumed, before the merge is
committed. The note fires only for folders that carry the task (`m.yml`) under two
different closed statuses. A file the other side added under a folder this
side retitled or closed can be left behind under the old name while a merge is
stopped; that remnant is not a split close, and `--continue` moves it into the
folder that carries the task.

Delete the folder you do not want, settle the kept `m.yml` if it carries
markers (one value per key, no marker lines), then rerun
`yman sync --continue`.

`--abort` runs `git merge --abort` and reports `merge aborted`. It pushes
nothing, so `--no-push` beside it is a usage error, exit 2, as is `--continue`.

## 7. `git` passthrough

`yman git -- <args>` runs git inside `.yman` with inherited stdio and
propagates the exit code; a git killed by a signal exits `128 + signal`, as a
shell would report it. It deliberately bypasses the `Git` wrapper, so the
user's own flags — including colour — behave normally, and so do the user's
hooks: unlike yman's own calls, a `yman git commit` fires `post-commit`. The
environment is the exception: the repository-local variables the wrapper
strips (`GIT_DIR`, `GIT_WORK_TREE`, the rest of
`git rev-parse --local-env-vars`, and `GIT_NAMESPACE`) are stripped here too,
so `yman git` run from a hook or alias acts on `.yman`, not on the repository
the hook was running for.

In cloud mode there is no git task history, so `git` is refused with
`no task history in git in cloud mode`, exit 1.
