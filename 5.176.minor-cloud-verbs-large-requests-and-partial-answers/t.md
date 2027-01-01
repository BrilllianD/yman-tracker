# Minor: cloud verbs, large requests and partial answers

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. `show` with more than 100 ids prints nothing when a later request fails. The `?` drops the tasks already read. A missing id in the same place prints the tasks before it, so two failures of one list behave differently.
   - Where: src/cloud/show.rs:47
   - Done when: a test with 101 ids and a 503 on the second `get-many` expects the first 100 tasks on stdout, then the error and exit 5.

2. `show` prints nothing when only the actor list fails. The tasks are already read, and the list only turns uuids into handles. `inbox` falls back to the uuid in the same situation; `show` fails with exit 5.
   - Where: src/cloud/show.rs:70 (pinned by `cloud_show_actors_server_error_exits_5`)
   - Done when: the test expects the task with the fallback name, or docs/commands.md:425-435 states that the actor list is required.

3. `attach` loads the whole file before it knows the size is allowed. The length from `source` is discarded, each file is read into memory, copied into the multipart body and scanned for the boundary. Only then is the limit asked for. A multi-gigabyte file is read in full, about twice over in memory, to be refused at 50 MB.
   - Where: src/cloud/attach.rs:40, 47-48, 85-91, 176, 201-205
   - Done when: the limit is compared with the file's metadata length before the read; a test with a sparse file over the limit gets the refusal without the file being read.

4. The size limit addition can overflow. `max + BODY_SLACK` panics in a debug build and wraps in a release build when the server sends a `max_upload_bytes` near `u64::MAX` (a plausible "no limit").
   - Where: src/cloud/attach.rs:95
   - Done when: a test with `max_upload_bytes: 18446744073709551615` uploads the file.

5. More than 500 ids in a bulk command give a raw server code. The list is neither split nor refused locally, so the answer is `tasks: too_long`. Git mode has no limit, and `show` splits at its own.
   - Where: src/cloud/verbs.rs:186-199
   - Done when: a test with 501 ids expects either two requests or a message that names the limit.

6. `tags` prints nothing when all matching tasks lack a local id. The server counts such tasks and does not list them. With `tasks > 0` and empty `items` the output is empty, as if the tag did not exist.
   - Where: src/cloud/tags.rs:62, 105
   - Done when: a test with `tasks: 2, items: []` expects the count.

7. Some server texts are printed without folding control characters. `id`, `reason`, `kind` and the notes' `level` and `message` go to the terminal as received, while `refusal.rs` folds server texts to one line. A newline in a note breaks the line format. Not part of task 119.
   - Where: src/cloud/inbox.rs:119-122, src/cloud/wire.rs:60-64
   - Done when: a test with `"message": "a\nb"` expects one line.

8. `inbox read` sends an empty or too long list. An empty id or more than 500 ids is refused only by the server, with a field code; other commands check empty ids first.
   - Where: src/cloud/inbox.rs:83-88
   - Done when: `yman inbox read ""` fails without a request.
