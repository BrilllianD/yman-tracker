# Cloud slice 4: writing commands in cloud mode (agent loop)

Requested by yman-tracker-server (owner, 2026-12-20). Specified in `/pro/tools/yman-tracker-server`:
`docs/yman-cloud.md` (section numbers below), the server contract in `docs/api.md` sections 8.4 to
8.8, 16 and 17 (built at the server's M1). Each slice is releasable on its own
(`docs/yman-cloud.md`, section 9.5). Git-mode output must not change in any slice: the integration
scenarios assert it verbatim.

## What

Slice 4 of `docs/yman-cloud.md`, section 9.5: the writing commands of section 6.2 in cloud mode,
`add`, `set`, the status verbs, `comment`, `rm`, `state`, `tags`, with the no-op and refusal rules
of section 6.4. Pure argument checks stay in the CLI and are reused (section 9.2, rule 3); the
rules of section 9.3 (ordering, status roles, no-op detection, ...) are the server's and are not
re-implemented. After this slice the agent loop of section 8 works end to end.

## Done when

- Each command has stub tests for success, the no-op answer and each refusal it can get; outputs
  match the git-mode text.
- An agent following the unchanged `yman guide` instructions can claim, update, comment and close
  a task on a local yman-tracker-server instance.
- Exit code 5 (#117) covered for writes. Released.

## Depends on

Slice 3 (#125) released. Start after it; the slices ship in order (`docs/yman-cloud.md`, section 9.5).
