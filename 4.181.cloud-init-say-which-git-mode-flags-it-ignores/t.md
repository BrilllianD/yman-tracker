# Cloud init: say which git-mode flags it ignores

In cloud mode plain `yman init` accepts `--hooks`, `--remote`, `--id-scheme`, `--author`, `--offline`, `--refresh` and `--autosync` and ignores them in silence. The person does not learn that `--hooks` installed nothing or that `--remote` was not used. The owner chose a note on 2027-01-02 (point 20 of the audit run, decision on #163).

- Where: `src/cloud/init.rs` (`run`, the `InitArgs` pattern that drops every field), `docs/commands.md` §4 and `init`, `tests/cloud.rs` (`cloud_decides_about_every_flag` lists the dropped fields with their reasons)
- What: one `note: ` line on stderr that names the flags that were given and ignored. stdout and exit code 0 stay as they are.
- Done when: a cloud test with two of the flags sees both names in one note, a test without them sees no note, and `docs/commands.md` says so.
