# Accept `yman list` as an alias of `yman ls`

## Goal

`yman list` works as an alias of `yman ls`.

## Why

Agents guess `yman list` first: seen twice, in a Claude Code session on 2026-12-26 (`yman list --status in_progress`) and in another one the same day. It fails with `error: unrecognized subcommand 'list'`, and the caller loses the call or, with `2>&1 | head`, misses the failure.

## Where

`Cmd::Ls(LsArgs)` in `src/cli.rs`, about line 35. With clap: `#[command(visible_alias = "list")]` or a hidden `alias`; decide whether help should show it. No alias exists in the CLI today.

## Done when

- `yman list` takes the same flags and gives the same output and exit code as `yman ls`, in git mode and in cloud mode.
- A test covers it.
- Every surface that the repo `CLAUDE.md` ties to user-facing wording is updated in the same commit, and `CHANGELOG.md` has a bullet under `Unreleased`.
- `ls` stays the name used in the docs and the skill.
