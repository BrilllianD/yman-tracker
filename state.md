# yman-tracker state (2026-12-21)

## In progress
Cloud mode, epic #122, on branch `feat/cloud` (off main 3418a58 = v0.12.0). One release, `0.13.0`,
after slice 26. Outline (26 slices, phases P1-P6, decisions, links to every slice plan/report/review):
`~/mem/projects/yman/notes/2026-12-20-cloud-full-outline.md`; shared constraints in
`2026-12-20-cloud-full-outline-constraints.md`. Pipeline: orchestrate skill (scout map, designer,
DeepSeek implementer per task, check-evidence gate, push, one reviewer per slice, fix wave).
Second and third reviews are paused.

- Slice 1 (`[mirror]` key) and slice 2 (tombstone, #115 done): committed, pushed, reviewed.
- Slice 3 (`yman cat`): task 1 69298a9 and task 2 1a6b40f committed and pushed. Task 2 gate
  `check-evidence report ... f-s3-plan.md 2` exits 1: the report puts the red-on-planted-defect
  block under "Step 2" but the gate wants "### Red on planted defect (Step 1)". The red runs are
  recorded, so this is a report-format problem only. Next: a fresh implementer dispatch to redo the
  report (no code change), re-run the gate, then one reviewer over 32f190f..1a6b40f, save findings
  verbatim as `2026-12-20-cloud-f-s3-findings.md`, fix wave if needed.
- Slice 4 (cat agent docs) and slice 5 (`.yman.toml` detection, closes #124) plans are ready:
  `2026-12-20-cloud-f-s4-plan.md`, `2026-12-20-cloud-f-s5-plan.md`.

## Next
1. Finish slice 3 as above.
2. Slice 4 (one task), then slice 5 (two tasks; `yman done 124` after its review).
3. P2: scout and designer for slice 6 onwards (feature `cloud`, crates, CLAUDE.md amendment for
   U1/U3 loopback-only tests).
4. Ask the user U4 (token storage) before slice 9, U8 (git-mode refusal wording for `login` and
   `init --cloud`) before slices 10 and 24, U9 (inbox subcommand `read`) before slice 25.
5. At the end: a merge of feat/cloud into main approved by the user, then release 0.13.0.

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
