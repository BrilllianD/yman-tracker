# M6 slice 10: yman retire

Slice 10 of ~/work/plans/ymc-roadmap/d/outline.md in the plans of yman-tracker-server; shared rules in outline-constraints.md beside it.

Boundary: a new module of yman `src/cloud/`, its command line entry, plumbing calls in `src/git.rs`.
Not here: `.yman.toml` in the source branch and removing `.yman` (people, by the text of the dialog).
Depends on: none. Runs after Slice 9, in the same checkout.
1. The command. W 5 (base 3; +2 new interface). In a clone it replaces the tracker head by the tombstone; after that `yman sync` of another clone stops with the moved hint. Behaviour: constraints 5.
2. Key check: only the converted head is replaced.
W 1 (base 1). With one more commit on the remote, also one that arrives between check and push, nothing is pushed and the commit is named. Planted defect: push with `--force`.
ΣW = 6. Produces: the tombstone for Slice 12.
Must not break: if the command covers a commit the server never read, that work disappears without a word.
Kind: invariant
