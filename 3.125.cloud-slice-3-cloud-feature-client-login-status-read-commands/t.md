# Cloud slice 3: cloud feature, client, login, status, read commands

Requested by yman-tracker-server (owner, 2026-12-20). Specified in `/pro/tools/yman-tracker-server`:
`docs/yman-cloud.md` (section numbers below), the server contract in `docs/api.md` sections 8.4 to
8.8, 16 and 17 (built at the server's M1). Each slice is releasable on its own
(`docs/yman-cloud.md`, section 9.5). Git-mode output must not change in any slice: the integration
scenarios assert it verbatim.

## What

Slice 3 of `docs/yman-cloud.md`, section 9.5. The `cloud` cargo feature, on by default
(section 9.4): `ureq` with `rustls` and the platform verifier, `serde_json`, both optional behind
the feature; `--no-default-features` keeps today's dependency tree. Client (`src/cloud/client.rs`,
`wire.rs`): token handling and authentication (section 3), requests with the one retry (section
4), one status-to-error function, exit codes of section 7 including exit code 5 (task #117).
Commands: `login`, `status`, and the read commands of section 6.1 (`ls`, `show` with several ids as
in 0.11.0, `plan`, `tags`, ...), printing through the slice 1 view structs so output matches git
mode byte for byte (section 5). Wire structs carry `type`; `show` prints `closed_at` from the
server. `src/cloud/` never imports `repo`, `git`, `task::Task`, `refs`, `lock` or
`config::Config` (section 9.2, rule 1).

The dependency policy in this repository's `CLAUDE.md` ("Dependencies") is amended in the same
commit as the feature: `serde_json` and the TLS crates are allowed behind `cloud` (section 9.4).

## Done when

- Read commands work against a loopback stub on `std::net` in `tests/common` (about 150 lines;
  integration tests never touch the network) and against a local yman-tracker-server instance.
- `cargo tree` with `--no-default-features` is unchanged from 0.11.0; the git-mode suite passes in
  both builds.
- Task #117 closed with this slice or slice 4. Released.

## Depends on

Slice 2 (#123) released. Start after it; the slices ship in order (`docs/yman-cloud.md`, section 9.5).
