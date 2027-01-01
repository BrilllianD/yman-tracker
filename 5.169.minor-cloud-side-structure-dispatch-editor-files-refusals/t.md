# Minor: cloud-side structure, dispatch, editor files, refusals

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. Every command is written twice in `dispatch` for the git-only build. 32 pairs of `cfg` arms exist, and each git-only arm calls `refuse(target, "<name>")`, which ignores the name (`_cmd`). All 32 therefore do the same thing.
   - Where: src/cloud/mod.rs:453, src/cloud/mod.rs:639
   - Done when: the git-only build refuses through one arm or one function without a command name, and the cloud build still fails to compile on an unhandled command.

2. Editor temp-file handling is spread over three modules. `TempFile` lives in `commands::comment`, though `add`, `edit` and `comment` of cloud mode use it; `kept` and `safe_label` live in `cloud::edit` and serve `add` and `comment`. `add` and `edit` each repeat the read-back and title parse.
   - Where: src/commands/comment.rs:18, src/cloud/edit.rs:133, src/cloud/add.rs:125, src/cloud/edit.rs:60
   - Done when: the temp file, its label and the kept-text note are in one module, and no command module imports them from another command.

3. `missing_var_note` recognises a failure by its text. the note about a half-set `YMAN_URL` and `YMAN_PROJECT` appears only when the error text starts with `not inside a git repository`. A rewording of that sentence, or a context added in front of it, removes the note without a compile error.
   - Where: src/cloud/mod.rs:347
   - Done when: the failure is recognised by a type or by a shared constant.

4. The shared row belongs to the git `ls` command and marks a cloud row by `url`. `commands::ls::Row` is the view model of `ls`, `show` and `plan` in both modes, and carries three fields that only cloud mode fills. `cloud_keys` takes a present `url` as the sign of a cloud row. `wire.rs` depends on a command module for it.
   - Where: src/commands/ls.rs:18, src/commands/ls.rs:37, src/commands/mod.rs:84, src/cloud/wire.rs:14
   - Done when: the row type is in a module that is not a command, or a comment on it states that `url` decides whether the three keys print.

5. `refusal.rs` repeats routes, flags and limits of `decide` and `comment`. the sentences for too long values depend on comparing `sent.path` with route literals that the commands write separately, and on the limits 8000 and 200 kept here. A changed route falls back to `decision: too_long` without a compile error.
   - Where: src/cloud/refusal.rs:217, src/cloud/refusal.rs:218, src/cloud/refusal.rs:221
   - Done when: each of the two routes is one constant used by the command and by `refusal.rs`.

6. `BodyConflict` sits in `client.rs`, which neither builds nor reads it. only `refusal.rs` constructs the marker and only `edit.rs:104` downcasts it. It is one reason why `client` and `refusal` import each other; the other is `unexpected`.
   - Where: src/cloud/client.rs:619
   - Done when: the marker is defined in `refusal.rs` or `errors.rs`.

7. The `unexpected answer` sentence is typed four times. `client::unexpected` (src/cloud/client.rs:582) exists for this pinned sentence, and `refusal` and `retire` call it, but these three write it again.
   - Where: src/cloud/inbox.rs:183, src/cloud/status.rs:56, src/cloud/verbs.rs:207
   - Done when: the sentence has one definition in non-test code.

8. `edit` and `add -e` repeat the reading of the edited file. The same read, parse and keep-the-text steps, different only in the message suffix.
   - Where: src/cloud/edit.rs:67-82, src/cloud/add.rs:128-147
   - Done when: one function serves both, and the existing tests pass unchanged.

9. Small repeated checks. Each copy is short, but the message texts are a documented contract and can drift apart.
   - Where: src/cloud/inbox.rs:181-186 and src/cloud/verbs.rs:206-209 (the "unexpected answer" text, although `client::unexpected` exists); src/cloud/set.rs:46-55, src/cloud/verbs.rs:120-127, src/cloud/comment.rs:93-97 (trim and "empty comment"); src/cloud/attach.rs:55-62, 129-136, src/cloud/show.rs:80-87 (moved note)
   - Done when: each text is produced in one place.
