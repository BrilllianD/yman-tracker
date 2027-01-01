# yman-tracker state (2027-01-02)

## In progress
Epic #145 (audit of 0.16.0, 21 tasks, #146-#166), approved by the owner on 2027-01-01. 14 slices, one
release 0.17.0 at the end; each slice merges into `main` on green gates.
- Plan: `~/.claude/plans/curious-doodling-coral-of-5cf758ad-982c-4851-b979-cb7377528e0b.md`.
- Slice index, outline, plans and reports: `/mem/projects/yman/runs/2027-01-01-audit145-run.md`.
- Order: S1 #152 #149 #148; S2 #146; S3 #147 #150; S4 #151; S5 #153 #164; S6 #154; S7 #158; S8 #159 #160;
  S9 #162 (strict stub) #155; S10 #156; S11 #157 #162; S12 #163; S13 #161; S14 #165 #166; release.
- The outline splits these into 26 parts (S2a-c, S5a-b, ...); the run index holds the status of each.
- #167-#179 (minor findings, filed later under #145) are outside this run, so #145 stays open after it.
- Merged: S1 (`4c474fe`), S2a (`cda3450`), S9a (`2dbc5b9`), S8a (`5884624`, #159 closed),
  S12a (`cea7deb`, first part of #163).
- Now: `fix/audit145-s9b-token` is open. Its task 2 (`6d1be3a`, the stub checks uploads) is done and `main` is merged in;
  task 1 (#155) waits for the owner, then `implementer-claude` writes it and the whole slice is reviewed.
- All code waits for the owner's answer on twenty-three visible-behaviour points. Plans ready: S1b, S2b, S3, S5a, S7,
  S8b, S9b task 1, S10a, S11. The points: `/mem/projects/yman/runs/2027-01-01-audit145-owner-questions.md`.
- S12b is mapped and planned only after S9b and S10a are merged.

## Next after the epic
1. #125 and #126 were the client checks against a local server; then #119 and #122 (wait for the server
   repository, where another pipeline works).
2. #135 (flaky port test), #133, #131, #130. #132 and #99 need the owner. #120 only after #158.
3. User: `cargo publish` was not done for 0.13.0 to 0.16.0.

## Decisions that still hold
- Cloud: `ureq` + `rustls`, `serde_json` for HTTP bodies only; the `cloud` feature is on by default.
  Tests talk only to the loopback stub. Token in `credentials.toml` (0600), no keyring.
- `YMAN_TOKEN` will be bound to an address the person named (#155, breaking).
- #150 is fixed without changing the format of `d.md` or `decisions.md`.

## Traps
- Merging a branch that is older than a release can put its changelog bullets into the released section
  without a conflict: compare with the tag.
- Tests in shell background jobs inherit an ignored SIGINT and two scenarios fail: use
  `env --default-signal=INT` directly before `cargo` (a `&` inside a script ignores SIGINT again). The
  two feature builds need separate target directories to run at once.
