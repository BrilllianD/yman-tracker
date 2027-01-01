# Cloud writes: say when the outcome is unknown and which id it was

🟡 A lost write followed by a 429 is reported as a refusal. When the first answer to a write is lost, the retry may get a `429`. The server checks the limit before it looks up the key, and its `docs/api.md` §4 says the refused request may be a retry of a write that already completed. The command then ends as exit 1, `too many requests …; retry in N s`. Exit 1 does not say "may have been applied" as exit 5 does, and a rerun mints a new key, so `add` or `comment` can be applied twice. Exit 1 for a 429 on the second attempt is the written contract (`yman-cloud.md:192-195`), so the fix changes that contract too.

🟡 A write answered 2xx with an unreadable body does not say that it was applied. A `2xx` whose JSON does not parse gives exit 1 and `unexpected answer …; the server may be newer than this yman`, the same as for a read. For a write the change was most likely applied, and the message invites a rerun that applies it again. Tests at tests/cloud.rs:5867 and 7713 pin the sentence for `bulk` and `tags edit`.

🟡 A bulk write that ends in a 5xx does not say that some ids may have changed. The request is `atomic: false`, and the API says a 5xx in the middle ends it after earlier tasks have committed, without listing them. The command prints only the server error. The user cannot tell that part of the list was applied, and a rerun with `-m` repeats the comment on those tasks.

🟡 A cloud bulk failure does not say which id stopped the run. `reopen 1 2 3` in cloud mode can fail with `task status todo is not closed`, where git mode prints `task 2 is not closed (status "todo"); closed statuses: …` (src/commands/set.rs:386). The server sends the id both as `failed.task` and as a parameter (api.md section 8.4), the code leaves the first unread and passes `id: None`, so refusals whose text has no id lose it. The applied ids print their `<id>: …` lines first, in request order, so the failing id is normally the first one without a line; it is ambiguous when an earlier task printed a bare `no changes` (next finding). The sentence is documented (docs/errors.md:281) and pinned (tests/cloud.rs:5626), so both change with the fix.

🟡 `no changes` carries no id in a multi-id run. every other result line starts with `<id>: `, but an unchanged task prints a bare `no changes`, in both modes. `done 1 2 3` with one task unchanged gives a line that can be attributed only by counting, and a task with two change lines breaks the count. Leverage: every parser of multi-id output. The bare form is documented and pinned for one id, so the change is for calls with several ids only.

- Where: src/cloud/client.rs:314, src/cloud/client.rs:327; src/cloud/client.rs:279; src/cloud/verbs.rs:193-199 (pinned by tests/cloud.rs:5830); src/cloud/wire.rs:426-431, src/cloud/verbs.rs:138-144, src/cloud/refusal.rs:156, docs/errors.md:281; src/commands/set.rs:249-252, docs/commands.md:1055, docs/commands.md:1098
- Done when:
  - a stub test of `add` with `Reply::Close` and then a `429` gets an answer that says the write may have been applied (exit 5, or a wait and another try with the same key).
  - a test of `add` answered `200` with `{}` gets a message that says the change may have been applied.
  - a test with several ids and a 503 (and one with a transport failure on both attempts) expects a stderr note that some of the ids may already be changed.
  - a cloud bulk run that fails on its second id prints an error that contains that id, for `tasks.not_closed` and for a refusal with no id in its own text.
  - a multi-id verb with one unchanged task prints a line that names that task, in both modes, and commands.md states the form.
