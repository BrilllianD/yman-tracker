# Pin show's single d.md read and set's print-after-commit order with tests

Slice 2 review of #123 (~/mem/projects/yman/notes/2026-12-20-cloud-s2-findings.md), two minor test gaps; the code is right.

- F1: no test catches View::of reading d.md twice (src/commands/show.rs:76). A scenario with a malformed d.md asserting exact stderr of show would pin a single warning.
- F2: no test pins that set prints change lines after the commit (src/commands/set.rs:222). A scenario where the commit fails (e.g. a failing signer) asserting no change line on stdout would pin it.

- Where: tests/cli.rs
- Done when: both scenarios exist and go red on the planted defects named above.
