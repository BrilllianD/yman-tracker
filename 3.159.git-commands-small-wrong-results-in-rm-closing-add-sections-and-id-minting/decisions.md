## 2027-01-01T20:27:15Z — Bronnikov Aleksandr

phase: S8a
decision: rm deletes no leftover file; it names the folder in a warning
why: Done-when allows naming it, and a file such as *.swp can hold unsaved text
evidence: measured: git rm -rq keeps ignored and untracked files, exit 0 (git 2.56.1)
result: open

