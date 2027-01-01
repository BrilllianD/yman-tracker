# Minor: CI, packaging and evals scripts

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. CI does not check that `Cargo.lock` is current. No cargo call has `--locked`. A lock file out of step is updated silently in CI and fails first in scripts/package.sh:68.
   - Where: .github/workflows/ci.yml:59, 63, 67, 71, 76
   - Done when: the cargo calls in CI use `--locked`.

2. The declared minimum Rust version is never built. `rust-version = "1.89"`, but CI uses only 1.98.1 and its comment says "at least 1.88". Use of a newer standard library function would break users of 1.89 unnoticed.
   - Where: Cargo.toml:5, .github/workflows/ci.yml:16
   - Done when: a CI job runs `cargo check --locked` with 1.89.

3. The release path and the eval self-test are not run in CI. The packaging script runs for the first time at a release. The self-test needs no model and is in neither CI nor the local gate; it covers 5 of 11 cases while its header says every case.
   - Where: scripts/package.sh, skills/yman/evals/selftest.sh:2-4, .github/workflows/ci.yml
   - Done when: CI runs both, and the header matches the coverage.

4. An unknown `--case` reports success. A mistyped case name gives `0 run(s), 0 failed` and exit 0.
   - Where: skills/yman/evals/run.sh:58-60, 151-153
   - Done when: `run.sh --case nosuch` exits non-zero and names the case.

5. `package.sh` does not check what it packages. It does not check for a clean tree, a tag on HEAD, or a changelog entry for the version. It looks for the binary only in `$CARGO_TARGET_DIR` or `target/`, so a `build.target-dir` in the cargo configuration can package an old binary. The required glibc is not stated. Line 113 repeats the check at 63-65.
   - Where: scripts/package.sh:68-74, 113
   - Done when: a dirty tree or a missing changelog entry stops the script, and the binary path comes from cargo.

6. The evals can test an old binary. An existing `target/debug/yman` is used without a build.
   - Where: skills/yman/evals/run.sh:42-46, skills/yman/evals/selftest.sh:11
   - Done when: the scripts build first or print the binary's version and time.

7. CI hardening. mdBook is downloaded and piped into tar with no checksum. `ci.yml` has no `permissions` block and no `timeout-minutes`. Only Ubuntu is tested.
   - Where: .github/workflows/ci.yml:37, .github/workflows/pages.yml:36
   - Done when: the checksum is verified and both settings are present.

8. Small script faults. A relative `YMAN_BIN` passes the check and fails after the `cd`; `CARGO_TARGET_DIR` is ignored; `spawns` hides a failing command behind `|| true` and still prints a number. The book link check covers `href` and not `src`. A failed eval setup sends its output to `/dev/null`.
   - Where: scripts/synthetic-project.sh:61-69, 164-170; scripts/book.sh:81-103; skills/yman/evals/run.sh:74
   - Done when: each case gives an error that names the cause.
