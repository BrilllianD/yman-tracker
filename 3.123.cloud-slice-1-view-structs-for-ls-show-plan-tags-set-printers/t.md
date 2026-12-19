# Cloud slice 1: view structs for ls, show, plan, tags, set printers

Requested by yman-tracker-server (owner, 2026-12-20). Specified in `/pro/tools/yman-tracker-server`:
`docs/yman-cloud.md` (section numbers below), the server contract in `docs/api.md` sections 8.4 to
8.8, 16 and 17 (built at the server's M1). Each slice is releasable on its own
(`docs/yman-cloud.md`, section 9.5). Git-mode output must not change in any slice: the integration
scenarios assert it verbatim.

## What

Slice 1 of `docs/yman-cloud.md`, section 9.5, and section 9.1. Printing of `ls`, `show`, `plan`,
`tags` and the change lines of `set` takes plain view structs (`Row` for `ls`, `View` for `show`,
and the same for `plan`, `tags` and `set`), never `Task`. The git path builds the struct from
files; the printers become `pub(crate)` and stop reading `d.md` or stat'ing attachments while
printing (today: `src/commands/ls.rs`, `src/commands/show.rs`, `src/task.rs`). Git mode only, no
cloud code, no behaviour change. Spike 4 measured about +222 -85 in 5 files for this variant.

## Done when

- Every printer of the commands above takes a view struct; no printer takes `Task`.
- The existing integration suite passes unchanged (no expected-output edit).
- Released (minor or patch), so the server's parity work can pin it.
