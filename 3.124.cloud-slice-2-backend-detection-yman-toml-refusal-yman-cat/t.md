# Cloud slice 2: backend detection, .yman.toml, refusal, yman cat

Requested by yman-tracker-server (owner, 2026-12-20). Specified in `/pro/tools/yman-tracker-server`:
`docs/yman-cloud.md` (section numbers below), the server contract in `docs/api.md` sections 8.4 to
8.8, 16 and 17 (built at the server's M1). Each slice is releasable on its own
(`docs/yman-cloud.md`, section 9.5). Git-mode output must not change in any slice: the integration
scenarios assert it verbatim.

## What

Slice 2 of `docs/yman-cloud.md`, section 9.5. Backend detection (sections 2.1 to 2.3):
`.yman.toml` and its walk (a linked work tree follows its main checkout, section 2.2), the
warning when both `.yman.toml` and a git tracker are present (2.3), and the refusal of a build
without cloud support (2.4). `src/cloud/mod.rs` with `Target`, `detect()` (always compiled) and a
`dispatch()` that refuses until slice 3. `yman cat` in git mode. The command table in
`cloud/mod.rs` is an exhaustive `match` (section 9.2, rule 4). No network code, no new crate.

## Done when

- From this release no yman starts a git tracker beside a cloud one; every build refuses cloud
  commands with the message of section 2.4.
- Tests cover detection, the walk from a linked work tree, both-present, and `yman cat`.
- `docs/commands.md` documents `.yman.toml` and `cat`. Released.

## Depends on

Slice 1 (#123) released. Start after it; the slices ship in order (`docs/yman-cloud.md`, section 9.5).
