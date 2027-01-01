# Minor: CLI contract, help, mode-only flags, exit codes, JSON names

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. Help does not say which commands and flags belong to one mode. only `claim -a` says "(git mode only)". The git-only flags of `init`, and `path`, `git`, `hooks`, `sync`, `refresh`, carry no mark although they refuse or do nothing in cloud mode; `log -n` says "How many commits" though cloud prints events; the multi-id line of `after_help` omits `show`.
   - Where: src/cli.rs:342, src/cli.rs:561, src/cli.rs:18
   - Done when: `yman init --help`, `yman path --help` and `yman log --help` each state the cloud behaviour in the one-line text.

2. Plain cloud `init` ignores git-only flags in silence (documented decision, reconsider). docs/commands.md:723-726, the module doc of src/cloud/init.rs and the test `cloud_init_ignores_git_flags` state this on purpose, while `--cloud` refuses the same flags (src/cli.rs:214). A `note:` that names the ignored flag would close the difference.
   - Where: src/cloud/mod.rs:454, src/cloud/init.rs:22-26, src/cli.rs:214, docs/commands.md:723-726
   - Done when: the note is printed, or the decision is confirmed.

3. `dir` names a folder that does not exist in cloud mode. the docs define `dir` as relative to `.yman`, and the cloud paragraphs of `ls`, `show` and `plan` do not say that it is only a name there. `attached x -> <dir>/f/x` reads as a local path. A task without a server folder name gives `dir: ""`, a case the docs do not mention.
   - Where: docs/commands.md:347, docs/commands.md:422, src/cloud/show.rs:206, src/cloud/show.rs:251, src/cloud/attach.rs:111-117
   - Done when: the cloud paragraph of `ls` or `show` says that `dir` names no file and can be empty, and points to `cat`.

4. A wrong id together with a wrong argument exits differently. git mode looks the task up first (exit 4), cloud mode checks arguments and the editor first (exit 1). commands.md states the resulting exit code for `comment` and `decide` only.
   - Where: src/cloud/edit.rs:52, src/cloud/attach.rs:38-50, src/cloud/set.rs:28-56, src/commands/edit.rs:8
   - Done when: one general sentence in commands.md states the rule for all cloud writes.

5. `init --cloud ""` and `retire --cloud ""` exit differently. the same flag with an empty value is exit 1 in `init` and exit 2 in `retire`, because only one has the non-empty parser.
   - Where: src/cli.rs:214-215, src/cli.rs:183
   - Done when: both exit 2.

6. Four names for a timestamp in JSON. a creation time is `created` on a task, `ts` on a discussion entry and a decision, `added` on an attachment and `created_at` on a notification. Task 99 does not list this one.
   - Where: docs/commands.md:342, docs/commands.md:412
   - Done when: task 99 includes it, with a decision to keep or rename.

7. `comment` has no `--body-file`. `add`, `set` and `state set` take `--body-file <path|->`; `comment` takes long text only through an implicit read of stdin, which blocks on a pipe that is never closed.
   - Where: src/cli.rs:490-501
   - Done when: `yman comment <id> --body-file -` works in both modes, or the docs say why it is absent.

8. Server field names reach the user. validation refusals outside `comment` and `decide` print the request's field name and a code, for example `title: too_long`, without the limit or the flag to change.
   - Where: src/cloud/refusal.rs:232
   - Done when: a too long title is refused with a sentence that names the limit.
