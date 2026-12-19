## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: Split #123 into two slices (ls+plan Row and task_json first, show View + tags + set second, key check last) and release it alone as 0.11.1
why: one slice would weigh 8 against the cap of 5; a patch release because git-mode output does not change
evidence: inferred: sizing from the code map, 7 files plus two new view types
result: open

