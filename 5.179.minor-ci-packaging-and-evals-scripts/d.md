## 2027-01-01T19:36:38Z — claude-code

From the second review of slice S1, all minor: scripts/package.sh runs 'git log -1' with an inherited GIT_DIR, so the tarball time can come from another repository; skills/yman/evals/README.md says all GIT_* variables are cleared, the scripts clear a fixed list; the script guard in tests/cli.rs matches text, so an unset inside a function, or a git call added above the unset block, passes it, and a checkout that lost skills/yman/evals skips those checks; the explicit-done test in src/config.rs should put the unusable status last.

