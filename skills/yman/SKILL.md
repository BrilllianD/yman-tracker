---
name: yman
description: 'Drive the `yman` task tracker non-interactively, in git mode (`.yman/`) or cloud mode (`.yman.toml`): list, claim, update, close, comment on, relate and sync tasks, read and rewrite the project state, log in with `yman login`, read the server `inbox`, exit codes, recovery from an unresolved sync merge (exit 3). Use when the repository has `.yman/` or a `.yman.toml`, when the user asks for the task list or mentions a task, ticket, backlog or issue there, and when a prompt contains a `yman` command.'
---

# yman for agents

Tasks live in `.yman/`, a git worktree on a ref outside `refs/heads/`. Every mutation is its own commit: nothing to save, stage or flush. Commands run from anywhere inside the project's git repository.

## Cloud mode

A `.yman.toml` at the repository root with `backend = "cloud"`, or, with neither `.yman.toml` nor `.yman`, both `YMAN_URL` and `YMAN_PROJECT` set, means cloud mode: read [cloud.md](cloud.md) before the first `yman` command. Read it too when the task is to log in, read the `inbox`, or connect a repository to a server.

## Hot path

```sh
yman state  # session start: the project state summary
yman ls -n 10 --assignee -  # pick: unassigned, best priority first
yman show <id> -n 3  # read: header, body, last 3 comments
yman claim <id> -a <me> -m "on it"  # git mode: status, assignee, note, published; exit 6 = taken
yman claim <id> -m "on it"  # cloud mode: the same, without -a
yman done <id> -m "what changed"  # close and explain in one call
yman add "Title" -m "body" -a <me> --relate <id>  # follow-up
yman sync  # before and after a close or any other status change
yman state set --body-file - <<'EOF'  # when the situation changed: rewrite the summary
# In progress / Next / Blockers
EOF
```

## Claiming

In git mode `yman claim <id>` fetches, checks, commits and pushes in one call, so it needs no `yman sync` around it. When the task is already started, blocked, closed or somebody else's it exits 6 (`task <id> is taken: ...`) and changes nothing: pick another task, or say so. Never take it over with `set` or `start`, which overwrite, unless the user asks. `nothing claimed: ...` (exit 1) means the claim was not published; do not start the work.

In cloud mode the command is `yman claim <id> -m "on it"`: no `-a` (the token's user gets the task) and no `sync`. Exit 6 means taken, as in git mode: pick another task, or say so, and never take it over with `set` or `start` unless the user asks. Every started status counts as taken.

Only for a yman without the command, known by one of two signs (`unrecognized subcommand 'claim'`, or yman 0.14.0 in cloud mode with an error ending in `is not available in cloud mode`): `yman sync`, `yman show <id> -n 0`, stop if taken, then `yman set <id> --status doing -a <me> -m "on it"` and `yman sync`. Any other refusal of `claim` is no reason to do this.

## Syncing around status changes

- Before any other status change (`set --status`, `start`, `done`, `move`, `cancel`, `reopen`) run `yman sync`, then re-read the task with `yman show <id> -n 0`. If somebody else now has it in progress, or it is already closed, stop and say so instead of overwriting their change. This holds even with `autosync: push`, which never pulls.
- After closing a task or changing its status, run `yman sync` again, batching any changes in between. Never finish with `yman status` showing `ahead N`.
- Exception: when `yman status` prints `autosync: push`, each change pushes itself (`note: pushed N task commit(s)` on stderr), so skip the sync after. If that push warns `origin has new task commits; run: yman sync`, do what it says.
- Exit 3 from `sync` is a merge to resolve (below) before changing anything else.
- `no "origin" remote; tasks are local only`: nobody to sync with, carry on.

`yman sync` fetches, merges and pushes; nobody sees your commits, nor you theirs, before it. `--no-push` merges without publishing. `init` also fetches and pushes unless given `--offline`, and with `yman.autosync = push` every changing command pushes (never merges) after it commits.

## When asked for the task list

1. Run `yman ls -l -n 20`: open tasks with their bodies, already sorted. On a small tracker, raise the cap if the list was cut off.
2. Show the rows as a markdown table, `P | ID | Status | Title | Tags`, in the order `ls` printed them. A `! <dir> broken <error>` row goes under the table as-is, not dropped.
3. Work out what can be taken next: best priority first; within it, a `todo` task that is unassigned or yours over one somebody else has in progress. `ls` rows carry no assignee: take it from the `show` in step 4, or run `yman ls --assignee -`. Skip a `blocked` task and one whose body or relations say it waits on another open task. An epic (type `epic`) is closed last: offer its open steps from `yman plan <id> -n 3` instead, with no `show` per step.
4. Read only the top one to three candidates with `yman show <id> -n 0`, for their "Where", "Done when" and relations.
5. Finish with a short recommendation: which id, why, roughly how big.

## Reading

`ls` prints one row per task, `P  ID  STATUS  TITLE  TAGS  F  C`, sorted by priority, then status order, then id, so `-n` keeps the most important rows. `P` is 0 (highest) to 9, `F` the attachment count, `C` the comment count; a zero is blank and trailing empty columns are dropped. The header line appears only on a terminal; an empty result prints nothing. A folder yman cannot parse is always listed, as `! <dir> broken <error>`.

Filters AND together; `-s` and `-t` are repeatable, and `-t` and `-q` compare lowercase:

| Flag | Meaning |
| --- | --- |
| `-s, --status <STATUS>` | only these statuses; naming a closed status includes it |
| `-t, --tag <TAG>` | tasks carrying all the given tags |
| `--assignee <WHO>` | `-` means unassigned |
| `-p, --priority <N>` | 0 to 9 |
| `--related <ID>` | tasks whose `related` list carries ID (the steps of a plan); unknown ID lists nothing |
| `-q, --grep <TEXT>` | case-insensitive substring of title or body, not a regex |
| `-a, --all` | include closed tasks, hidden by default |
| `-n, --limit <N>` | first N task rows, after sorting; broken rows are still listed |
| `-l, --long` | each task's body under its row, indented four spaces; `body` in `--json` |

Other readers:

- `show <id>`: one id; `-n <N>` keeps the last N discussion entries, `-n 0` none. `related by:` (`related_by` in `--json`) lists the tasks whose `related` carries this id, closed ones included. An attachment whose file was deleted outside yman is marked `(missing)`, `"missing":true` in `--json`.
- `path <id>`: the absolute folder path and nothing else, so `cd "$(yman path 14)"` works.
- `cat <id> <name>`: one attachment byte for byte; the name matches exactly, then ignoring case, as in `detach`. Redirect a binary file: `yman cat 14 shot.png > shot.png`.
- `log [<id>]`: `-n`, default 20; with an id it follows the task across renames.
- `tags`: every tag with its task count, closed tasks included. `status`: sync and merge state.

`--json` exists on `ls`, `plan`, `show`, `status` and `tags` only. There is no `-C <dir>` and no `--verbose`. JSON keeps empty keys (`[]`, `null`), except `body`, which `ls` and `plan` include only with `-l`; `show` always has it.

Plain output is the cheapest: use `--json` only when it goes into `jq`. Never run `ls` without `-n` or a filter on a large tracker.

## Writing

Prefer one verb carrying `-m` over a verb followed by a separate `comment`.

- `add "<title>"`: `-p`, `-s`, `-t` (repeatable), `--type`, `-m <text>` for the body or `--body-file <path|->`, `-a <who>`, `--link <url>`, `--relate <id>` and `--waits-on <id>` (all three repeatable). Prints `added <id>  <dir>`. `add --sections <path|->` makes one task per `# Title` section of a markdown file in one call.
- `set <id>`: needs at least one change flag, or the parser exits 2: `--status`, `--priority`, `--title` (re-slugs the folder), `--type`, `-a/--assignee`, `--no-assignee`, `--tag`/`--untag`, `--link`/`--unlink`, `--relate`/`--unrelate`, `--waits-on <id>` (relates and sets `blocked` in one commit), `--body <text>` (empty string clears it) or `--body-file <path|->`, and `-m <text>` to comment in the same commit. Adding a tag that is there, or removing one that is not, is silently a no-op. `no changes` means nothing was committed: success, not failure.
- `claim <id>`: one id, `-a <who>` (git mode only; default `YMAN_ACTOR`, else git's user name) and `-m <text>`; see Claiming.
- `start`, `done`, `cancel`, `reopen`, `move <id>... <status>` and `prio <id>... <0-9>` take several ids and `-m <text>`. Each id is its own commit, in order. `cancel` needs `statuses.cancel`; where it is unset (every version 1 config) it exits 1 with `no cancel status configured; …`: use `yman done <id> -m "cancelled: <why>"`, and never edit `.yman/config.toml` to add one.
- `comment <id> -m "<text>"` appends to the discussion. Without `-m` it reads stdin until end of file, so an open pipe that never closes hangs it: always pass `-m`, or give stdin a definite end, as in `yman comment 14 < note.md`.
- `attach <id> <file>...`: `--name <name>` for a single file, `--force` to overwrite; over 5 MiB warns but never refuses. `detach <id> <name>` removes one.
- `tags rename <old> <new>` and `tags rm <tag> -f` rewrite every task carrying a tag in one commit.

Record a decision with `yman decide <id> -m "<decision>" --why "<why>" --evidence "<measured|inferred|guess>: <text>"` (`--phase`, `--result keep|revert|open|done`, default `open`) only when someone could reasonably have chosen differently, never for routine edits. One that belongs to no single task goes on its epic. Every value is one line. Use `measured` only for something actually run or counted, `inferred` for what you read in code or docs, `guess` otherwise. Revising a result is a new `decide` with the new `--result`. Read them with `yman decisions --task <id>` (or `--tail N` across all tasks).

## Plans

A plan is a task of type `epic` plus steps that `--relate` to it. "What is next in this plan" is one call, `yman plan <id> -n 3`: it already gives each open step's id, priority, status, title and what it waits on, so do not `show` the steps it lists. Read [plans.md](plans.md) before creating a plan, adding or ordering its steps, or closing an epic, and when a close prints `no longer waits on anything open`.

## Project state

`.yman/state.md` is one short markdown file for the next session: what is in progress, what is next, what is blocked. It is not a log. Read it with `yman state` at the start (empty, with a note on stderr, when nobody wrote one).

Rewrite it when the situation changed, for example after closing a task or finding a blocker: `yman state set -m <text>` or `--body-file <path|->` (exactly one). Each write replaces the whole file, so carry over what still holds. `--body-file -` reads stdin like `comment`: use a heredoc or a file. Blank text is `empty state`. It travels with `yman sync`; two clones that rewrite it at once conflict like any file, exit 3.

## Never do this

| Do not | Why | Instead |
| --- | --- | --- |
| `yman edit <id>` | always opens `$VISUAL`/`$EDITOR`/`vi` | `yman set <id> --body "<text>"` or `--body-file -` |
| `yman add -e` | opens the editor before the first commit | `yman add "<title>" -m "<body>"` |
| `yman comment -e`, or no `-m` | opens the editor; waits on stdin | `yman comment <id> -m "<text>"` |
| `yman rm <id>` or `yman tags rm <tag>` without `-f` | prompts on a terminal | the same with `-f` |
| editing `.yman/state.md` and committing it by hand | skips the merge-pending check | `yman state set --body-file -` |
| `yman login` on a terminal | prompts for the token and waits | `YMAN_TOKEN=...`, or `printf %s "$TOKEN" \| yman login` |

Off a terminal, `refusing to remove without -f` and `no terminal for vi; set $EDITOR, or use <the non-interactive form>` both mean "use the non-interactive form", not "retry". With `$VISUAL` or `$EDITOR` set, the editor is started even without a terminal, and the command may hang waiting on it.

## Streams and exit codes

stdout carries data and the one-line summaries only. `error:`, `warning:`, `note:` and pass-through git output go to stderr. There is no colour.

| Code | Meaning |
| --- | --- |
| `0` | ok |
| `1` | error; stderr says what |
| `2` | usage error, from the argument parser, before anything ran |
| `3` | a sync merge is unresolved |
| `4` | no task has that id (`task <id> not found`) |
| `5` | cloud mode only: the server could not be reached or answered `5xx` |
| `6` | `claim`: the task is taken; nothing changed |

- Exit 3: while a merge is unresolved, every mutating command exits 3, not just `sync`. Reading still works.
- Exit 4 from a multi-id verb: it stopped at the first missing id. The ids before it are already committed; do not re-run the whole list blindly.
- Exit 5: retry later. Before repeating an `add`, a `comment`, a `decide` or a `claim`, check with `ls -q` or `show` that the first try did not land. For a `decide`, read `decisions --task <id>`. A `claim` landed when the task is started and yours, with your comment.
- Parallel writing calls on one clone queue: a waiting one prints `note: waiting for another yman command in this clone to finish` on stderr. Reads never wait. Only the editor of `yman edit` blocks other writers while it is open.

## Recovering from exit 3

```sh
yman status                  # names the unmerged files under .yman/
# edit them, remove the conflict markers
yman sync --continue         # or: yman sync --abort
```

That settles files with conflict markers. Read [exit-3.md](exit-3.md) before deleting or staging anything when the message says `duplicate task id`, `still unmerged`, `the merge is still in progress`, `holds file(s)` or `is split`, or when `yman status` lists a file with `(no conflict markers: ...)` or lists no unmerged file.

## Attribution

Export `YMAN_ACTOR=<agent name>` and comments and attachments are recorded as yours; the git committer does not change. In cloud mode the token's user acts; a `YMAN_ACTOR` naming neither that handle nor one of its aliases warns and is ignored.

## If there is no tracker yet

When a command fails with `.yman is not initialized; run: yman init`, or the user asks to set up a tracker, read [first-setup.md](first-setup.md) before running `yman init`.

`yman guide` prints a condensed version of this skill from the binary, in any directory.
