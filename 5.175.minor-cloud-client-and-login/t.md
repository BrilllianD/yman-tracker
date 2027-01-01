# Minor: cloud client and login

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. An answer over 10 MiB reads as "cannot reach". `ureq` stops at 10 MiB and the message starts with `cannot reach <url>`, although it goes on with the cause and the size. There is no way to read a larger answer, which needs a very large project.
   - Where: src/cloud/client.rs:274
   - Done when: the message does not say "cannot reach".

2. White space in `YMAN_TOKEN` is kept. `login` trims the token and the environment variable is not trimmed. A trailing newline or carriage return makes an invalid header value, which is reported as `cannot reach <url>`.
   - Where: src/cloud/token.rs:21
   - Done when: `YMAN_TOKEN=$'yms_x\r'` works, or the message names the variable.

3. `login` is silent when `YMAN_TOKEN` wins. With `YMAN_TOKEN` set, `login` prints `logged in …` and `--logout` prints `logged out …`, but the next command still uses the variable. A token rejected during `login` is answered with "set YMAN_TOKEN or run: yman login" (pinned by tests/cloud.rs:1733).
   - Where: src/cloud/login.rs:48, src/cloud/login.rs:33
   - Done when: both commands print a note when `YMAN_TOKEN` is set, and the rejected token gets its own sentence.

4. The same server under another spelling has no token. The lookup compares urls as text. `https://Tracker.example.com` or an explicit `:443` in one repository gives `no token for …` although the user is logged in to that server.
   - Where: src/cloud/token.rs:75
   - Done when: a token stored for `https://t.example.com` is found for `https://T.example.com:443`, or `check_url` refuses the non-canonical forms.

5. A port above 65535 passes the url check. The port is checked for digits only. `http` drops a port that is not a `u16`, and `ureq` then takes the default port, so `https://host:99999` connects to 443.
   - Where: src/cloud/mod.rs:187, src/cloud/mod.rs:177
   - Done when: `check_url_rejects_everything_else` has a row `https://t.example.com:99999`.

6. `login` replaces a symlinked credentials file and drops comments. The rename puts a regular file in place of a symlink (a common dotfiles setup), and the file is rewritten from the parsed table, so comments are lost.
   - Where: src/cloud/login.rs:102
   - Done when: after `login` through a symlink the link still exists and its target holds the token.

7. A 403 or 429 without an error object blames the version. A `429` or `403` page from a reverse proxy reads `unexpected answer …; the server may be newer than this yman`. The status is not shown, and a `Retry-After` header is ignored.
   - Where: src/cloud/refusal.rs:51
   - Done when: a `429` with an HTML body names the status.

8. A 5xx drops the server's reason. Any status from 500 returns before `code`, `detail` and `params` are read. `projects.mirror_unreachable` with its `reason` is printed as `<url> failed (503)`, which hides a mirror that an admin has to repair.
   - Where: src/cloud/refusal.rs:37
   - Done when: a 5xx with a `code` shows that code on the second line.

9. "check .yman.toml" when there is no such file. The sentence is the same when the project came from `init --cloud --project`, `retire --project` or `YMAN_PROJECT`. Tests at tests/cloud.rs:1021 and 1626 pin it for a directory without the file.
   - Where: src/cloud/refusal.rs:171
   - Done when: the hint names the source of the project.

10. Server text is printed unescaped outside `refusal.rs`. `refusal.rs` folds server strings to one line, but notes, the `status` report and attachment names in `log` are printed as they come. A name with a newline or an escape sequence breaks the line format or reaches the terminal.
   - Where: src/cloud/wire.rs:62, src/cloud/status.rs:124, src/cloud/log.rs:388
   - Done when: a note and an attachment name with `\n` and `\x1b[31m` each print as one line without control characters.

11. The proxy variable is not chosen by scheme, and a bad value is ignored. `Proxy::try_from_env` takes the first value that parses out of `ALL_PROXY`, `HTTPS_PROXY` and `HTTP_PROXY`. So `HTTP_PROXY` alone also serves an `https` target, unlike in curl, and a mistyped value means a silent direct connection.
   - Where: src/cloud/client.rs:561
   - Done when: docs/setup.md states the order, and an unparsable proxy value gives a warning.

12. The feed loop does not check that the cursor moves. `yman log` pages until enough lines print or `next` is null. A faulty server that repeats `next` makes it loop forever while `events` grows.
   - Where: src/cloud/log.rs:138
   - Done when: a stub that returns the same `next` twice ends with `unexpected answer`.
