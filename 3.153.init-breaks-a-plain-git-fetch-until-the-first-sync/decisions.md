## 2027-01-01T20:08:27Z — Bronnikov Aleksandr

phase: plan
decision: Only transport::fetch and transport::push add the fetch refspec; init never adds it from refs/yman/remote
why: They are the only code that sees origin's refs, and every command goes through them
evidence: measured: git remote remove origin leaves refs/yman/remote behind, so it proves nothing about a new origin
result: open

