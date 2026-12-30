# M6 slice 9: Decisions in cloud mode

Slice 9 of ~/work/plans/ymc-roadmap/d/outline.md in the plans of yman-tracker-server; shared rules in outline-constraints.md beside it.

Boundary: yman `src/cloud/`.
Not here: `yman path` (stays refused); `retire` (Slice 10).
Depends on: none.
1. `decide` and `decisions`. W 4 (base 2; +2 new interface). Both work in cloud mode with the output of git mode; against an older server they fail as in constraints 6. Commands, errors and skill documents follow.
2. `show` and `log`. W 2 (base 2). `show` gives the real count, 0 when the server sends none; `log` prints `task(<id>): decide`.
3. Key check: both modes print the same.
W 1 (base 1). The same entries through the stub and through git give equal text and JSON. Planted defect: print `phase` as null.
ΣW = 7. Produces: the client half of decisions.
Must not break: if cloud mode prints decisions differently, scripts and agents break on the day of the conversion.
Kind: invariant
