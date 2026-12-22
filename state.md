# yman-tracker state (2026-12-21)

## In progress
Cloud mode, epic #122, on branch `feat/cloud` (off main 3418a58 = v0.12.0). One release, `0.13.0`,
after slice 26. Outline (26 slices, phases P1-P6, decisions, links to every slice plan/report/review):
`~/mem/projects/yman/notes/2026-12-20-cloud-full-outline.md`; shared constraints in
`2026-12-20-cloud-full-outline-constraints.md`. Pipeline: orchestrate skill (scout map, designer,
DeepSeek implementer per task, check-evidence gate, push, one reviewer per slice, fix wave).
Second and third reviews are paused.

- Slices 1-5 done, pushed, reviewed (#115, #124 closed). Slice 5: 70a5187, a513e8b, fix wave
  59b5662; findings `2026-12-20-cloud-f-s5-findings.md`, re-review `...-f-s5-rereview.md`.
- F7 folded into slice 6 task 1 step 7: `check_url` rejects a bare IPv6 host `https://[::1]` since 59b5662;
  split a bracketed host before the port check, add it to the accept matrix.
- Pre-existing: clippy warns `package.homepage` redundant (Cargo.toml:9); out of slice scope.
- Flaky `ls_into_a_closed_pipe_exits_quietly` fixed in c5a85b7 (#134 done; fork race).
- Slice 7 smoke scenario uses `yman log` (U7 refusal): slice 22 must move it, slice 25 deletes it.
- Slice 6 F3 accepted until slice 8: cargo warns unused deps `ureq`/`serde_json`; slice 8 also
  removes the `expect(dead_code)` on `Target.url`/`project`.

## Next
1. P2: slice 6 done (083aecc, 9f88a04, fix 13d6c72, F2 follow-up 4a10073; re-review
   `2026-12-21-cloud-f-s6-rereview.md`). Slice 7 (loopback stub) closed: 69f788f, aabadb1, a04d0d9 (F4 comment), re-reviewed.
   Slice 8 (client, exit 5, cloud status, #117 done) closed: 4fd7d73, 32474b2, 036e3f1, fix 870e2a0,
   re-review approved, all pushed. Slice 9 (token storage) closed: fd1e645 + fix e242979, re-review approved (F4 accepted).
   Slices 10, 10b, 11, 12, 13a, 14, 15 CLOSED (#116 done; #125 commented: merge waits for user).
   Slice 13b CLOSED: 9e08cc9, a1af62b, 1869327, re-review approved (comment-time UTC check -> slice 19).
   Slice 16 (cloud add): ce5504e + tests-only fix f1cc64f (YMAN_ACTOR-proof key test, /auth/me 503
   scenario, no-token tag check), pushed; CLOSED, re-review approved.
   Slice 17 CLOSED: e5074a2 (add reads real server write row: no project_key), f4c8a8c (cloud set,
   one PATCH); review approved, minor test F1/F2 folded into slice 18. Server bug filed: server yman
   #102 (write row lacks project_key; moved note never prints until fixed).
   Slice 18: dc39780 (tests), 8fda286 (cloud verbs/move/prio/bulk), fix d5bd5a8; CLOSED, re-review approved (F6 stub realism -> 19a),
   Slice 19 split (ΣW 6) into 19a and 19b; rulings in `...-f-s19-design-notes.md`.
   Slice 19a CLOSED: 72fd280, 34d2ec8, fix 5419f77; re-review approved (F5 minor: derive PLAIN in
   the errors.md drift test -> folded into 19b Task 1).
   Slice 19b plan written (`...-f-s19b-plan.md`, ΣW 5; designer assumptions accepted: summary
   lines `renamed tag <old> to <new> on <n tasks>` / `removed tag <tag> from <n tasks>`).
   Slice 19b CLOSED: b44225c (tags rename/rm, state set), 69f5505 (key check), fix 4fd839c;
   re-review approved. F2 (tasks(n) copy) and F3 (no pty test of tags rm prompt) ruled no change.
   #126 stays open: its Done when needs an agent loop run against a local server, and the release.
   Slice 20 CLOSED: 3a879db (cloud attach, detach), fix a0a8815; re-review approved.
   Slice 22 closed: e53a41a, 2e3e8a2; review approved, one minor finding F1 (needless /actors read
   for commit lines) folded into slice 23a Task 1. Findings `...-f-s22-findings.md`.
   Slice 23a closed: e2293f5, 859111d; review approved, three minor findings (docs temp-file name,
   "when the file still exists", stale TempFile comment) folded into the 23b plan.
   Slice 21 closed: 524717d, f34f42c; review approved, three minor client.rs tidy-ups (S21-F1..F3)
   folded into 23b Task 1. Findings `...-f-s21-findings.md`.
   Slice 23b closed: 2314eec, f969120; review approved, three minor doc findings (S23b-F1..F3)
   folded into 24a Task 1. Findings `...-f-s23b-findings.md`.
   Slice 24a Task 1 pushed: 99699b1 (plain init in cloud mode, interim refusal deleted, S23b-F1..F3).
   Task 2 pushed: 6500ca3 (key check). Review approved; S24a-F1 (CHANGELOG still names the interim
   refusal) and S24a-F2 (record a failure-path-only planted red) go into 24b Task 1.
   Slice 24b plan written (`...-f-s24b-plan.md`, ΣW 5; new strings accepted). Task 1 pushed: f2a6f6e
   (`init --cloud`, S24a-F1/F2 done). Task 2 pushed: 809fa3d (binary scenarios). Review approved
   (`...-f-s24b-findings.md`); S24b-F1..F3 (minor) go into slice 25 Task 1. #127 done.
   U9 answered 2026-12-21: `read`. Slice 25 plan written (`...-f-s25-plan.md`, ΣW 5; --json via
   src/json.rs). Task 1 pushed: 3c07932 (`yman inbox`, S24b-F1/F3). Task 2 pushed: 636d896
   (key-check sweep, S24b-F2). Review approved (`...-f-s25-findings.md`); S25-F1/F2 go into slice 26
   Task 1, F3 no change. Slice 26 (#128) plan written (`...-f-s26-plan.md`, ΣW 5; S25-F1/F2 in
   Task 2). Task 1 pushed: ceb5896 (agent docs). Task 2 pushed: 8bc803e (drift key check,
   S25-F1/F2). Review: needs fixes (`...-f-s26-findings.md`, 1 important F7 scan blind spot, 8
   minor; F5 won't-fix). Fix wave pushed: 1d0dd5a (report `2026-12-22-cloud-f-s26-fix-report.md`).
   Re-review approved (`2026-12-22-cloud-f-s26-rereview.md`). Follow-up F10-F13 pushed: ab74806.
   #128 done. ALL 26 SLICES DONE on feat/cloud (HEAD ab74806, pushed, gate green).
   Merged into main 2026-12-22 (371af70, user approved, pushed, gate green). Released 0.13.0 2026-12-22:
   f1a3a54 release commit, 0461ee0 merge into main, tag v0.13.0 pushed, CI green. cargo publish
   not done (needs user). After release: close #119
   (inbox) and #117-linked slices; #125/#126 also need a run against a local yman-tracker-server
   (agent loop, S4) before closing; then #122.
   Slice 24 split (ΣW 6, designer BLOCKED): 24a plain `init` in cloud mode (checks + summary,
   deletes the interim-refusal machinery), 24b `init --cloud --project` (flags, U8, write).
   24a plan written (`...-f-s24a-plan.md`, ΣW 5); runs after 23b's review. Slice 25 no longer
   deletes the interim refusal.
   Slice 23b plan written (`...-f-s23b-plan.md`, ΣW 5; STILL_REFUSED deleted, drift test kept;
   assumptions accepted). Runs after slice 21's review. Slice 24 must move or delete
   `cloud_interim_refusal_sends_no_request` when it serves `init`.
   Slice 23 split (ΣW 6) into 23a (cloud edit, ΣW 5, Depends on 22) and 23b (add -e, comment -e,
   ΣW 3); rulings in `...-f-s23-design-notes.md`; 23a plan written (`...-f-s23a-plan.md`, ΣW 5;
   assumptions accepted: server body_md from a 409 is not shown; PATCH goes to the id as typed).
   Slice 21 (cloud cat) plan written (`...-f-s21-plan.md`, ΣW 5). Assumptions accepted: unknown file
   name on an existing task exits 1 with git's line (as git mode), a transfer cut midway exits 5 with
   partial stdout. Order: 22, then 21 or 23a, then 23b.
   Slice 22 (cloud log) plan written (`...-f-s22-plan.md`, 2 tasks, ΣW 5), runs after slice 20's
   review. Assumptions accepted: `log <id>` reads /tasks/<id>/log, `log` reads /events with paging;
   line = `<UTC at>  <actor>  <subject>`; one line per event (yman-cloud.md:221 example conflicts
   with the :278 table; the example is likely wrong, raise with the server owner).
   Server yman #103 filed (tag ops return changed ids; until then cloud prints a count line).
   Constraints amended: Idempotency-Key per `send` call, not per Client (server 422 on reuse).
   Open server question: no `url` in CLI row; CLI builds `<url>/tasks/<KEY>-<n>`. Server #101 handles.
   Bug #135: flaky refused_url_refuses_connections (port race).
   Slice 8 plan's 6 open questions ran on its assumptions; user may still override.
   Exit 5 docs land in slice 15: run it before merging to main.
   User answered U4 (0600 credentials.toml, no keyring), U5 (rpassword) and U8 (wording as written) on 2026-12-21.
2. U9 (inbox subcommand `read`) asked; user asked what inbox does — explained, awaiting answer.
   U10 answered 2026-12-21: #120 left out.
3. At the end: a merge of feat/cloud into main approved by the user, then release 0.13.0.

## Decisions already taken
- Slice 6 dead-code (user, 2026-12-21): self-removing `cfg_attr(feature = "cloud", expect(dead_code))`
  on `Target.url`/`project` allowed for slices 6-7; slice 8 removes it.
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
