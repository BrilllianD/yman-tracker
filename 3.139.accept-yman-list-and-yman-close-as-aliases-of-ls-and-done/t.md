# Accept `yman list` and `yman close` as aliases of `ls` and `done`

## Goal

`yman list` works as an alias of `yman ls`, and `yman close` as an alias of `yman done`.

## Why

Agents guess these names first, seen in Claude Code sessions on 2026-12-26: `yman list` twice (for example `yman list --status in_progress`), `yman close` once. Both fail with `error: unrecognized subcommand`, and the caller loses the call or, with `2>&1 | head`, misses the failure.

## Where

`Cmd::Ls` and `Cmd::Done` in `src/cli.rs`. With clap: `#[command(visible_alias = "list")]` or a hidden `alias`; decide whether help should show them, the same way for both. No alias exists in the CLI today.

## Done when

- `yman list` takes the same flags and gives the same output and exit code as `yman ls`, in git mode and in cloud mode.
- `yman close` does the same for `yman done`, including several ids and `-m`.
- Tests cover both.
- Every surface that the repo `CLAUDE.md` ties to user-facing wording is updated in the same commit, and `CHANGELOG.md` has a bullet under `Unreleased`.
- `ls` and `done` stay the names used in the docs and the skill.
