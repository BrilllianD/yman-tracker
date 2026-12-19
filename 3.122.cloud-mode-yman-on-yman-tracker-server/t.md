# Cloud mode: yman on yman-tracker-server

Requested by yman-tracker-server (owner, 2026-12-20). Specified in `/pro/tools/yman-tracker-server`:
`docs/yman-cloud.md` (section numbers below), the server contract in `docs/api.md` sections 8.4 to
8.8, 16 and 17 (built at the server's M1). Each slice is releasable on its own
(`docs/yman-cloud.md`, section 9.5). Git-mode output must not change in any slice: the integration
scenarios assert it verbatim.

## What

Cloud mode of yman: yman uses yman-tracker-server as its backend when a repository holds
`.yman.toml`. Specified in `/pro/tools/yman-tracker-server/docs/yman-cloud.md`; it is milestone M4
of that server (`docs/roadmap.md`, M4). Six slices in order (section 9.5), each releasable; slices
1 and 2 need no server and can ship now. Size estimate: about 1,900 lines in `src/cloud/`,
+350 -150 in existing files, 800 to 1,200 lines of tests.

Related standalone changes, already filed: #117 exit code 5 (slices 3-4), #116 `[mirror] poke_url`
(needed by the server's M3 mirror), #120 opt-in `closed` backfill (mirror), #115 `moved_to` hint
(needed before conversion, server M6), #119 `yman inbox` (usable once the server's M5 serves the
inbox).

## Done when

All six slices are done and released, and yman-tracker-server's M4 "Done when" holds on the yman
side: scenario S4 passes with an agent following the unchanged `yman guide`, the parity script
shows no unexplained difference, and the git-mode suite passes in the default build and with
`--no-default-features`.
