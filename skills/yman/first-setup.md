# Setting up a yman tracker

In git mode, every command except `init`, `hooks`, `git`, `guide`, `completions` and `man`
fails with `.yman is not initialized; run: yman init`. The common case is one command:

```sh
yman init --remote <url>     # omit --remote when the repo already has an origin
yman init                    # no origin at all: a local-only tracker; sync refuses until --remote
```

If `origin` already carries a task history, `init` adopts it — there is no
separate clone step. For a cloud project, `yman init --cloud <URL> --project
<KEY>` checks the server and writes `.yman.toml` to commit. A `.yman.toml`
already present means cloud mode, where plain `yman init` checks the server and
needs no `.yman`. The full runbook is `docs/setup.md` in the yman-tracker
repository.
