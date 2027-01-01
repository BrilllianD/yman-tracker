## 2027-01-01T18:25:51Z — Bronnikov Aleksandr

phase: -
decision: Each script unsets the YMAN_* and GIT_* names at top level; HOME stays real in the evals and no .yman.toml is written
why: the agent under test needs its credentials, and a file would hide a missing unset; once the fixture holds .yman, yman refuses YMAN_URL and YMAN_PROJECT by itself
evidence: inferred: src/cloud/mod.rs:228-236 picks the server only when no .yman was seen
result: open

