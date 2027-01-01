# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

`yman` is a git-native task tracker. Its whole design rests on one trick: task
history lives in `refs/yman/local`, a ref outside `refs/heads/`, checked out as
a linked worktree at `.yman/`. Read `docs/storage.md` before changing anything
that touches refs, the worktree, or the on-disk layout.

Knowledge base: /mem/projects/yman/README.md (search: qmd search "<terms>" -c mem -n 8). Read it before non-trivial work; record decisions there.

## Commands

```sh
cargo test                                  # unit tests in src/, scenarios in tests/cli.rs and tests/cloud.rs
cargo clippy --all-targets -- -D warnings   # must be clean; CI runs it too
cargo fmt                                   # run before committing
sh scripts/spike-symref.sh                  # re-proves the git invariant below
cargo test --test cli <name>                # one integration scenario
YMAN_TEST_NO_SKIP=1 cargo test              # a scenario that would skip fails instead
sh scripts/book.sh                          # docs site; fails on broken links
cargo test --no-default-features            # the git-mode build, without the cloud feature
cargo clippy --all-targets --no-default-features -- -D warnings  # both builds must be clean
# opt-out dependency tree check: the verify skill includes it
```

`.github/workflows/ci.yml` runs the same eight checks as the `verify` skill
(`.claude/skills/verify/SKILL.md`): fmt, clippy and tests in both builds, the
opt-out dependency tree, the symref spike and `scripts/book.sh`, on every push
and pull request, in that skill's order.
Changing a gate means changing both. CI pins the Rust toolchain
(`RUST_TOOLCHAIN` in `ci.yml`) to a stable release; when local stable moves
past it, bump it in its own `ci:` commit that also fixes any new clippy lints.

## Gotchas

- Every git call goes through `Git` in `src/git.rs`. It strips `GIT_DIR`,
  `GIT_WORK_TREE` and friends from the environment (so running inside a hook
  does not leak state) and forces `core.quotePath=false` and `color.ui=never`.
  `yman git` bypasses the wrapper so the user's own flags, colour and hooks
  survive, but strips the same environment (`LEAKY_ENV`); the fixture's
  `SCRUBBED_ENV`, the `unset` lines in `scripts/*.sh` and the three eval
  scripts copy that list, and the four that start yman also clear `YMAN_ENV`;
  `tests/cli.rs` checks the copies.
- User-facing strings are part of the contract. `tests/cli.rs` asserts many
  of them verbatim, and `docs/errors.md` lists the ones the spec pins down.
  Changing wording means changing the test and the doc in the same commit.
- stdout is for data, stderr for everything else. `cd $(yman path 14)` and
  `yman ls --json` must stay pipeable, so notes, warnings and progress go to
  stderr.
- Exit code 3 means a sync merge is unresolved. It travels as the
  `MergePending` marker error in `src/errors.rs` and is recognised in `main` by
  downcasting — returning a plain `anyhow` error loses it.
- The worktree's private git dir is `worktrees/-yman`, not `worktrees/yman` —
  git sanitizes the leading dot. Always resolve it by reading `.yman/.git`
  (`repo::read_gitdir_file`); constructing the path by hand breaks every command.
- `Git::commit` treats "nothing to commit" as success. Re-applying an
  identical change inside the same second stages nothing, and that is a no-op,
  not a failure.
- Integration tests must never touch the network or real git config;
  loopback is the only exception. The fixture in `tests/common/mod.rs`
  builds a bare remote plus two clones in a tempdir and pins `HOME`,
  `GIT_CONFIG_GLOBAL` and `GIT_CONFIG_NOSYSTEM`. It
  also pins `XDG_CONFIG_HOME` and `GIT_ATTR_NOSYSTEM`, and drops every
  inherited `GIT_*` variable. Add scenarios there rather than reaching for a
  live repo. Cloud scenarios live in `tests/cloud.rs` and talk only to the stub
  in `tests/common/stub.rs`, a `std::net` server bound to `127.0.0.1:0`.
  The stub fails a test on drop for a request outside the server's
  `docs/api.md` or an exchange nobody asked for, with `allow_bad_requests()`
  and `allow_unused()` as the opt-outs.
  `Fx::sandbox` also removes the proxy variables (`PROXY_ENV`), so no request
  can leave the machine.

## Dependencies

The dependency list is deliberately short and should stay that way.
`clap_complete` and `clap_mangen` earn their place because completions and man
pages generated from `src/cli.rs` cannot drift from it. There is no `regex`
(folder names, `t.md` titles and `d.md` headers are parsed by hand), no YAML
crate (`m.yml` goes through `src/yml.rs`, whose writer is byte-compatible with
the `serde_yaml` output it replaced, except the differences listed in
`src/yml.rs`) and `serde_json` is used only for cloud HTTP bodies, behind the
`cloud` feature; every `--json` output is still written by `src/json.rs`.
`ureq` (rustls with the platform verifier, no OpenSSL) and `serde_json` are
optional, enabled by the default `cloud` feature; `--no-default-features` must
build the git-mode tree with neither, and every cloud-only module is
`#[cfg(feature = "cloud")]`. Adding a crate needs a reason beyond convenience.

## Git conventions

- Conventional Commits: `feat:`, `fix:`, `perf:`, `refactor:`, `test:`,
  `docs:`, `style:`, `ci:`, `chore:`. Subject in the imperative; body explains
  *why*, not what the diff already shows.
- A user-visible change adds a line under `[Unreleased]` in `CHANGELOG.md` in
  the same commit. Cutting a release is described under "Releasing" in
  `README.md`.
- Work on a feature branch and merge it — do not commit straight to `main`.
- The backlog lives in this repository's own tracker: `yman ls` lists open
  work, `yman show <id>` gives each entry's "Where" and "Done when". Run
  `yman sync`, then claim a task before working on it with the guide's claim
  line, `yman claim <id> -a <you> -m "on it"` (a yman without `claim`:
  `yman set <id> --status doing -a <you> -m "on it"`, then `yman sync`).
- Commit each task as soon as it is finished, before starting the next one:
  run the gate (`.claude/skills/verify`), commit the code, the tests and the
  docs together, then `yman done <id> -m "<commit>: <summary>"` and
  `yman sync`, and say so. One task per commit keeps the history reviewable and
  the working tree honest — do not let finished tasks pile up uncommitted.
- `.git/hooks/pre-commit` rejects a commit when `cargo fmt --check` fails.

## Out of scope

Recorded so they are not re-proposed as tasks. Reopening any of these is a
design decision, not a task.

- git-lfs integration for attachments. Attachments go straight into git; the
  5 MiB warning is the whole policy.
- More than one `.yman` worktree per clone.
- Colour output, a TUI, or a web UI.
- A GitHub Issues bridge.
- New dependencies added for convenience (see Dependencies above).

## Specification

`docs/` is the normative, as-built specification: `docs/storage.md` for the ref
and on-disk contract, `docs/commands.md` for per-command semantics, and
`docs/errors.md` for exit codes and pinned messages, and `docs/setup.md` for
getting from no `.yman` to a working tracker. They describe what the code
does, so a disagreement between them is a bug in one or the other — say which
you think it is instead of silently picking a side.

The agent-facing surface is written down in several places: `docs/agents.md`,
which `src/commands/guide.rs` compiles into the binary with `include_str!` and
`yman guide` prints; `skills/yman/` (`SKILL.md` plus `cloud.md`, `exit-3.md`,
`first-setup.md`, `plans.md`), the copy a harness loads (and what `.claude/skills/yman`
symlinks to); and the `### Scripts and agents` section of `README.md`. `after_help` in `src/cli.rs`, the end of `yman --help`, repeats
the streams rule, the exit codes, the multi-id verbs and the body flags in six
lines. A changed flag, exit code or interactive-command rule has to move in all
of them.
