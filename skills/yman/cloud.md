# yman in cloud mode

A `.yman.toml` at the repository root with `backend = "cloud"`, `url` and
`project` selects cloud mode; without the file, both `YMAN_URL` and
`YMAN_PROJECT` select it, and each variable overrides its key. There is no
`.yman` work tree, no sync merge and no exit 3, and `sync` sends nothing and
exits 0 (`sync --continue` and `--abort` answer `no merge in progress`). Do not
run `yman git` or edit `.yman/state.md`: neither exists; `yman state` and
`yman state set` go to the server.

The token is `YMAN_TOKEN` when set, else the one `yman login` stored; with
neither, every command that asks the server fails with
`no token for <url>; set YMAN_TOKEN or run: yman login`, exit 1. A token that
starts with `ymc_` is refused the same way: create a new one in the web
interface, and change or unset an old `YMAN_TOKEN`. `yman login`
reads the token from stdin to EOF when stdin is not a terminal, and prompts
without echo on a terminal, so an agent pipes it:
`printf %s "$TOKEN" | yman login`. `yman login --logout` forgets the stored
token.

Plain `yman init` checks the token and the project on the server, prints a
short summary and writes nothing. In a new repository, `yman init --cloud
<URL> --project <KEY>` runs the same checks and then writes `.yman.toml`;
commit that file so every clone uses the same tracker. `yman inbox [--all]
[-n N] [--json]` lists your notifications and `yman inbox read <id>...` (or
`--all`) marks them read.

`path`, `git`, `claim`, `decide`, `decisions` and `hooks install` / `hooks
remove` refuse with exit 1 (take a task with `yman show <id> -n 0`, then `yman
set <id> --status doing -a <me> -m "on it"`); there are no task folders, no local history and no hooks to
manage. `status` and `log` print the server's facts rather than git's.

A yman built with `--no-default-features` has no cloud support and refuses with
`this repository keeps its tasks at <url> (project <KEY>), and this yman was
built without cloud support; reinstall without --no-default-features: cargo
install yman-tracker`; reinstall it without that feature.
