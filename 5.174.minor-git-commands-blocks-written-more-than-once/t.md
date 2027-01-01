# Minor: git commands, blocks written more than once

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. The full `SetArgs` literal is written twice. Both list every field with its empty value, so each new `set` flag must be added in both places, by hand.
   - Where: src/commands/claim.rs:109, src/commands/set.rs:310
   - Done when: both callers name only the fields they set, for example through `Default`.

2. `m.yml` is restored by the same block twice in `attach`. The write-back, its warning and `placed.undo()` are verbatim copies on the two failure paths.
   - Where: src/commands/attach.rs:91, src/commands/attach.rs:142
   - Done when: one function restores both.

3. The attachment lookup and its refusal are written twice. `cat` and `detach` repeat the "no attachment" lookup and the "not a plain file name; edit m.yml by hand" text.
   - Where: src/commands/cat.rs:12, src/commands/attach.rs:384
   - Done when: both call one helper that returns the entry and its path.

4. Touch, write, stage and commit is repeated in six commands. Each command decides on its own what to stage, which is how the folder-wide staging in item 3 spread.
   - Where: src/commands/comment.rs:122, src/commands/decide.rs:71, src/commands/attach.rs:403, src/commands/edit.rs:31, src/commands/tags.rs:125, src/commands/rm.rs:68
   - Done when: one helper on the task does the sequence and the commands pass the subject.

5. Column widths are computed in three places. `table.rs` owns the width rule and the row join, but the width loop is copied in `ls` and `plan`, and `tags` pads with its own code.
   - Where: src/commands/ls.rs:201, src/commands/plan.rs:104, src/commands/tags.rs:63
   - Done when: the three call one width function in `table.rs`.
