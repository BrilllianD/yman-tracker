# yman for scripts and agents: the short manual, for a reader that pays per token

## Paste into the project's CLAUDE.md

    yman state                                        # session start: in progress, next, blockers
    yman ls -n 10 --assignee -                        # pick: unassigned, best priority first
    yman show <id> -n 3                               # read: header, body, last 3 comments
    yman claim <id> -a <me> -m "on it"                # git mode: take and publish; exit 6: taken, pick another
    yman claim <id> -m "on it"                        # cloud mode: the same, without -a
    yman done <id> -m "what changed" && yman sync     # close, explain, publish
    yman add "Title" -m "body" -a <me> --relate <id>  # follow-up, linked to its parent
    yman state set -m "<doing; next; blockers>"       # rewrite the whole summary: short, never by hand
    `yman sync` before any other status change (re-`show`; stop if taken) and after (unless `autosync: push`).
    Never `edit` or `-e` (opens an editor); change a body with `yman set <id> --body "..."`.
    `rm` and `tags rm` need `-f` off a terminal, or refuse: `refusing to remove without -f`.
    Task list asked for: `yman ls -l -n 20`, render as a table (P ID Status Title Tags),
    `show <id> -n 0` the best 1-3 (it has the assignee; `ls` does not), recommend one.

## Reading

`ls` prints one row per task, header only on a terminal; `-l` adds the bodies:

    P  ID  STATUS  TITLE  TAGS  F  C

`P` is priority 0 (highest) to 9, `F` attachments, `C` comments; zero is blank and trailing
empty columns are dropped. Filters AND together, `-t` and `-q` comparing lowercase: `-s <status>`
`-t <tag>` `--type <bug|feature|chore|epic>` `--assignee <who|->` `-p <0-9>` `--related <id>` `-q <text>`; `-n <N>` caps rows after
sorting; closed tasks need `-a` or `-s <closed status>`.

`show <id>` prints a header (`related by:` = tasks relating to it), the body,
then `attachments:` and `discussion:`; empty sections omitted, `-n <N>` keeps the last N.
`cat <id> <name>` writes one attachment's bytes to stdout unchanged (name as listed, any case).
`tags` lists every tag in use with its task count, closed tasks included. `ls`, `plan`, `show`, `status`, `tags` take `--json`: empty is `[]`/`null`; `ls`/`plan` add `body` with `-l`.

## Writing

`start`, `done`, `cancel`, `reopen`, `move <id>... <status>` and `prio <id>... <0-9>` take several ids,
one commit each, and `-m <text>` to comment in the same commit. Without `statuses.cancel` (version 1)
`cancel` exits 1: use `done <id> -m "cancelled: <why>"`, and never edit `config.toml` to add one.
`set <id>` changes any field: `--status` `--priority` `--title` `--type` `-a/--assignee` `--no-assignee`
`--tag/--untag` `--link/--unlink` `--relate/--unrelate` `--body <text>` `--body-file <path|->`
`-m <text>`. Every mutation is its own commit; nothing to save; parallel calls on one clone are safe.
`comment <id> -m <text>` adds a note; without `-m` it reads stdin to EOF, so pass `-m`. Record a choice
someone could have made differently: `decide <id> -m <what> --why <text> --evidence "<class>: <text>"`
(class `measured|inferred|guess`; `--phase <p>`, `--result keep|revert|open|done`, default `open`); no single task: on its epic. `decisions [--task <id>] [--tail N] [--json]` reads them by time.
In git mode `claim <id>` fetches, checks, commits and pushes, no `sync` around it; it fails, changing nothing, when the task is started, `blocked`, closed or somebody else's (in either mode, `set` and `start` overwrite).

## Plans

An epic is an ordinary task (`add --type epic`; the old tag `epic` still reads as one); its steps are `add ... --relate <epic>`, or all at
once `add --sections <file|-> --relate <epic>`: one per `# Title`, body below. `plan <epic>`
prints it, a count per status and the open steps sorted like `ls` (`-a` all, `-n 3` what is
next, `-l`, `--json`); that picks the next step, no `show` needed. Order with priority. A step
that waits gets `--waits-on <blocker>` on `add` or `set`: relate plus status `blocked` (needs it
in `statuses.list`); `plan` shows `waits on <ids>`. Closing the last blocker prints `note: <id>
no longer waits on anything open: yman move <id> todo` on stderr; run it. Close the epic last,
when `plan` lists none (closing it earlier warns with the open ids).

## Cloud mode

`.yman.toml` (`backend = "cloud"`, `url`, `project`), or no file plus both `YMAN_URL` and `YMAN_PROJECT`, selects cloud; each variable overrides its key. The token is `YMAN_TOKEN`, else the one `yman login` stored; with neither: `no token for <url>; set YMAN_TOKEN or run: yman login`, exit 1.
`login` reads a piped token (`printf %s "$TOKEN" | yman login`) and never prompts off a terminal; `login --logout` forgets it. Plain `init` checks the server and prints a summary, writing nothing; `init --cloud <URL> --project <KEY>` writes `.yman.toml`, to commit. After a server converted a git tracker, `retire` points old clones to it.
`inbox [--all] [-n N] [--json]` lists notifications; `inbox read <id>... | --all` marks them read. Commands print what git mode prints, except `status` and `log`; `state` and `state set` go to the server.
There is no `.yman`, no merge and no exit 3; `sync` sends nothing and exits 0. `path`, `git` and `hooks install|remove` refuse, exit 1. `claim <id>` takes no `-a`, the token's user gets the task; every started status counts as taken; after exit 5 read the task first.

## Streams and exit codes

stdout carries data only. Errors (`error: ...`), warnings and notes go to stderr.

    0  ok
    1  error, stderr says what
    2  usage error, from the argument parser
    3  git mode only: a sync merge is unresolved; mutating commands exit 3 till then
    4  no task has that id
    5  cloud only: server unreachable or 5xx; retry later, check an add, comment, decide or claim did not land before repeating
    6  claim: the task is taken, nothing changed; pick another

On 3: read stderr, the cause comes first. `yman status` names unmerged files: remove the markers. A no-marker file needs a side: `yman git checkout --ours|--theirs -- <file> && yman git add <file>`.
With none, delete the folder the message names (`duplicate task id`, `task <id> is split`, `holds file(s)`), then `yman sync --continue` or `--abort`. If it says `different tasks`, rename one to a free id, delete neither.

## Cost and attribution

Plain output is cheapest; keep `--json` for `jq`. Cap with `-n` (`show <id> -n 0` drops the discussion); one verb with
`-m` beats a verb then `comment`. `YMAN_ACTOR=<name>` names you on comments, attachments and decisions; in cloud mode the token's user acts, and a value naming neither its handle nor an alias warns and is ignored; git committer unchanged.
