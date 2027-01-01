# Command line: values that start with `-`, and a closed output pipe

🟡 A value that starts with `-` is refused. `yman comment 3 -m "- item"` and `yman set 3 --body "- [ ] step"` stop with `unexpected argument '- ' found` and exit 2, because no text option sets `allow_hyphen_values`. Markdown lists are normal content here and agents pass them often; the tip clap prints does not lead to the working form `-m="- item"`, and the docs do not mention it. The same holds for the text options of `add`, `state set` and `decide`.

🟡 A closed output pipe stops a multi-id command half way. SIGPIPE has its default action for mutating commands too. In `yman done 1 2 3 | head -1` the write for a later id kills the process after that id's commit, so the remaining ids are never processed and autosync is skipped, with no message. With `2>&1`, the note at line 203 is written between `git mv` and the commit, so the kill can leave a staged, uncommitted move that nothing undoes. docs/errors.md:52-56 covers readers only.

- Where: src/cli.rs:496, src/cli.rs:431, src/cli.rs:428, src/cli.rs:240, src/cli.rs:529, src/cli.rs:608; src/commands/set.rs:254, src/commands/set.rs:203, src/main.rs:32
- Done when:
  - a test runs `comment 1 -m "- item"` and finds `- item` in `d.md`.
  - a test runs `done 1 2 3` with a closed stdout and finds three closed tasks and a clean `.yman`.
