## 2027-01-01T21:08:50Z — Bronnikov Aleksandr

phase: -
decision: Each cloud command takes its *Args struct apart with a pattern that names every field, and one source test forbids '..' and lists each field dropped with '_'
why: The compiler names the forgotten flag at the place that must decide; a flags table in a test would be a second list that proves nothing about the command
evidence: measured: on a scratch copy of 5884624 a new field in every Args struct gave 35 E0027 errors, one per pattern
result: open

