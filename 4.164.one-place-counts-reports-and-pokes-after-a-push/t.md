# One place counts, reports and pokes after a push

🟡 What follows a push is decided again by every caller. Each caller reads `REMOTE` before the push, builds the range, counts, reports and decides whether to poke the mirror, and they differ: autosync never pokes, so with `yman.autosync = push` the mirror is never told early about ordinary changes. Cost in leverage: one place could count and decide; `transport::push` resolves only `LOCAL` today and would have to read `REMOTE` before it overwrites it. storage.md is the wrong side for `claim`: it says only `yman sync` pokes, while docs/commands.md and the code say `claim` does too.

- Strength: Worth exploring
- Where: src/commands/sync.rs:374-381, src/commands/sync.rs:877-886, src/commands/claim.rs:52-65, src/autosync.rs:32-49, docs/storage.md:695-697
- Done when: `PushResult` carries the number of commits published, no caller reads `REMOTE` before a push, and storage.md §7 lists exactly the commands that poke.
