## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: The refusing dispatch of wave 1 keeps refresh --quiet silent with exit 0, detection errors included
why: global git hooks run refresh --quiet in every checkout; main.rs:64 and spec 6.4 promise silence
evidence: inferred: src/main.rs:62-72, yman-cloud.md 6.4
result: open

## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: src/cloud reads the linked worktree's .git file, gitdir and commondir itself instead of calling repo::read_gitdir_file
why: rule 1 of spec 9.2 forbids src/cloud importing repo
evidence: inferred: yman-cloud.md 9.2 rule 1
result: open

## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: yman cat ships in its own slice before detection, so the exhaustive cloud command table lists Cmd::Cat from day one; R2 = 0.12.0 bundles #124 with #115, #116 config and cat
why: the table must name every Cmd variant; only one cloud slice per release
evidence: inferred: spec 9.2 rule 4, 9.5
result: open

## 2026-12-20T11:32:36Z — Bronnikov Aleksandr

phase: -
decision: detect() keeps the constraint signature and prints .yman.toml unknown-key warnings; a sibling detect_quietly() serves refresh --quiet; both wrap one private resolve(start, env)
why: refresh --quiet must stay silent and the fixed detect() signature has no quiet input; Target has no warnings field and backend=git returns None
evidence: inferred: src/main.rs:66,98; outline constraints Detection section
result: open

## 2026-12-20T11:32:36Z — Bronnikov Aleksandr

phase: -
decision: The missing-variable note is printed by main() after the error line, only when the error starts with 'not inside a git repository', the walk found no .yman.toml and exactly one of YMAN_URL/YMAN_PROJECT is set
why: wave 1 constraint puts the note after the error; spec 2.2 rule 5 applies only with no file; the error keeps its type and exit code
evidence: inferred: yman-cloud.md 2.2 rule 5, src/repo.rs:222-224, src/main.rs:36
result: open

## 2026-12-20T11:32:36Z — Bronnikov Aleksandr

phase: -
decision: An empty YMAN_URL or YMAN_PROJECT counts as unset; a .yman.toml without backend is an error, never git mode
why: VAR= yman ... is the shell idiom to switch a variable off; a file that exists but names no backend must not fall through to git mode
evidence: guess: spec 2.1 lists no rule for either
result: open

## 2026-12-20T11:32:36Z — Bronnikov Aleksandr

phase: -
decision: After finding .yman.toml below the repository root, the walk keeps climbing to the first .git only to learn whether that repository (or its main checkout) has a .yman entry
why: Target.leftover and rule 4 need the repository root, and a file may sit in a subdirectory
evidence: inferred: yman-cloud.md 2.2 items 1 and 4, 2.3
result: open

