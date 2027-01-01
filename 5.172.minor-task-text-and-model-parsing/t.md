# Minor: task text and model parsing

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. An author prefix may start with `-`. `yman.author = -x` is accepted and mints `-x-1`, which the command line reads as flags, so the task can be addressed only after `--`.
   - Where: src/ids.rs:23
   - Done when: a unit test shows `checked_prefix("-x", …)` failing.

2. Slugs split words in scripts that use other combining marks. `is_combining_mark` covers only the Latin-type blocks. Marks that are not alphanumeric in other scripts, such as the Devanagari virama (U+094D) and Thai tone marks, still become `-` in the middle of a word. Only the folder name is affected.
   - Where: src/task.rs:336
   - Done when: a `slugify` test with a Devanagari word containing U+094D gives one word.

3. A hand-written `## word — text` line starts a new comment. docs/storage.md says an entry starts at a timestamp, but `parse_header` accepts any first token without whitespace. A `## Итог — готово` typed into `d.md` by hand splits the comment and adds one by the author `готово`. Text written by yman is escaped and not affected. The unit tests pin `not-a-time` as a comment, so either the code or the document has to change.
   - Where: src/discussion.rs:183
   - Done when: `parse_header` and the sentence in storage.md agree, with a unit test for a non-timestamp first token.

4. The first line of a comment loses its indentation. `.trim()` removes leading spaces as well as blank lines, so a comment that opens with an indented code block is shown with its first line shifted. The file itself is intact.
   - Where: src/discussion.rs:202
   - Done when: a unit test reads back a comment that starts with four spaces unchanged.

5. `t.md` and `m.yml` are overwritten in place. `std::fs::write` truncates first, so a full disk or a kill during the write leaves an empty or partial file and a broken task. The committed version can be restored from git; an uncommitted hand edit in the same file cannot.
   - Where: src/task.rs:684, src/task.rs:693
   - Done when: both writes go through a temporary file in the same directory and a rename.

6. The "only a comment may follow" check is written twice, and the null path lacks it. `flow_items` and `read_scalar` carry the same line for text after a closing bracket or quote, while `opt_scalar_value`, `seq_value` and `attachments_value` each treat comments in their own way. That is how the comment finding in item 1 came about.
   - Where: src/yml.rs:669, src/yml.rs:837
   - Done when: one helper decides what may follow a value and every value reader calls it.
