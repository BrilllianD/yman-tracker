# yman-tracker state (2026-12-21)

## In progress
Cloud mode, epic #122, on branch `feat/cloud` (off main 3418a58 = v0.12.0). One release, `0.13.0`,
after slice 26. Outline (26 slices, phases P1-P6, decisions, links to every slice plan/report/review):
`~/mem/projects/yman/notes/2026-12-20-cloud-full-outline.md`; shared constraints in
`2026-12-20-cloud-full-outline-constraints.md`. Pipeline: orchestrate skill (scout map, designer,
DeepSeek implementer per task, check-evidence gate, push, one reviewer per slice, fix wave).
Second and third reviews are paused.

- Slice 1 (`[mirror]` key) and slice 2 (tombstone, #115 done): committed, pushed, reviewed.
- Slice 3 (`yman cat`): done. 69298a9, 1a6b40f; gates exit 0; review Approved
  (`2026-12-20-cloud-f-s3-findings.md`, only F1 minor, accepted by the plan, no fix wave).
- Slice 4 (cat agent docs): done. a16a9b0 pushed, gate exit 0, review Approved, no findings
  (`2026-12-20-cloud-f-s4-findings.md`).
- Slice 5 (`.yman.toml` detection, closes #124, claimed): task 1 70a5187 pushed, gate exit 0
  (report redone once for evidence format). Open concern: E6 `cannot read <path>` has no test;
  reviewer to weigh. Task 2 implementer running, report `2026-12-20-cloud-f-s5-task2-report.md`;
  then one reviewer over a16a9b0..<task 2>, fix wave, `yman done 124`.
- Flaky: one unnamed `tests/cli.rs` failure in 1 of 10 full runs on 2026-12-21, not reproduced.

## Next
1. Finish slice 5 (two tasks; `yman done 124` after its review).
2. P2: scout and designer for slice 6 onwards (feature `cloud`, crates, CLAUDE.md amendment for
   U1/U3 loopback-only tests).
3. Ask the user U4 (token storage) before slice 9, U8 (git-mode refusal wording for `login` and
   `init --cloud`) before slices 10 and 24, U9 (inbox subcommand `read`) before slice 25.
4. At the end: a merge of feat/cloud into main approved by the user, then release 0.13.0.

## Decisions already taken
- U1: `ureq` + `rustls` + platform-verifier, `serde_json` for HTTP bodies only.
- U2: cargo feature `cloud` on by default. U3: test server is a loopback `std::net` stub on
  127.0.0.1:0; the CLAUDE.md no-network rule becomes loopback-only. U5: `rpassword`.
- U6: one release, 0.13.0, after slice 26.
- U7 (2026-12-21): interim refusal `error: yman <cmd> is not supported in cloud mode by yman <version> yet`.
- Slice 5 `.yman.toml` error texts E1-E6 approved as written in the slice 5 plan (2026-12-21).
- #120 is out of the cloud release (U10, unconfirmed).

## Blockers
None. Risk: the #115/#124 protections ship only in 0.13.0, so no repository should be switched to
cloud before then.
