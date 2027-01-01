# Minor documentation drift, all in one pass

🔵 The order of cloud notes is described wrongly. errors.md says server notes print after the command's stdout lines, but `rm` and `attach` print them before. commands.md says "before `removed <id>`, as in git mode", while git mode prints the freed-waiter note after it (src/commands/rm.rs:30-35).

🔵 `note: refreshed N new commit(s)` is not in errors.md. the message is missing from the table that pins every note. Plain `refresh` also prints `up to date` on stdout when nothing happened and nothing on stdout when commits were applied.

🔵 The exit 4 row names only the git source. it says the code comes from `task::find`; cloud mode also produces it from server refusals and from empty ids.

🔵 Environment-only cloud selection is described without its `.yman` exception. All four say that without `.yman.toml`, `YMAN_URL` plus `YMAN_PROJECT` selects cloud mode. In a repository that holds `.yman` the code refuses with exit 1 (src/cloud/mod.rs:234-236), as docs/commands.md:115-118 and docs/errors.md:210 say. The four short texts look wrong.

🔵 README "Configuration" leaves out the cloud settings and the mirror key. README.md:646 announces "Two environment variables", while `YMAN_URL`, `YMAN_PROJECT` and `YMAN_TOKEN` exist and appear only under "Scripts and agents"; the sample `config.toml` has no `[mirror] poke_url`. README, SKILL.md and setup.md also say `YMAN_ACTOR` names comments and attachments only, but it also names decisions (src/commands/decide.rs:63; docs/agents.md:84 is right).

🔵 The list of commands exempt from "not initialized" is out of date. Both say every command except `init`, `hooks`, `git`, `guide`, `completions` and `man` fails with `.yman is not initialized; run: yman init`. `login` and `inbox` refuse with their own message, `retire` runs before detection, and `refresh --quiet` is silent (src/main.rs:79-111). The docs look wrong.

🔵 "Codes 3, 4 and 5" omits code 6. `Taken` (exit 6) is a distinct error type recognised by downcasting too, as the header of src/errors.rs says. A maintainer reading the paragraph would not learn that exit 6 is lost the same way.

🔵 Messages reachable in cloud mode are missing from the catalogue. docs/errors.md has no row for `cannot write <path>: <why>` (`init --cloud` writing `.yman.toml`, and the editor temp file), `cannot create <path>: <why>`, `cannot create a temp file in <dir>: <why>` or `cannot wait for editor "<program>": <why>`. All exit 1 on stderr.

🔵 Git-mode messages are missing while their siblings are pinned. Not in docs/errors.md: six `invalid .yman/config.toml: …` reasons, `note: refreshed <n> new commit(s)`, `nothing claimed: refs/yman/local does not exist`, `renumber aborted; restoring .yman failed too, see: yman git status`, and the `warning: cannot remove|restore …` lines (docs/commands.md:291 mentions those only in passing). Neighbouring messages of the same commands have rows, so a reader takes the absence as "not part of the contract".

🔵 "There is no `serde_json` dependency" is no longer true. `serde_json` is an optional dependency under the default feature `cloud` (Cargo.toml:29, Cargo.toml:34-35). `--json` output is still hand-written, which is what the sentence means. The doc looks wrong.

🔵 `hooks status` values differ inside the docs. docs/commands.md:1448 gives `installed`, `chained`, `foreign`, `unreadable`, `absent`. Twenty lines later the list has no `chained`, and setup.md has neither `chained` nor `unreadable`. The two shorter lists look wrong.

🔵 The leftover-`.yman` warning is not printed by every command. The row says "before every command except `refresh --quiet`". `guide`, `completions`, `man`, `merge-driver`, `init --cloud` and `retire` return before backend detection (src/main.rs:49-81) and do not print it. The doc looks wrong.

🔵 The rule for changing a string names only one of two test files. Both say the strings are asserted in `tests/cli.rs`. Cloud-mode strings are asserted in `tests/cloud.rs`, so a maintainer who follows the rule literally looks in the wrong file.

🔵 Section references to an unnamed document. "api §18", "cloud §9.3", "cloud §6.1, api §8.5" and "cloud §5" point into documents of the server repository that no page here introduces or links. A reader of the published site cannot follow them.

🔵 Position of unknown `m.yml` keys. Both say unknown keys are written back after `related`. The writer puts `type` and `closed` between them (src/yml.rs:63-72), as docs/storage.md:401-402 says. The two sentences look wrong.

- Where: docs/errors.md:364, docs/commands.md:1243, src/cloud/rm.rs:43-44, src/cloud/attach.rs:109-110; src/refresh.rs:105, docs/commands.md:1409; docs/errors.md:44; docs/agents.md:61, skills/yman/cloud.md:4, README.md:514, docs/setup.md:214; README.md:646, README.md:556, README.md:651, skills/yman/SKILL.md:154, docs/setup.md:212; docs/setup.md:31, skills/yman/first-setup.md:3; docs/errors.md:80; src/cloud/init.rs:111, src/cloud/init.rs:115, src/commands/comment.rs:39, src/commands/comment.rs:44, src/commands/comment.rs:48, src/commands/editor.rs:55; src/config.rs:337, src/config.rs:359, src/config.rs:366, src/config.rs:372, src/config.rs:378, src/config.rs:520, src/refresh.rs:105, src/commands/claim.rs:50, src/commands/sync.rs:800, src/commands/add.rs:219, src/commands/attach.rs:93, src/commands/attach.rs:215; docs/commands.md:351; docs/commands.md:1470, docs/setup.md:205; docs/errors.md:366; docs/errors.md:96, CLAUDE.md:44; docs/commands.md:214, docs/commands.md:359, docs/commands.md:427, docs/commands.md:435; docs/storage.md:417, README.md:220
- Done when:
  - both sentences match the code, or `rm` and `attach` print notes last.
  - the note has a row in the errors.md table.
  - the row names both sources.
  - each of the four places names the `.yman` exception or links to the section that does.
  - the README section lists all five variables and `[mirror] poke_url` (or links to where they are), and every description of `YMAN_ACTOR` mentions decisions.
  - both lists agree with the order of checks in `run` of src/main.rs.
  - the sentence names 3, 4, 5 and 6.
  - each of the four strings has a row in docs/errors.md.
  - each string has a row, or docs/errors.md says which kinds of message it leaves out.
  - the sentence says that the output writer does not use `serde_json`.
  - all three places list the same five values, or the later two link to the first.
  - the row limits itself to commands that run backend detection.
  - both sentences name `tests/cloud.rs` as well.
  - the references are introduced once with the document they mean, or replaced by the fact itself.
  - both say the unknown keys come last.
