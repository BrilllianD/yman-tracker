# Version 2 without `statuses.terminal` hides closed tasks; a future version reads as a type error

🔴 Version 2 without `statuses.terminal` archives tasks where yman cannot find them. The directory-name rule runs only on an explicit `statuses.terminal`. When the key is absent, the terminal status is the done status (by default the last of `statuses.list`), and `archive_dir` returns it unchecked. With `version = 2` and a last status such as `готово` or `won't fix`, closing a task moves it to `.yman/готово/…`. `task_dirs` and `task_path_of` descend only into names that pass `is_status_dir_name`, so the task disappears from `ls`, `show` and id lookup. It shows when a version 1 tracker with such a list gets only its `version` line raised. The files stay in git. The version 1 trackers on this machine all end in `done`, so none is exposed today.

🟡 A future config version is reported as a type error. The typed parse runs before the version check, so a version 3 file, if that version ever drops or retypes a required key, makes this yman print `missing field …` instead of `unsupported version 3`. `tombstone` (config.rs:53-56) already works around the same order for version 0. Cost in leverage: storage.md:764-768 relies on this refusal when a tracker moves up a version, and binaries already released cannot be corrected.

- Where: src/config.rs:416, src/config.rs:424, src/config.rs:271, src/config.rs:308; src/config.rs:497-501, src/config.rs:330
- Done when:
  - a unit test shows `Config::parse` rejecting `version = 2`, `list = ["todo", "doing", "готово"]` and no `terminal`, with the "usable directory name" error.
  - a file with `version = 3` and no `statuses.default` prints `unsupported version 3 (this yman understands 1 and 2)`.
