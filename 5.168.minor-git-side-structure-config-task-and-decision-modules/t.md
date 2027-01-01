# Minor: git-side structure, config, task and decision modules

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. `init` rewrites an existing `.yman` without the clone lock. The repair paths write only when HEAD is not on `LOCAL` or the history is half made, and `preflight` refuses every other writer in those states. What is left: two `init` runs at once, and the `reset --hard` at src/commands/init.rs:165 beside a writer that started right after the first commit of a fresh tracker that lost the race for origin.
   - Where: src/cli.rs:801-803, src/commands/init.rs:165, src/commands/init.rs:204, src/commands/init.rs:255-256, src/commands/init.rs:280-282
   - Done when: `init` takes the lock before it writes.

2. Four of the five predicates over `Cmd` still have a silent default. Only `is_mutating` is exhaustive. The rest of this finding from the October review still shows in the code: a new command gets no lock, a lazy refresh, strict config and preflight without anybody deciding so.
   - Where: src/cli.rs:802, src/cli.rs:807, src/cli.rs:841, src/cli.rs:849
   - Done when: adding a variant to `Cmd` fails to compile until its lock, refresh, config and preflight behaviour are stated.

3. Shared core still lives inside command modules. `claim` runs on `sync`'s pull, snapshot and poke, and `decide` and `status` call into `init`. It is a residue of an October finding that was fixed for paths and renumbering; the cost is small today because each lender has one borrower or two.
   - Where: src/commands/sync.rs:405, src/commands/sync.rs:437, src/commands/sync.rs:911, src/commands/init.rs:15, src/commands/decide.rs:62, src/commands/claim.rs:40-42
   - Done when: no file in src/commands calls a helper defined in `sync.rs` or `init.rs`.

4. Taking back a failed write has four owners. Three of them spell "reset hard, then clean" or a part of it by hand, with different reporting when the rollback fails. In `init` the `update-ref` after `reset --hard` repeats what the reset did, because HEAD is the symbolic ref. All of them run on an error only: Ctrl-C outside an editor leaves half-written files that the next `sync` commits as `yman: snapshot local changes`.
   - Where: src/commands/mod.rs:254-271, src/commands/sync.rs:793-804, src/commands/claim.rs:135-139, src/commands/init.rs:165-168
   - Done when: one function restores `.yman` to a given commit and the four places call it.

5. The rules of a decision are kept by the command, not by `decisions.rs`. `append` writes whatever it gets, while `parse` drops a record with an unknown class or result as unreadable. The result words are listed in `decisions.rs` and again in `ResultArg`, and the class words again in the error text at decide.rs:38, so a result added to the enum alone is written, committed and then skipped with a warning by every reader.
   - Where: src/decisions.rs:10-11, src/decisions.rs:34, src/decisions.rs:100, src/cli.rs:505-521, src/commands/decide.rs:16-55
   - Done when: the result and class words are listed once, and a test writes each `ResultArg` through `append` and reads it back.

6. Two time orders and a pass-through in the entry log. `decisions::sort_by_time` and `discussion::sort_by_time` are separate implementations; the first puts an unreadable time first, the second keeps its place (harmless today, since `decisions::parse` refuses such a time). `discussion::read_for_display` only adds a file name to `read_text`.
   - Where: src/decisions.rs:127, src/discussion.rs:150, src/discussion.rs:25-27
   - Done when: the entry log has one ordering function and one reading function.

7. `task.rs` holds text hygiene and the clock beside folder access. `one_line`, `is_unsafe_char`, `clean_title`, `format_ts` and `cmp_id` need no task folder, and cloud mode uses this module too. The module is still cohesive enough to work in; the cost is only in finding things.
   - Where: src/task.rs:17-23, src/task.rs:232-303, src/task.rs:749
   - Done when: the text and time helpers can be read without opening the folder code.

8. Small leftovers in the interfaces. `Context.wt_gitdir` is public though its comment asks to read it through the accessor; `init` repeats the literal `"lazy"` and the three file names that are constants in `task.rs`; the comment on `Meta::closed` cites "rules 3, 4, 7" of a contract the repository does not number; `FolderName` guards its priority but leaves `id` and `slug` open.
   - Where: src/lock.rs:48, src/repo.rs:53-54, src/commands/init.rs:190, src/commands/init.rs:12, src/task.rs:36-37, src/task.rs:162-166
   - Done when: each of the six lines uses the accessor, the constant or an existing document section.

9. The rule for stamping `closed` is spelled in two commands. `Meta.status` and `Meta.closed` are both public, and a command that sets the first must know the rule for the second. Two writers agree today; a third that forgets gets the history fallback, which finds only `set` subjects.
   - Where: src/commands/set.rs:219-224, src/commands/add.rs:117-119
   - Done when: one function in `task.rs` sets the status and `closed` together, and both commands call it.

10. The schema is listed three times and the text is parsed four times. The key table, the serde structs and `render` must be changed together; a key added to the structs only is applied and also reported as `unknown key … ignored`. The raw text is parsed again for the tombstone, the poke URL and the unknown keys.
   - Where: src/config.rs:95-105, src/config.rs:76-91, src/config.rs:527-557, src/config.rs:38, src/config.rs:58, src/config.rs:110
   - Done when: a test fails if a field of the config structs is missing from `KNOWN_KEYS`.

11. `mirror` that is not a table is ignored without a word. `mirror = "https://…"` is neither applied nor reported: `poke_url` returns `None` and `unknown_keys` skips a known key with a wrong shape. The document promises that a mistake in this file is visible, so the code is the wrong side.
   - Where: src/config.rs:41-43, src/config.rs:119, docs/storage.md:702-705
   - Done when: `mirror = "x"` fails the load or prints a warning.

12. `save` and `render` look general but fit only a fresh config. `render` does not escape status names and drops `[mirror]` and unknown keys. Its only caller outside tests writes `Config::new`, so nothing is lost today; the public name invites a later command to load, change and save.
   - Where: src/config.rs:527-557, src/config.rs:595, src/commands/init.rs:252
   - Done when: the name or the signature allows only a new config to be written.
