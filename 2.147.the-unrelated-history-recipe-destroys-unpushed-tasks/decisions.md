## 2027-01-01T19:31:48Z — Bronnikov Aleksandr

phase: -
decision: The recipe deletes refs/yman/local with the backup ref as expected old value, before it removes .yman
why: A recipe pasted a second time, or after new commits, then stops before anything is removed
evidence: measured: second run exits 1 with cannot lock ref and the new task and the backup are intact
result: keep

## 2027-01-01T19:31:48Z — Bronnikov Aleksandr

phase: -
decision: A shallow refs/yman/remote still prints the unrelated-history recipe
why: C3 reads exit 1 of merge-base as no common history, and the recipe now keeps local work in the backup ref
evidence: measured: git fetch --depth 1 of refs/tasks/main makes merge-base exit 1
result: open

