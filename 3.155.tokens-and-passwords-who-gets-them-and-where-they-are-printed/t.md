# Tokens and passwords: who gets them and where they are printed

🟡 `YMAN_TOKEN` goes to any server that a repository names. A token from the credentials file is tied to its url, but `YMAN_TOKEN` is returned for every url, and the url comes from the `.yman.toml` of the current repository. With the variable exported, one read command in an untrusted clone sends the token to the host that clone names. The precedence is documented (docs/commands.md:151); the exposure is not.

🟡 A refused url is printed with its password. `invalid_url` repeats the whole value. `init --cloud https://user:secret@host`, the same value in `YMAN_URL` or in `.yman.toml` print the password to stderr, and so to CI logs. Only `retire` hides it (src/cloud/mod.rs:393).

🟡 Credentials in the origin URL are hidden on push and shown elsewhere. `push` passes everything through `redact`, `fetch` prints git's stderr as it came, and `init` prints the origin URL in full, so `https://user:token@host/…` reaches the terminal and CI logs on every `init`. Git itself may already mask addresses in some fetch errors; that was not checked. Cost in locality: hiding is the job of whoever prints, not of `transport`. The fetch half is documented (docs/errors.md:27-31: git's output is verbatim except for pushes and `retire`), so that sentence changes with the fix. The `init` half is documented nowhere and is the stronger one.

🟡 Two logins at the same time lose a token. The table is read before the prompt and the request, and is written after them without a lock or a second read. A `login` to server A that finishes while a `login` to server B waits at its prompt is overwritten. The temp name is fixed, and a stale temp file is removed first, so one process can also rename the other's half-written file into place.

- Where: src/cloud/token.rs:21; src/cloud/mod.rs:203, src/cloud/init.rs:65, src/cloud/mod.rs:284; src/transport.rs:190, src/commands/init.rs:386, src/commands/init.rs:392, src/commands/init.rs:469; src/cloud/login.rs:27, src/cloud/login.rs:89
- Done when:
  - a test with `YMAN_TOKEN` set and a `.yman.toml` url that the user never approved shows no `Authorization` header sent (for example, the token is tied to a url by a second variable), or docs/commands.md states the risk next to the precedence rule.
  - a test for each of the three sources with `https://user:secret@host` finds no `secret` in stderr.
  - `yman init` in a repository whose origin is `https://u:secret@host/r.git` prints no `secret`, and a failed fetch goes through `redact`.
  - a test that stores another server's entry between the load and the store finds both entries after `login`, and temp names are unique per process.
