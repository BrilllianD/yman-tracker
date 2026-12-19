# Cloud slice 6: guide, skill and docs for cloud mode; release to pin

Requested by yman-tracker-server (owner, 2026-12-20). Specified in `/pro/tools/yman-tracker-server`:
`docs/yman-cloud.md` (section numbers below), the server contract in `docs/api.md` sections 8.4 to
8.8, 16 and 17 (built at the server's M1). Each slice is releasable on its own
(`docs/yman-cloud.md`, section 9.5). Git-mode output must not change in any slice: the integration
scenarios assert it verbatim.

## What

Slice 6 of `docs/yman-cloud.md`, section 9.5: `yman guide`, the skill, `after_help`,
`docs/commands.md`, `docs/errors.md`, `docs/agents.md` describe cloud mode (login, `YMAN_TOKEN`,
`.yman.toml`, exit code 5, what changes for agents in section 8). This release is the one
yman-tracker-server pins for its image and its CLI parity script (`docs/yman-cloud.md`, section
10); from it the parity script is a gate there.

## Done when

- Documentation covers every cloud command and error; the guide's agent instructions work
  unchanged in both modes.
- Minor release with cloud mode; yman-tracker-server is told the version to pin.

## Depends on

Slice 5 (#127) released. Start after it; the slices ship in order (`docs/yman-cloud.md`, section 9.5).
