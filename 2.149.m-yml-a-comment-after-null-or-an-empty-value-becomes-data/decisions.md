## 2027-01-01T18:25:51Z — Bronnikov Aleksandr

phase: -
decision: A list item without a value (null, ~, only a comment, a bare dash) is skipped, not rejected
why: it matches tags: null reading as an empty list, and a hand edit does not make the task broken; a quoted '' stays an empty item
evidence: inferred: the writer always quotes an empty item and the word null (src/yml.rs:175-220), so no file yman wrote changes meaning
result: open

