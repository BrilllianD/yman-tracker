## 2027-01-01T20:27:15Z — Bronnikov Aleksandr

phase: S8a
decision: rm deletes no leftover file; it names the folder in a warning
why: Done-when allows naming it, and a file such as *.swp can hold unsaved text
evidence: measured: git rm -rq keeps ignored and untracked files, exit 0 (git 2.56.1)
result: open

## 2027-01-01T20:27:15Z — Bronnikov Aleksandr

phase: S8a
decision: A close held back by a broken blocker prints no note and names the broken folder with the existing skipped warning
why: otherwise nobody learns why the task stays blocked; Done-when asks for no note or one that names the task
evidence: inferred: src/plan.rs skips broken folders without a message
result: open

## 2027-01-01T20:27:15Z — Bronnikov Aleksandr

phase: S8a
decision: The id scan drops the pathspec instead of adding --full-history
why: git simplifies history only with a pathspec; same ids, one git log, faster
evidence: measured: 20,001 commits, 4.4 s before and 1.8 s after
result: open

