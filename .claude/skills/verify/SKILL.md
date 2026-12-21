---
name: verify
description: Run the full quality gate for yman-tracker - rustfmt check, clippy with warnings denied, the unit and integration test suites, the symref spike and the docs-site link check - then report exactly what failed. Use before committing, before opening a PR, or whenever asked to check that the repo is green.
---

Run these eight checks in order. Do not stop at the first failure — run all eight,
so the report covers everything at once. `.github/workflows/ci.yml` runs the
same eight in the same order; changing one means changing the other.

```sh
cargo fmt --check          # the pre-commit hook rejects a dirty tree
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings
cargo test                 # unit tests, then the two-clone integration suite
cargo test --no-default-features
# opt-out build pulls no cloud crate
tree=$(cargo tree --no-default-features -e normal --prefix none) || exit 1
if printf '%s\n' "$tree" | grep -E '^(ureq|serde_json|rustls|ring|rpassword|webpki)[ -]'; then
  echo "opt-out build pulls cloud crates"; exit 1
fi
sh scripts/spike-symref.sh # the git invariant the whole design rests on
sh scripts/book.sh         # the docs site; fails on any broken local link
```

## What each failure means

- **`cargo fmt --check`** — `cargo fmt` fixes it. Nothing else to think about.
- **clippy** — must be clean at `-D warnings`; that is the gate, not a
  suggestion. Prefer fixing the code over `#[allow]`; when an allow really is
  right, it needs a comment saying why.
- **`cargo test`** — note *which* suite failed. Unit tests (`src/**`) point at
  pure logic: slugs, folder names, config validation, id generation.
  `tests/cli.rs` drives two real clones against a bare remote, so a failure
  there is usually about git behaviour or an exact output string. Re-run one
  scenario with `cargo test --test cli <name>`.
- **the `--no-default-features` builds** — a `#[cfg(feature = "cloud")]` is
  missing or misplaced: the git-mode tree must compile without `ureq` and
  `serde_json`, and a scenario that asserts the §2.4 refusal must carry
  `#[cfg(not(feature = "cloud"))]`.
- **the opt-out dependency tree** — a cloud crate that lost `optional = true`
  while `[features]` still names it as `dep:<crate>` fails at manifest parse, so
  `cargo tree` exits 1. The `grep` catches a crate the opt-out tree pulls some
  other way, for example one a feature enables by default.
- **`scripts/spike-symref.sh`** — this failing is serious: it means committing
  inside the `.yman` worktree no longer moves `refs/yman/local`, or the ref
  became visible to `git branch`. Say so loudly rather than working around it;
  `src/git.rs` documents why the primary code path depends on it.
- **`scripts/book.sh`** — lists each broken link as `page.html: link (no such
  page)` or `(no such anchor)`. Fix the link in the source (`README.md`,
  `docs/*.md`, `CHANGELOG.md` or `skills/yman/SKILL.md`), or add a new page to
  `docs/SUMMARY.md`. `book: mdbook not found in PATH` means mdBook is missing
  (`cargo install mdbook`, or the release binary `pages.yml` uses); that is a
  setup problem, so report the check as not run rather than passed.

## Reporting

State plainly which of the eight passed and which failed, quote the shortest
decisive line from each failure rather than dumping output, and do not claim the
repo is green unless all eight exited zero.

If a user-facing string changed, check whether `tests/cli.rs` asserts it
verbatim and whether `docs/errors.md` lists it — both need to move in the same
commit as the code.
