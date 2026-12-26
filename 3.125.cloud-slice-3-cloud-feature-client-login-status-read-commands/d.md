## 2026-12-21T12:28:57Z — Bronnikov Aleksandr

Token half done on feat/cloud: credentials.toml reading (fd1e645, e242979), yman login and --logout (607f657, bc37f10, 222bab4), credentials key check (42175c1, 46650ad). Read commands follow in slices 11-13.

## 2026-12-21T14:16:35Z — Bronnikov Aleksandr

Exit 5 is now on every agent surface (after_help, docs/agents.md, skills/yman/SKILL.md, README): 50fd73f, 2d8ad55. Feat/cloud may merge to main once the user approves.

## 2026-12-26T16:08:17Z — claude-code

Closed from the client check of yman-tracker-server (its epic 137, 2026-12-26). Read commands ran against a real local server with the released 0.13.0 (scripts/yman-check.sh there) and have stub tests in tests/cloud.rs; the --no-default-features dependency tree of v0.13.0 is the same as of v0.11.0; 117 is closed; released in 0.13.0. Known differences are filed: 141 here, 140 and 141 there. Not rerun for this closing: the git-mode suite in both builds.

