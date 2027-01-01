# Minor: git commands, repeated values, odd ids, attachments, error texts

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. Adding and removing the same value is committed as a change. `set 3 --tag x --untag x` on a task without `x` leaves the task as it was but prints `tags +x -x`, touches `updated` and commits. `--waits-on 5 --unrelate 5` goes further: the task becomes `blocked` with nothing to wait on.
   - Where: src/commands/set.rs:269, src/commands/set.rs:275
   - Done when: a test for `--tag x --untag x` gets either a usage error or `no changes` with no new commit.

2. `--unlink` and `--unrelate` compare untrimmed values. `--relate " 5"` is trimmed, `--unrelate " 5"` is not, so the removal matches nothing and prints `no changes`.
   - Where: src/commands/set.rs:128, src/commands/set.rs:134
   - Done when: `set 3 --unrelate " 5"` removes the reference to 5.

3. The same id given twice appends the comment twice. `done 3 3 -m x` makes two commits and two identical comments. `show 3 3` removes the duplicate id.
   - Where: src/commands/set.rs:299
   - Done when: a test for `done 3 3 -m x` finds one comment.

4. `log` of a task with a broken or duplicated folder fails. The history does not depend on the folder loading, and it is what the user needs to repair a broken `m.yml`, yet the load error is returned instead.
   - Where: src/commands/log.rs:22
   - Done when: `log 1` with an unparsable `m.yml` prints the history lines.

5. `log <removed id> -n 0` says the task was not found. No lines were asked for, so the empty list is taken as proof that no commit touched the id, and the command exits 4. For an existing id it prints nothing and exits 0.
   - Where: src/commands/log.rs:26
   - Done when: `log 1 -n 0` after `rm -f 1` exits 0.

6. The recovery that a failed `edit` recommends leaves the old folder name. After an invalid save the message says to fix the file and run `yman edit <id>` again. `before` is then read from the already fixed file, so the title looks unchanged and the folder keeps its old slug.
   - Where: src/commands/edit.rs:28
   - Done when: the test at tests/cli.rs:5211 continues with a fixed, changed title plus a second `edit`, and the folder carries the new slug.

7. `detach` of a changed or untracked attachment shows a raw git error. `git rm` without `-f` refuses a file that differs from the index or is not in it, and git's advice (`use --cached`, `-f`) names options that `detach` does not have.
   - Where: src/commands/attach.rs:400
   - Done when: a test edits `f/a.txt`, runs `detach`, and gets a message that names a way out.

8. `attach` errors and leftovers on unusual targets. A copy that fails (source vanished, disk full) reports the bare system error without naming the file. With `--force` and a directory of the same name under `f/`, the directory is moved aside and then cannot be removed, so `.name.yman-attach.0` stays. A name close to 255 bytes cannot be moved aside, because the aside name is longer.
   - Where: src/commands/attach.rs:293, src/commands/attach.rs:214, src/commands/attach.rs:302
   - Done when: a copy error names its source file, and a directory in the way is refused.

9. `comment` does not say where a read error came from. Invalid UTF-8 on stdin gives `stream did not contain valid UTF-8` alone, while `--body-file -` goes through `read_text_source`, which names the source.
   - Where: src/commands/comment.rs:104
   - Done when: the stdin error of `comment` names stdin.

10. `claim` compares the stored assignee untrimmed. A hand-edited assignee with spaces around it is refused as taken by someone else, although `ls` trims the same value when it filters.
   - Where: src/commands/claim.rs:94
   - Done when: `claim` by `ann` succeeds on a task whose stored assignee is `" ann "`.

11. Text typed in the editor is lost when `add -e` or `comment -e` fails later (documented, reconsider). After a bad title, a failed hook or a failed commit, `add -e` deletes the new folder with the typed body, and `comment -e` has already dropped its temp file. The docs describe this as built, but `edit` keeps the text in git mode and cloud mode prints `note: your text is kept in <path>`, so the same user action has two outcomes.
   - Where: src/commands/add.rs:176, src/commands/add.rs:191, src/commands/add.rs:204, src/commands/comment.rs:115, src/commands/comment.rs:125
   - Done when: a test makes the commit fail after `comment -e` and after `add -e`, and the typed text is in a file named on stderr.

12. `tags` and `rm` commit unrelated edits of the tasks they touch. Only `m.yml` changes, but the whole task folder is staged. An uncommitted hand edit of `t.md` in any of those tasks lands in a commit named `tags rename`, or in the removal of another task.
   - Where: src/commands/tags.rs:129, src/commands/rm.rs:68
   - Done when: a test with a dirty `t.md` runs `tags rename` and the commit contains only `m.yml` files.
