# Cloud slice 5: attach, detach, cat, edit, add -e, log, init --cloud

Requested by yman-tracker-server (owner, 2026-12-20). Specified in `/pro/tools/yman-tracker-server`:
`docs/yman-cloud.md` (section numbers below), the server contract in `docs/api.md` sections 8.4 to
8.8, 16 and 17 (built at the server's M1). Each slice is releasable on its own
(`docs/yman-cloud.md`, section 9.5). Git-mode output must not change in any slice: the integration
scenarios assert it verbatim.

## What

Slice 5 of `docs/yman-cloud.md`, section 9.5: `attach`, `detach`, `cat`, `edit`, `add -e`, `log`
in cloud mode, and `init --cloud <url> --project <KEY>` (section 6.5), which writes `.yman.toml`.
Section 11 describes how a repository moves to cloud mode.

## Done when

- Stub tests for each command, including attachment upload limits and `edit` round trips.
- `yman init --cloud` in a fresh repository produces a `.yman.toml` that the slice 2 detection
  picks up. Released.

## Depends on

Slice 4 (#125) released. Start after it; the slices ship in order (`docs/yman-cloud.md`, section 9.5).
