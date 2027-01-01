## 2027-01-01T19:31:48Z — Bronnikov Aleksandr

phase: -
decision: Pin merge.conflictStyle=diff3 in merge_remote for every file of a sync merge instead of an entry-wise union
why: Two lines fix every append case, also --continue, renamed folders and hostile user config; the entry-wise union needs a rename-aware blob lookup and its only gains are no duplicate of an entry both sides hold without a base and no return of a removed last entry
evidence: measured: 23 merge cases on git 2.56.1 and 2.39.5; 1783 random append merges lose an entry in 550 by default and in 0 with diff3; full cargo test green with the pin after two resolver tests were adapted
result: keep

