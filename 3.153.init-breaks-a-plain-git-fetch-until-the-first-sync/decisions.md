## 2027-01-01T20:08:27Z — Bronnikov Aleksandr

phase: plan
decision: Only transport::fetch and transport::push add the fetch refspec; init never adds it from refs/yman/remote
why: They are the only code that sees origin's refs, and every command goes through them
evidence: measured: git remote remove origin leaves refs/yman/remote behind, so it proves nothing about a new origin
result: open

## 2027-01-01T20:08:27Z — Bronnikov Aleksandr

phase: plan
decision: sync and init remove a refspec that 0.16.0 added before origin had the tracker
why: A clone that may not push to refs/tasks/main would otherwise keep a broken git fetch until a hand edit
evidence: measured: git 2.56.1 exits 128 and origin/main does not move with the refspec and no ref on origin
result: open

## 2027-01-02T16:32:51Z — Bronnikov Aleksandr

phase: design
decision: sync, claim and init silently remove the exact refspec line that 0.16.0 wrote too early, and sync adds it back once origin has the tracker; init on an existing .yman no longer restores it
why: the line breaks every plain git fetch while origin has no tracker
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

## 2027-01-02T16:32:51Z — Bronnikov Aleksandr

phase: design
decision: A refspec that cannot be updated gives a warning on stderr and does not change the exit code
why: the next sync tries again and no task data depends on it
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

