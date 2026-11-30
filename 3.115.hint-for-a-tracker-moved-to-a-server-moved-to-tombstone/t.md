# Hint for a tracker moved to a server (moved_to tombstone)

Requested by yman-tracker-server (owner's answers of 2026-11-30; spike 11,
`~/mem/research/2026-11-30-yman-tracker-spike-11-tombstone.md`). Specified in
`/pro/tools/yman-tracker-server`: `docs/yman-cloud.md`, section 11, and `docs/git-mirror.md`,
section 12.

## What

When the server converts a git-mode tracker to a native project it commits a tombstone: a
`.yman/config.toml` with `version = 0` and a top-level key `moved_to`. At `v0.10.0` yman answers
`unsupported version 0` (`src/config.rs:262-266`), which does not tell the user what happened.

A yman with the hint recognises the tombstone and prints

`error: this tracker moved to <url> (project <KEY>); pull the repository to get .yman.toml`

on every path that loads the config: plain commands, both reloads of `sync`, and `init` of a
fresh clone. The hint needs no `cloud` feature.

## Notes

- The tombstone's form is fixed by `git-mirror.md`, section 12: `version = 0` and a top-level
  `moved_to = "<base url>#<KEY>"` right after the `version` line, above the first table.
- Exit code 1, as for the present error.

## Done when

- The message is printed on each of the paths above, with tests in `tests/cli.rs`, and
  `docs/errors.md` lists it.
- A release is cut; yman-tracker-server then drops its mark
  `unverified (yman: moved_to hint, not yet released)`.
