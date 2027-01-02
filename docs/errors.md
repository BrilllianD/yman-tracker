# Errors, exit codes and output streams

Normative, as-built. Companion documents: [storage.md](storage.md),
[commands.md](commands.md).

## Streams

| Stream | Carries |
|---|---|
| stdout | data only — task listings, `show`, `path`, `cat`, `log`, `status`, summaries |
| stderr | `error: `, `warning: `, `note: `, and git's own output when passed through |

This split is a contract, not a style choice: `cd $(yman path 14)` and
`yman ls --json \| jq` must stay usable. Nothing decorative goes to stdout, and
there is no colour anywhere: the `git` calls yman makes have colour pinned off
([storage.md §3](storage.md#3-repository-configuration)) and the argument
parser's colour is switched off, so `--help` and usage errors are plain on a
terminal too. `yman git` is the exception: it is the user's own git, colours
included.

The `rm` and `tags rm` confirmation prompts are on stderr too, since they
are not data. Every stderr line yman writes starts with `error: `,
`warning: `, `note: `, or two spaces when it continues the line above: the
command to add under `note: hook <name> exists; add this line to it:`, each
file under the `note: unmerged files:` that `sync` prints when a merge stops,
git's stderr quoted inside a message (`git <sub> failed: …`,
`warning: refresh failed: …`) and the `  ! [remote rejected] …` line `sync`
prints for a refused push. Two blocks yman does not write itself are
exceptions. Git's own output is printed verbatim above a failure, except that
every push of the tracker (`sync`, `init`, `claim`, autosync) and every network
call of `retire` drop the user part of addresses from it. The argument
parser's message for a usage error (exit 2) starts with `error: `, then
continues, separated by empty lines, with indented `tip:` lines when it has a
suggestion, a `Usage: …` line and `For more information, try '--help'.`

## Exit codes

| Code | Meaning | Produced by |
|---|---|---|
| `0` | success | |
| `1` | error | any `anyhow` error reaching `main` |
| `2` | usage error | the argument parser, before anything runs |
| `3` | a sync merge is unresolved | the `MergePending` marker error |
| `4` | no task has the given id | the `NotFound` marker error, from `task::find` |
| `5` | the server could not be reached or failed (cloud mode only) | the `Unreachable` marker error, from the cloud client |
| `6` | `claim` found the task taken; nothing changed | the `Taken` marker error, from `claim` |

`yman git` is outside this table: it exits with git's own code, which can be
1, 128 or anything else git uses, or `128 + signal` when git was killed, so a
`3`, `4`, `5` or `6` after it means nothing to yman.

A write to a closed pipe is not an error either: `yman ls | head -1` ends
with yman killed by SIGPIPE once `head` has gone, silently, the way git and
coreutils end. A shell reports that as status 141 (128 + 13), and only for the
command on the left of the pipe; command substitution such as
`cd $(yman path 14)` reads everything and never sees it.

Messages that carry code 3, beyond the preflight and merge ones: a `sync`
merge (clean or resumed) that would leave two folders for one id reports
`duplicate task id <id>: <relA>, <relB>; delete one folder, then: yman sync --continue`
(when the two `m.yml` differ in `created`:
`duplicate task id <id>: <relA>, <relB>; they are different tasks, rename one folder to a free id, then: yman sync --continue`;
when only one of them has an `m.yml`:
`duplicate task id <id>: <relA>, <relB>; <rel> has no m.yml, move out what you need and delete it, then: yman sync --continue`),
and one whose rejoin finds the same file in both folders reports
`task <id> is split: <old> holds file(s) <live> already has; keep one copy of each in <live>, delete <old>, then: yman sync --continue  (or: yman sync --abort)`.
A removed task's leftover folder is dropped only when everything tracked in
it came from the merge itself; one holding a file the merge base had (a
modify/delete conflict you settled by keeping it), a staged version that is
neither side's, or an edit in no commit reports
`<rel> holds file(s) that are in no commit or that you staged by hand; delete <rel> to let the removal of task <id> win, then: yman sync --continue  (or: yman sync --abort)`.
Any other failure after a merge started, clean or resumed (a `git mv` that
fails, a `git commit` that fails), ends
`; the merge is still in progress; fix that, then: yman sync --continue  (or: yman sync --abort)`.

Code 4 is only `task <id> not found`; `log <id>` gives it only when git has no
history for the id either, and a removed task's log exits 0. In cloud mode it
gives it only when the server has neither the task nor events for the id. A
folder that exists but is broken or duplicated is a repository problem, not a
missing task, and stays at code 1.
A verb given several ids exits 4 at the first missing one, with the tasks
before it already committed (and, under `yman.autosync = push`, pushed).

Codes 3, 4 and 5 travel as distinct error types (`src/errors.rs`) and are
recognised in `main` by downcasting. Returning the same text as a plain
`anyhow` error would silently degrade it to code 1, which scripts cannot
distinguish from a genuine failure.

Code 5 exists only in cloud mode: git mode never produces it. It means the
server gave no usable answer — a refused, reset, unresolvable or timed-out
connection (retried once), or any `5xx` (never retried). A TLS certificate
failure is code 1, because retrying will not help. Every other server error is
code 1 too.

Every error prints as `error: {message}`, using anyhow's `{:#}` so the whole
context chain is shown.

## Pinned messages

These strings are part of the interface. Several are asserted verbatim in
`tests/cli.rs`; changing one means changing the test and this table in the same
commit.

| Situation | Message |
|---|---|
| not in a repository | `not inside a git repository`, then git's own stderr, each line indented two spaces (`  fatal: this operation must be run in a work tree` in a bare repository, or the `safe.directory` refusal) |
| repository path not UTF-8 | `repository path is not valid UTF-8: <path>`, exit 1, before anything is created |
| `.yman` missing | `.yman is not initialized; run: yman init` |
| `.yman` HEAD wrong | `.yman worktree is not on refs/yman/local; run: yman init` |
| `init` cannot re-attach HEAD without losing work | `.yman HEAD has commits or changes not on refs/yman/local; resolve them with yman git, then rerun: yman init` |
| `.yman` is someone else's directory | `.yman exists and is not a yman worktree; move it aside and rerun` |
| `.yman` is a standalone repo | `.yman is a standalone git repository, not a worktree; move it aside and rerun` |
| ref already checked out | `refs/yman/local is already checked out in another worktree of this repo; only one .yman per clone is supported` |
| the lock file cannot be opened or locked | `cannot lock <path>: <why>` — exit 1; the lazy refresh downgrades it to `warning: refresh failed: cannot lock <path>: <why>` and the command runs |
| unknown task | `task <id> not found` |
| task present but unloadable | `task <id> is broken: <dir>: <why>` |
| duplicate folders for one id | `duplicate task id <id>: <relA>, <relB>` — paths relative to `.yman`, so the two may differ only in their status directory |
| bad status | `unknown status "<s>"; allowed: <list joined by ", ">` — cloud `ls` prints the same line, from the server's refusal |
| bad type | `unknown type "<v>"; allowed: bug, feature, chore, epic` — an `m.yml` value, making the task broken; `--type` with a bad value is a usage error (exit 2): `error: invalid value '<v>' for '--type <TYPE>'` then `  [possible values: bug, feature, chore, epic]` |
| unsupported config version | `invalid .yman/config.toml: unsupported version <n> (this yman understands 1 and 2)` — an integer `version` is checked on the raw file before any other key, so a future version's missing or retyped key does not hide it; a tombstone is still reported as moved (below); a missing or non-integer `version`, or text that is not TOML, gives the typed parse's error |
| a non-string `mirror.poke_url` | `invalid .yman/config.toml: mirror.poke_url must be a string` |
| tracker moved to a server (`config.toml` is a tombstone: `version = 0` and `moved_to = "<url>#<KEY>"`) | `this tracker moved to <url> (project <KEY>); pull the repository to get .yman.toml` — exit 1; `<KEY>` is after the last `#`; from every config load, `init` included (no `is not a yman history` prefix); inside a sync merge it starts the exit 3 message |
| a status role on a version 1 config | `invalid .yman/config.toml: statuses.<key> needs version = 2; bump version in .yman/config.toml` |
| a status role outside the list | `invalid .yman/config.toml: statuses.<start\|done\|cancel> "<s>" is not in statuses.list` |
| a blank `statuses.list` entry | `invalid .yman/config.toml: statuses.list has an empty entry` |
| a `statuses.list` entry with edge whitespace or a control character | `invalid .yman/config.toml: statuses.list entry "<s>" has edge whitespace or a control character` — `<s>` has control characters escaped |
| a repeated `statuses.list` entry | `invalid .yman/config.toml: statuses.list lists "<s>" twice` |
| a terminal entry outside the list | `invalid .yman/config.toml: statuses.terminal entry "<s>" is not in statuses.list` |
| a terminal entry, or the implicit done status, unusable as a directory | `invalid .yman/config.toml: statuses.terminal entry "<s>" is not a usable directory name; use letters, digits, "_" and "-"` — in a version 2 file without `statuses.terminal`, `<s>` is the done status, so the key it names may be missing from the file |
| a repeated terminal entry | `invalid .yman/config.toml: statuses.terminal lists "<s>" twice` |
| terminal entries differing only in case | `invalid .yman/config.toml: statuses.terminal entries "<a>" and "<b>" differ only in case; they would collide on a case-insensitive filesystem` |
| several terminal statuses and no named done | `invalid .yman/config.toml: statuses.terminal lists more than one closed status, so statuses.done must say which one \`yman done\` means` |
| the done status is not terminal | `invalid .yman/config.toml: statuses.done "<s>" is not in statuses.terminal` |
| the cancel status is not terminal | `invalid .yman/config.toml: statuses.cancel "<s>" is not in statuses.terminal` |
| `default` or the start status is terminal | `invalid .yman/config.toml: statuses.terminal must not contain statuses.default "<s>"` / `… must not contain the start status "<s>"` |
| empty title | `title must not be empty` |
| title with a line break or another control character (the Unicode line and paragraph separators U+2028 and U+2029, the bidi controls U+202A-U+202E and U+2066-U+2069 and the invisible marks U+061C, U+200B, U+200E, U+200F, U+2060-U+2064 and U+FEFF count as control characters here; ZWNJ and ZWJ do not) (`add`, `set --title`, each `add --sections` heading, the title left by `add -e` or `edit`; tab included) | `invalid title "<t>"; titles must not contain line breaks or other control characters` — `<t>` is the trimmed title with control characters escaped (`\n`, `\t`, `\u{1b}`); under `add -e` it arrives as `t.md invalid after edit: invalid title …; task not added`, under `edit` as `t.md invalid after edit: invalid title …; fix the file then run: yman edit <id>` |
| empty tag | `tag must not be empty` |
| tag with a separator or a control character (the Unicode line and paragraph separators U+2028 and U+2029, the bidi controls U+202A-U+202E and U+2066-U+2069 and the invisible marks U+061C, U+200B, U+200E, U+200F, U+2060-U+2064 and U+FEFF count as control characters here; ZWNJ and ZWJ do not) | `invalid tag "<t>"; tags must not contain whitespace, commas or control characters` — `<t>` is the trimmed value with control characters escaped |
| assignee, link or related id (`add`, `set`) with a line break or another control character (same set as the title row; `--no-assignee`, `--unlink` and `--unrelate` still remove a stored one) | `invalid <kind> "<v>"; <kind>s must not contain line breaks or other control characters` — `<kind>` is `assignee`, `link` or `related id`; `<v>` is the value escaped like a title and trimmed, except a link, which is shown as given |
| blank `--relate` or `--waits-on` value | `related id must not be empty` |
| `set --relate`, `--waits-on`, or `add --relate`/`--waits-on` naming the id the task has or is about to get | `task <id> cannot relate to itself` |
| `ids.scheme = "random"` with every id of `random_len` taken | `random id space exhausted (random_len = <n>); raise ids.random_len` |
| `seq` or `author` scheme past the largest id | `id space exhausted: <max> is the largest id there can be` |
| unknown attachment | `no attachment "<name>" on task <id>` |
| `cat` of an entry whose file is gone from `f/` | `attachment "<name>" on task <id> has no file` — `<name>` is the stored spelling |
| attachment name already used, ignoring case (an `m.yml` entry or a file under `f/`) | `attachment "<name>" already exists on task <id>; use --force` |
| two sources with the same attachment name | `attachment "<name>" given more than once` |
| `--name` with several files | `--name only works with a single file` |
| attachment source unusable | `cannot attach <path>: <why>` / `… not a regular file` |
| attachment name with a separator, or `.` / `..` | `attachment name "<name>" must not contain a path separator` — `<name>` escaped like the portable-name message |
| `detach` or `cat` of an entry whose hand-edited name is not a plain file name | `task <id> has an attachment named "<name>", which is not a plain file name; edit m.yml by hand` |
| attachment name a Windows checkout cannot hold | `attachment name "<name>" is not portable: <why>` — `<why>` is `contains '<c>'` (one of `:*?"<>\|`), `contains a control character` (the same set as the title row), `ends with '.'`, `ends with a space`, `it is a reserved device name` or `it is empty`; `<name>` has control characters escaped |
| `add` onto an existing folder | `folder already exists: <dir>` |
| empty summary text (`state set`) | `empty state` |
| empty comment (`comment`, or `-m` on `set` and the verbs) | `empty comment` |
| empty value (`decide`) | `empty --message`, `empty --why` or `empty --evidence` — both modes; in cloud mode before any request |
| `decide` value with a line break or other control character | `invalid --<flag> value <v>; it must be one line with no control characters` — `<flag>` is `message`, `why`, `phase` or `evidence`; `<v>` is the value in Rust debug quoting; both modes, in cloud mode before any request |
| `decide` evidence without a class or text | `invalid evidence <v>; expected "<class>: <text>" with class measured, inferred or guess` — `<v>` in Rust debug quoting; both modes, in cloud mode before any request |
| `--body-file` cannot be read | `cannot read <path>: <why>` — `<why>` is the OS error text |
| `cancel` with no cancel status, version 2 config | `no cancel status configured; set statuses.cancel in .yman/config.toml` |
| `cancel` on a version 1 config | `no cancel status configured; version 1 has none: raise version to 2 and set statuses.cancel (see "Opting in to version 2" in docs/storage.md)` |
| `add --sections` text above the first heading | `<source>: line <n>: text before the first "# " heading` — `<source>` is the path, or `stdin` for `-` |
| `add --sections` heading with no title | `<source>: line <n>: empty title` |
| `add --sections` with no heading at all | `<source>: no "# " heading, so no tasks` |
| `add --sections` with a code fence never closed | `<source>: line <n>: unclosed code fence` — `<n>` is the line that opened it |
| `--waits-on` with no `blocked` in `statuses.list` | `--waits-on needs a "blocked" status; add it to statuses.list in .yman/config.toml` |
| `reopen` on an open task | `task <id> is not closed (status "<s>"); closed statuses: <terminal joined by ", ">` |
| `rm` or `tags rm` with no terminal and no `-f` | `refusing to remove without -f` |
| `rm`, and the task's title changed while the prompt was open | `task <id> is now "<new title>", not "<asked title>"; nothing removed, run it again` |
| `tags rm`, and the tag's task count changed while the prompt was open | `tag "<tag>" is now on <n> task(s), not <m>; nothing removed, run it again` — `<n> task(s)` is `1 task` or `2 tasks` |
| editor could not be started | `cannot run editor "<program>": <why>` |
| editor failed during `edit` | `editor exited with status N; file left as is` (or `editor was killed by a signal; …`) |
| editor failed during `add -e` | `editor exited with status N; task not added` (or `editor was killed by a signal; …`) — the temp file is removed, nothing is created; also in cloud mode |
| editor failed during `comment -e` | `editor exited with status N; comment not added` (or `editor was killed by a signal; …`) — the temp file is removed, nothing is committed; also in cloud mode |
| `comment -e` cannot read what the editor saved | `cannot read the comment from <path>: <why>; the file is kept` (`<why>` is the OS error, for example `stream did not contain valid UTF-8`) — the temp file is kept, nothing is committed; also in cloud mode |
| neither `$VISUAL` nor `$EDITOR` set, stdin not a terminal | `no terminal for vi; set $EDITOR, or use <alternative>`: `-m / --body-file` for `add -e`, `-m` for `comment -e`, `yman set <id> --body / --body-file` for `edit` |
| `rm` or `tags rm` prompt declined | `aborted` |
| `t.md` unparsable | `t.md must start with "# Title"` |
| `t.md` unparsable after an edit | `t.md invalid after edit: <why>; fix the file then run: yman edit <id>` |
| `t.md` unparsable after `add -e` | `t.md invalid after edit: <why>; task not added` — nothing is created, the temp file is kept and named by the note |
| cloud `add -e` text that does not parse after the editor | `t.md invalid after edit: <why>; task not added` — exit 1, the file is kept and named by the note |
| cloud `add -e` or `edit` cannot read the temp `t.md` | `t.md invalid after edit: cannot read t.md: <why>` — exit 1; `add -e` appends `; task not added`; both keep the file and print the note naming it |
| invalid config | `invalid .yman/config.toml: <why>` (during a pending merge, only for commands other than `sync` and the read-only commands: `status`, `ls`, `show`, `plan`, `log`, `decisions`, `path`, `cat`, and `state` and `tags` without an action) |
| the history `init` checks out has no loadable `config.toml` | `<source> is not a yman history (missing or invalid config.toml): <why>` — `<source>` is `refs/tasks/main on origin` when `init` adopted origin's tasks, `refs/yman/local` when it found or repaired a local history; except a tombstone, which prints the moved line alone |
| `sync` with no `origin` | `no "origin" remote; tasks are local only. Connect one: yman init --remote <url>` |
| unrelated histories | `task history unrelated to origin refs/tasks/main; re-init from remote:  rm -rf .yman && git update-ref -d refs/yman/local && yman init` |
| author prefix unresolvable | `author prefix unknown; run: git config yman.author <prefix>  (or set YMAN_AUTHOR)` |
| author prefix not a legal id prefix | `author prefix "<p>" from <source> must be letters, digits, "_" or "-"` — `<source>` is `yman.author`, `$YMAN_AUTHOR` or `user.name initials` |
| git identity missing | `git identity missing; run: git config --global user.name "…" && git config --global user.email "…"` |
| git binary absent | `git not found in PATH` |
| any other git failure | `git <subcommand> failed: <stderr>`, each further line of git's stderr indented by two spaces, empty lines dropped |
| push lost the race to a moving origin three times (`sync`) | `origin keeps moving; retry yman sync` |
| a sync renumber failed part-way | `renumber aborted; .yman restored: <why>` — `.yman` is back at the commit before the renumber |
| push rejected while finishing a merge | `origin moved while finishing the merge; run: yman sync` |
| network step failed | `fetch failed` / `push failed` / `merge failed`, with git's stderr printed above; a push origin refused (any rejection but the race, [commands.md](commands.md#6-sync) step 8) also prints git's `  ! [remote rejected] refs/yman/local -> refs/tasks/main (<reason>)` line, and is not retried |
| `init` fetch failed | `fetch failed (see above); use --offline to skip` |
| `init` could not create `.yman` (any `git worktree add` failure but the second-checkout case above) | `git worktree add failed`, with git's stderr printed above |
| `hooks install`, `remove` or `status` with `core.hooksPath` set to the empty string | `core.hooksPath is empty, which turns git hooks off; unset it or point it at a directory` |
| `hooks install` met a hook it does not own | `<n> hook(s) not installed: <names>`, after `note: hook <name> exists; add this line to it:` and the line itself on stderr for each |
| `hooks install` met a hook it cannot read (permission denied, not UTF-8, a dangling symlink) | the same `<n> hook(s) not installed: <names>`, after `warning: hook <name>: cannot read <path>: <why>; not replacing it` on stderr for each; `<why>` is `not valid UTF-8`, `dangling symlink` or the OS error |
| `init --hooks` met a hook it does not own or cannot read | the same lines on stderr, then `warning: <n> hook(s) not installed: <names>`; `init` still prints its summary with `hooks:    not installed` and exits 0 |
| `init` over a fresh `init` that failed part-way (history still only the empty root commit) | `note: finishing an interrupted yman init` on stderr; the rerun completes and exits 0 |
| `init` cannot read or append to `COMMON/info/exclude` | `cannot read <path>: <why>` or `cannot write <path>: <why>` |
| `man --dir` cannot write | `cannot create <dir>: <why>` / `cannot write man pages to <dir>: <why>` |
| `state` or `state set` cannot access `.yman/state.md` | `cannot read <path>: <why>` / `cannot write <path>: <why>`, with the full path of the file |
| `m.yml` merge driver could not fall back | `git merge-file failed`, with git's stderr printed above — reaches the user through git's own merge output |
| `.yman.toml` with an unknown `backend` value | `invalid <path>: unknown backend "<v>"; allowed: git, cloud` |
| `.yman.toml` without `backend` | `invalid <path>: no backend; allowed: git, cloud` |
| `.yman.toml` key that is not a string | `invalid <path>: <key> must be a string` — `<key>` is `backend`, `url` or `project` |
| cloud file without `url` or `project` | `invalid <path>: backend "cloud" needs url` or `invalid <path>: backend "cloud" needs project` — an empty string counts as absent |
| bad `url`, in `.yman.toml`, `YMAN_URL`, `init --cloud` or `retire --cloud` | `invalid <source>: url "<v>" is not https://<host>[:<port>] (http is allowed only for localhost and 127.0.0.1)` — `<source>` is the file path, `YMAN_URL` when the environment supplied the value, or `--cloud` for `init --cloud` and `retire --cloud`; `retire` shows `<v>` without its user part, as `<scheme>://` and what follows the last `@` (only the latter when no scheme starts the value) |
| a configured cloud `url` the client cannot parse when the proxy lookup needs it | `invalid cloud url <url>` — exit 1; `check_url` rejects such a value first, so the line is not reachable through the CLI |
| `.yman.toml` that is not valid TOML | `invalid <path>: <first line of the TOML error>: <message>` — the parser's message trimmed and folded into one line with `; ` |
| `.yman.toml` that cannot be read | `cannot read <path>: <io error>` |
| both `YMAN_URL` and `YMAN_PROJECT` set, no `.yman.toml`, in a repository with `.yman` | `YMAN_URL and YMAN_PROJECT select the cloud backend, but this repository keeps its tasks in git (.yman); unset them, or add a .yman.toml` — exit 1 |
| a cloud configuration in a build without the `cloud` feature (`--no-default-features`) | `this repository keeps its tasks at <url> (project <KEY>), and this yman was built without cloud support; reinstall without --no-default-features: cargo install yman-tracker` — exit 1, every command except `guide`, `completions`, `man`, `merge-driver` and `refresh --quiet`; `init --cloud` and `retire` refuse with the same line, built from their flags |
| cloud `init --cloud` cannot determine the working directory | `cannot read the current directory: <why>` — exit 1, before any local check |
| cloud `init --cloud` in a repository with a `.yman` entry | `.yman holds a git-mode tracker; it is converted on the server, not by init --cloud` — exit 1; any `.yman` entry counts, a plain file or one with no tasks included, and a linked work tree's main checkout is checked too |
| cloud `init --cloud` with a different existing `.yman.toml` | `<path> already exists and selects another backend, url or project; edit or remove it first` — exit 1; `backend`, `url` and `project` must match exactly, and a file with other keys is fine |
| cloud `edit` whose body changed on the server while the editor was open | `<id> changed on the server while you were editing` — exit 1; the server applies nothing, the user's edited text is kept in the temp file named by the preceding note |
| cloud `edit` text that does not parse after the editor | `t.md invalid after edit: <why>` — exit 1, without git mode's `fix the file then run` advice; the file is kept and named by the note |
| an editor command failing after its temp file exists (cloud `edit`, `add -e` and `comment -e`; git mode `add -e` and `comment -e`) | `note: your text is kept in <path>` — stderr, printed before the error, which keeps its own exit code, and only when the file still exists. `edit`: a failed editor, unparsable text, any request error including the 409; `add -e`: unparsable text, any request error; `comment -e`: any request error; git mode `add -e` and `comment -e`: every failure after a good editor exit (the task removed or a sync merge started meanwhile, a failed write or commit). A failed editor under `add -e` or `comment -e` removes the file, so no note prints |
| cloud `path <id>` | `no task folder in cloud mode (<full> is at <url>/tasks/<full>)` — exit 1; `<full>` is `<KEY>-<id>` when the id is all ASCII digits and the id as given otherwise |
| cloud `git <args>` | `no task history in git in cloud mode` — exit 1 |
| cloud `hooks install` or `hooks remove` | `hooks are not used in cloud mode` — exit 1 |
| cloud `claim` with `-a`, any value | `claim takes no -a in cloud mode, the task goes to the token's actor; run: yman claim <id>` — exit 1, before any request; `<id>` as typed |
| `claim` on a task that is started, `blocked`, closed or somebody else's | in both modes, `task <id> is taken: <status>, assigned to <who>` or `task <id> is taken: <status>, unassigned` — exit 6 |
| `claim` with a blank or `-` assignee | `claim needs an assignee; pass -a <who>` |
| `claim` cannot reach origin | `nothing claimed: fetch failed`, with git's stderr printed above |
| `claim` cannot push | `nothing claimed: push failed`, with git's stderr printed above |
| origin moved before each of `claim`'s three pushes | `nothing claimed: origin keeps moving; retry yman claim <id>` |
| the merge `claim` made gave the id to another task | `nothing claimed: task <old> is now <new>; run: yman claim <new>` |
| `claim` could not drop its unpublished commit | `the claim was not published and could not be dropped; run: yman sync: <why>` |
| the cloud server cannot be reached: connection refused, reset or failed, host not found, or a timeout (after the one retry) | `cannot reach <url>: <why>` — exit 5; `<why>` is the transport reason, and names the proxy as `(proxy <host>:<port>)` when one is in use |
| the cloud server answers `413` with a body that is not an error object | `<url> refused the request as too large (413)` — exit 1; with the error object the `request.payload_too_large` row under [Cloud refusals](#cloud-refusals) applies |
| cloud `attach` with a body over 1 MiB and a file over the server's limit | `cannot attach <path>: <len> bytes is over the server's limit of <max> bytes` — exit 1, before any upload; the first such file in argument order is named |
| cloud `attach` with a body more than 64 KiB over the server's limit | `cannot attach these files together: they exceed the server's limit of <max> bytes; attach them one at a time` — exit 1, before any upload |
| a TLS certificate or handshake failure | `cannot reach <url>: <why>` — exit 1 |
| no token in `YMAN_TOKEN` or the credentials file | `no token for <url>; set YMAN_TOKEN or run: yman login` — exit 1, sent before any request |
| the credentials file has a bit of `0o077` set | `<path> is readable by others; run: chmod 600 <path>` — exit 1; Unix only, any of the bits `0o077`, checked before the file is read |
| `yman login` in git mode | `yman login needs cloud mode; git mode uses no token` — exit 1, `--logout` included |
| `yman inbox` in git mode | `yman inbox needs cloud mode; notifications live on the server` — exit 1, every form included (`inbox`, `inbox --all`, `inbox read <id>...`, `inbox read --all`) |
| `yman login` with a blank token on stdin | `empty token` — exit 1, before any request |
| `yman login` cannot read the token from stdin or the terminal prompt | `cannot read the token: <io error>` — exit 1, before any request; stdin that is not UTF-8 is the common case |
| `yman login` cannot place the credentials file | `cannot locate the credentials file; set XDG_CONFIG_HOME or HOME` — exit 1, neither an absolute `XDG_CONFIG_HOME` nor `HOME` is set |
| `yman login` cannot write the credentials file | `cannot write <path>: <io error>` — exit 1; `<path>` is the credentials file |
| the credentials file cannot be read (metadata or read failure other than not-found) | `cannot read <path>: <io error>` — exit 1 |
| the credentials file is not valid TOML | `invalid <path>: <first line of the TOML error>: <message>` — exit 1; the same folded line as `.yman.toml` |
| a credentials entry for the url is not a table, or its `token` is not a string | `invalid <path>: token for <url> must be a string` — exit 1 |
| a `2xx` body the client cannot parse, a `3xx` answer (never followed), or any other non-`2xx` answer that is not an error object and has no row under [Cloud refusals](#cloud-refusals) | `unexpected answer from <url>; the server may be newer than this yman` — exit 1 |

### Cloud refusals

Every cloud command uses the server's `/api/<context>` addresses, where a refusal is a code with
parameters and `yman` words the message. The rows for a server that cannot be reached, a TLS failure,
a `413` without an error object and an answer `yman` cannot parse or a `3xx` are in the table above.
Every text from the server is folded into one line. Reads and writes print the same rows; a bulk
that stops prints the lines of the tasks already changed, then the row for the one that failed, with
its exit code. Exit 1 unless the row says otherwise.

| Answer | Message |
|---|---|
| any `5xx` | `<url> failed (<status>)<tail>` — exit 5; `<tail>` is a second line `  request_id: <rid>` when the answer carries one, else empty |
| `request.unauthenticated`, or `401` without an error object | `not authenticated at <url>; set YMAN_TOKEN or run: yman login` |
| `request.forbidden`, reason `token_projects` | `this token has no access to project <KEY>` |
| `request.forbidden`, reason `level` | `you have <level> access to project <KEY>; this needs <required>` |
| `request.forbidden`, any other reason | `forbidden: <reason>` |
| `request.csrf_failed` | `CSRF check failed` |
| `request.payload_too_large` | `payload too large, at most <max_bytes> bytes` |
| `request.rate_limited` with `retry_after_secs` over 10, or on the second answer | `too many requests to <url>; retry in <retry_after_secs> s` |
| `request.validation_failed` | one `field: reason` line per entry of `errors`; a comment that is too long prints `comment is longer than 256 KB`, a `decide` value that is too long `--<flag> is longer than <n> characters` |
| `request.idempotency_mismatch` | `the idempotency key was used for a different request` |
| `request.client_outdated` | `yman <v> is too old for <url> (needs <minimum> or newer)` |
| `request.route_not_found` and every other `..._not_found` with a kind | `<kind> <id> not found` |
| `request.id_taken` and every other conflict with a field | `<field> conflicts with an existing value` |
| `auth.invalid_credentials` | `wrong e-mail or password, or the link is not valid` |
| `auth.mail_not_configured` | `mail is not configured` |
| `tasks.task_not_found`, or an id in `missing` of `show` with several ids | `task <id> not found` — exit 4; `<id>` is the id of the command for a read of one task and for `claim`, else the one the server names as missing, which for a write may be a `--relate` or `--waits-on` target |
| `tasks.invalid_status` | `unknown status "<status>"; allowed: <a>, <b>` |
| `tasks.sections_invalid` | `sections refused: <reason>` |
| `tasks.relation_invalid` | `relation refused: <reason>` |
| `tasks.body_conflict` | `the body changed after base_rev` |
| `tasks.range_not_satisfiable` | `range not satisfiable, the file has <size> bytes` |
| `tasks.no_cancel_status` | `the project has no cancel status` |
| `tasks.no_blocked_status` | `the project has no blocked status` |
| `tasks.not_closed` | `task status <status> is not closed` |
| `tasks.taken` (`claim`) | `task <id> is taken: <status>, assigned to <who>` or, without an assignee, `task <id> is taken: <status>, unassigned` — exit 6; `<id>` is the id of the command |
| `projects.project_not_found` (also a project the token cannot see) | `no project <KEY> at <url>; check .yman.toml` |
| `projects.project_archived` | `project <KEY> is archived` |
| `projects.status_in_use` | `status <status> is used by <tasks> tasks` |
| `projects.unsupported_in_git_project` | `<field> is not supported in a git project` |
| `projects.git_project` | `project <KEY> is mirrored from git; use git mode in its repository` |
| `projects.conversion_not_found` (`retire`) | `project <KEY> was not converted from git; nothing to retire` |
| `actors.last_admin` | `the change would leave no enabled admin` |
| `repositories.read_only` | `repository is read-only` |
| any other code, or a row above missing its parameter | `<url> refused the request (<code>)`, then a line `  <detail> (request_id: <rid>)` with what the answer carries |

### `retire`

`retire` ([commands.md](commands.md#retire)) exits 0 with one line on stdout, or 1 with its reason on
stderr. Server refusals are the rows above; an unreachable server exits 5. `<head>` and
`<converted>` are full 40-digit hashes, `<URL>` the URL part of `moved_to`.

| Situation | Message |
|---|---|
| the tombstone was pushed (stdout) | `retired <KEY>: refs/tasks/main now points clones to <URL>` |
| the tombstone is there already (stdout, exit 0) | `<KEY> is retired already: refs/tasks/main points clones to <URL>` |
| neither the flags nor a cloud `.yman.toml` | `no .yman.toml here; name the server: yman retire --cloud <URL> --project <KEY>` |
| no `origin` | `no "origin" remote; retire publishes to origin` |
| `origin` has no tracker ref | `origin has no refs/tasks/main; nothing to retire` |
| the head is neither the converted commit nor its tombstone | `refs/tasks/main is at <head>, but the server converted <converted>; nothing pushed` |
| … and it is so after a push that landed, here or at another push address | the same with `the tombstone was pushed` for `nothing pushed`; the tombstone is not among the listed commits |
| … and the converted commit is in its history | then `these commits are not on the server; enter their changes there by hand:` and one line `  <short hash> <author>, <date>: <subject>` per commit, oldest first |
| … and it is not | then `the converted commit is not in the history of refs/tasks/main; its changes may be missing on the server` |
| the ref changed between `ls-remote` and the fetch | `refs/tasks/main moved while it was read; run: yman retire` |
| the push was rejected, the head is the converted commit again and `origin` pushes to the address it fetches from | `refs/tasks/main moved during the push; run: yman retire` |
| the push succeeded, the head is still the converted commit and the two addresses of `origin` differ | `the tombstone was pushed to the push address, but origin pushes to another address than it fetches from; refs/tasks/main at the fetch address is unchanged` |
| the same, and the two addresses are equal | `the tombstone was pushed, but refs/tasks/main is still the converted commit; run: yman retire` |
| the push was rejected, the head is the converted commit and the two addresses of `origin` differ | `origin pushes to another address than it fetches from; refs/tasks/main at the fetch address is unchanged` |
| the push succeeded and the head cannot be read, or is gone | `the tombstone was pushed, but refs/tasks/main could not be read again; run: yman retire` |
| the push failed and the head cannot be read | `push failed, and refs/tasks/main could not be read again; run: yman retire` |
| `ls-remote` or the fetch failed | `fetch failed`, with git's stderr printed above |
| the push failed and the head is unchanged | `push failed`, with git's stderr printed above |
| `config.toml` of the converted commit cannot be marked (no `version` line of its own; a multi-line string or array above that line with a line that starts `version =`, `moved_to =` or `[`; a multi-line old `moved_to`; a top-level file name that is not UTF-8, so that the new commit would change more than `config.toml`) | `cannot mark config.toml as moved; nothing pushed` |
| warning: commits never pushed | `warning: commits of this clone that were never pushed; they are not on the server:` and one line per commit |
| warning: uncommitted changes | `warning: .yman has uncommitted changes; they are not on the server` |

No token and no user part of a URL is printed.

### Exit-code-3 messages

| Situation | Message |
|---|---|
| mutating command during a merge | `sync merge in progress; resolve conflicts then run: yman sync --continue  (or: yman sync --abort)` |
| `sync` during a merge | `merge in progress; resolve then: yman sync --continue  (or --abort)` |
| merge produced conflicts | `conflicts in N file(s); edit them, remove markers, then: yman sync --continue  (or: yman sync --abort)` |
| listing or recording the conflicts failed after the merge stopped | `merge stopped with conflicts, but yman could not list them: <why>; resolve then: yman sync --continue  (or: yman sync --abort)` |
| `--continue` with markers left | `still unmerged: <files>` |
| `--continue` with a conflict that has no markers | `still unmerged: <files>; no markers to remove in <files>, stage the version to keep: yman git checkout --ours\|--theirs -- <file> && yman git add <file>` |
| `--continue` with an unloadable task | `conflict markers or invalid task in <dir>: <why>` |
| `--continue` with an unloadable `config.toml` | `invalid .yman/config.toml: <why>` |
| a clean merge left a `config.toml` that does not load | `invalid .yman/config.toml: <why>; the merge is still in progress; fix that, then: yman sync --continue  (or: yman sync --abort)` |

`sync --continue` or `--abort` with nothing to finish reports
`no merge in progress` with exit code 1, not 3: there is no merge pending.
Cloud mode keeps no local merge, so it answers `sync --continue` and
`sync --abort` with the same line.

## Warnings and notes

Never fatal, always stderr:

| Message | When |
|---|---|
| `note: yman <current> is available; this is <v>` | a cloud command whose server names a newer `yman` in `Client-Outdated`; printed once, stdout and the exit code are unchanged |
| `warning: id scheme is "<s>" (from config.toml); --id-scheme ignored` | `init` on an existing history with a conflicting flag |
| `note: waiting for another yman command in this clone to finish` | a writing command (or `sync`) found the per-clone lock held by another yman; printed once, then it waits with no timeout |
| `warning: cannot lock <path>: <why>; not serialising with other yman commands` | the filesystem under `.git` does not support file locks; the command runs unserialised |
| `warning: origin already points at <url>; --remote ignored` | `init --remote <url>` where origin already exists with a different URL; the same URL is accepted silently |
| `warning: remote already had tasks; adopted remote state` | two clones initialized the tracker at once |
| `warning: not published to origin (<why>); run: yman sync` | a fresh `init` created the tracker but its push failed (`push failed`, after git's stderr), lost the race three times (`origin keeps moving`) or lost it and then failed the refetch (`fetch failed`, after git's stderr); hooks and the summary still follow, exit 0 |
| `warning: refs/tasks/main disappeared from origin; will recreate it` | the ref was deleted server-side (`sync`, or `init`, with or without a local tracker) |
| `warning: <name> is N MiB; git is not great at large binaries` | attaching a file over 5 MiB |
| `warning: installing into core.hooksPath=<p>` | hooks redirected away from `.git/hooks` (a whitespace-only value included, untrimmed); `<p>` is the directory as git resolves it (`~/` expanded, a relative value joined onto the toplevel) |
| `warning: cannot read <path>: <why>` | `hooks status` or `hooks remove` met a hook it cannot read; it reports the hook as `unreadable` and leaves it alone |
| `warning: .yman/config.toml: unknown key <key> ignored` | a key `config.toml` does not define; one line per key, dotted and sorted, from every command that loads the config except `refresh --quiet` (so not `init`, `hooks`, `git`, `guide`, `completions`, `man` or `merge-driver`) |
| `warning: cannot poke <url>: <why>` | after a `sync` that pushed, the poke to `[mirror] poke_url` failed: `invalid url`, the transport error, or `unexpected status <n>`; exit unchanged |
| `warning: YMAN_ACTOR "<v>" ignored in cloud mode; acting as <handle>` | a cloud write when `YMAN_ACTOR` is set, non-empty after being made one line, and names neither the token actor's handle nor one of its aliases (case-insensitive); printed once per invocation, before the write |
| `<level>: <message>` | a note the cloud server sends with a write, printed in order on stderr after the command's stdout lines; `<level>` is the server's level and `<message>` its text |
| `warning: .yman.toml: unknown key <key> ignored` | a key other than `backend`, `url` and `project`; one line per key, in table order |
| `warning: .yman.toml selects the cloud backend; .yman is left over from git mode, remove it with: git worktree remove --force .yman` | cloud mode found `.yman` in the repository the walk reached; printed before every command except `refresh --quiet`, which prints nothing |
| `note: cloud mode, nothing to refresh` | cloud mode, plain `refresh` (not `--quiet`); there is nothing to fetch or merge |
| `note: wrote <path>; commit it so every clone uses cloud mode` | cloud `init --cloud` created `.yman.toml`; an identical file already there is accepted and prints no note |
| `note: YMAN_URL is set but YMAN_PROJECT is not; the cloud backend needs both` | git mode failed with `not inside a git repository`, no `.yman.toml` was found, and only `YMAN_URL` is set |
| `note: YMAN_PROJECT is set but YMAN_URL is not; the cloud backend needs both` | the same, with only `YMAN_PROJECT` set |
| `note: <id> moved to <KEY>-<local id>` | cloud mode, a command given `<id>` got the task back from another project; once per id, before any output |
| `note: sync merge in progress; using config.toml as committed at HEAD` | a read-only command (`status`, `ls`, `show`, `plan`, `log`, `decisions`, `path`, `cat`, `state` or `tags` without an action) ran during a sync merge whose `config.toml` does not load |
| `warning: git config yman.refresh "<v>" is not lazy or manual; using manual` | `yman.refresh` holds another value (matching is exact, so `Lazy` too); it acts as `manual`; from every command that reads the policy, `status` and the `init` summary included |
| `warning: git config yman.autosync "<v>" is not off or push; using off` | `yman.autosync` holds another value (`Push` too); it acts as `off`; from `status` and after every mutating command |
| `warning: merge driver merge.ymanmeta.driver is not set; run: yman init` | `yman status` found no merge driver (or an empty one) in this clone's git config |
| `warning: merge driver merge.ymanmeta.driver runs <program>, which does not exist; run: yman init` | `yman status` found a merge driver whose program is missing (a package upgrade moved the binary) |
| `warning: merge driver merge.ymanmeta.driver runs <program>, which is not executable; run: yman init` | `yman status` found a merge driver whose program is a file without the exec bit; a `~`, `$` or `"` program or a relative path is not judged |
| `note: hook <name> carries the yman marker but was edited; delete it by hand: <path>` | `hooks remove` met a marked hook that differs from the script yman writes; it prints `hook <name>: edited, left alone` and exits 0 |
| `warning: yman is not on PATH, so the installed hooks do nothing` | `hooks status`, `hooks install` or `status` with hooks installed and no executable `yman` on `PATH` |
| `warning: refresh failed: <why>` | the lazy refresh before a command failed; the command still runs (a refresh that succeeded but brought a `config.toml` that does not load fails the command with exit 1 instead) |
| `warning: origin has new task commits; run: yman sync` | `yman.autosync = push` and the push after a change was rejected; nothing is merged, the change stays committed |
| `warning: autosync failed: <why>; run: yman sync` | `yman.autosync = push` and the push after a change failed (offline, auth); the command's exit code is unchanged |
| `warning: could not undo the failed change: <why>; run: yman status` | a mutating command failed and putting `.yman` back (unstaging, or restoring the last commit) failed too; the exit code is the original failure's |
| `warning: task <id> does not exist here; relating anyway` | `add --relate`/`--waits-on` or `set --relate`/`--waits-on` naming an id no folder here carries |
| `warning: <id> closed with open tasks relating to it: <ids>` | a close (as for the note below) of an epic (type `epic`) while tasks relating to it are still open; the close is committed |
| `warning: <rel>/d.md is not valid UTF-8; invalid bytes shown as U+FFFD` | `ls` or `show` read a `d.md` with invalid bytes; the comments in it are still counted and shown |
| `warning: cannot read <rel>/d.md: <why>` | `ls` or `show` could not read a `d.md` that exists; it counts as no discussion |
| `warning: <rel>/decisions.md is not valid UTF-8; invalid bytes shown as U+FFFD` | `decisions` or `show` read a `decisions.md` with invalid bytes; the decisions in it are still shown and counted |
| `warning: cannot read <rel>/decisions.md: <why>` | `decisions` or `show` could not read a `decisions.md` that exists; it counts as no decisions |
| `warning: skipped <n> unreadable chunk(s) in <rel>/decisions.md` | `decisions` or `show` found chunks of a `decisions.md` that are not decisions; they are skipped, not counted |
| `warning: skipped N unreadable task folder(s): <rels>` | `tags`, `tags rename`, `tags rm` and `rm` walking every task; also a close whose `blocked` task would otherwise be freed but relates to a broken folder that is not under a closed status directory |
| `warning: <rel> still holds what git does not track, so yman ls lists it as broken; move out what you need and delete <rel> before the next yman sync` | `rm` removed the task but ignored or untracked files kept its folder; the files and the folder stay, and `ls` lists the folder as broken |
| `warning: <rel> still holds what git does not track; move out what you need and delete <rel> before the next yman sync` | the same, for a task in a directory that is not a status directory: `ls` does not list the leftover folder |
| `warning: <rel> is hidden: id <id> is also used by <other rel>; rename the folder to a free id` | `ls` or `status` found a task folder in a directory that is not a status directory, whose status names that directory and whose id another task has; one line per folder, exit code unchanged |
| `warning: <path> not moved; <dest> already exists` | `sync` rejoining a split folder found the same file on both sides; the merge stops with `task <id> is split` (exit 3) |
| `note: no project state yet; write one with yman state set -m <text>` | bare `state` found no `.yman/state.md` |
| `note: added remote "origin" -> <url>` | `init --remote` created the remote |
| `note: no "origin" remote; tasks stay local until you run: yman init --remote <url>` | `init` in a repo with no `origin` and no `--remote` |
| `note: re-attached .yman HEAD to refs/yman/local` | `init` repaired a `.yman` HEAD that had lost its symbolic ref |
| `note: .yman has uncommitted changes, refresh skipped` | `yman refresh` backed off from a dirty `.yman` |
| `note: another yman command in this clone is running, refresh skipped` | `yman refresh` backed off while another yman command in the clone holds the lock; exit 0 |
| `note: pushed N task commit(s)` | `yman.autosync = push` published a change |
| `note: local has unpushed commits; run: yman sync` | `yman refresh` found local ahead of or diverged from the remote |
| `note: rewrote N reference(s) to renumbered ids` | a collision renumber moved ids other tasks related to |
| `note: moved N file(s) left under <old> into <rel>` | a merge left files under a folder the other side had moved |
| `warning: <rel> holds N file(s) of a task that may now be <other rel>; move out what you need and delete <rel>` | a merge left files under the old folder of a task that one side gave a new id; `sync` leaves the folder as it is |
| `note: dropped <rel>: task <id> was removed on one side; N file(s) added on the other are gone` | a merge left a comment or attachment under a task the other side had removed |
| `note: dropped N reference(s) to <id>` | `rm` cleared the removed task out of other tasks' `related` |
| `note: task <id> was closed to two different statuses; keep one of <relA>, <relB>` | a merge moved one task into two different closed-status directories |
| `note: task folder is now <rel>` | a status change moved the folder into or out of a status directory |
| `note: <id> no longer waits on anything open: yman move <id> <default status>` | a close (`done`, `cancel`, `move`/`set --status` into a terminal status), or `rm` of an open task that is not an epic, left a `blocked` task relating to it with nothing open to wait on; nothing is moved; a task folder that does not load and is not under a closed status directory holds the note back |
| `warning: committed, but could not read the tasks it affects: <why>` | `rm`, `set` or a status verb committed, then could not read the tasks back for its report; exit 0 |

## Deliberate non-errors

- Committing when nothing is staged — an identical re-application is a no-op.
- `log <id>` for a task that was removed: its history is printed.
- Removing a tag, link or relation that was never there.
- A `status` value that is no longer in `config.statuses.list`: reported, so a
  config change cannot brick existing tasks.
- A task folder sitting somewhere other than where its status says it belongs:
  it is listed correctly, and the next `set` moves it.
- A fetch that fails only because origin has no `refs/tasks/main` yet.
- A task folder that fails to load: it becomes a *broken* entry that `ls` shows
  and other commands refuse individually, rather than an error that hides every
  other task.
