# `m.yml`: a comment after null or an empty value becomes data

🔴 A comment after `null` or an empty value in `m.yml` is read as data and written back. The null and empty checks run before the comment is stripped, although docs/storage.md says comments are accepted. `assignee: null  # nobody` (yman itself writes `assignee: null`) gives a person named `null`, and the next write makes it `assignee: 'null'`. `tags:  # none yet` gives one empty tag, and `- # x` gives an empty item. `closed: null  # x` and `type: null  # x` make the task broken, and so does a comment after `tags:` or `attachments:` above a block list. Separately, `seq_value` has no null handling, so `tags: null` and `related: ~` become the items `null` and `~`.

🔵 `null` inside a list or an attachment is read as the word "null". `- null` in `tags` and `by: null` in an attachment go through `read_scalar`, which has no null rule, so a hand edit becomes the string `null` and is written back quoted.

- Where: src/yml.rs:483, src/yml.rs:473, src/yml.rs:719, src/yml.rs:730, src/yml.rs:740; src/yml.rs:730, src/yml.rs:799
- Done when:
  - a table test in `yml.rs` parses `assignee: null # x`, `closed: null # x`, `type: null # x`, `tags: null`, `tags: # x` and `tags: # x` followed by `- a` to `None`, `None`, `None`, `[]`, `[]` and `["a"]`.
  - a unit test reads `by: null` as an empty value and skips or rejects `- null`.
