# Minor: tests of the cloud side

Minor findings (🔵) of the audit, grouped by area. They were reported from reading the code and were not verified by a second reader, so check each one before changing anything, and drop the ones that no longer hold. Each numbered item has its own place and its own check. The task is done when each item is fixed or dropped with a reason.

1. Test helpers repeated in `tests/cloud.rs`. `json_get` is the same function as `refusal` (line 302). The `project_not_found` answer is written out three times although `refusal` exists. The snapshot struct and closure at 597 and 846 are nearly the same. The two lines that create `plain` occur 198 times in the file.
   - Where: tests/cloud.rs:11086, tests/cloud.rs:706, tests/cloud.rs:1013, tests/cloud.rs:1616, tests/cloud.rs:846
   - Done when: one helper for each of the four.

2. The short 429 test does not check the wait. `cloud_short_429_waits_and_retries_once` uses a wait of 0 s, so it passes when the sleep is removed.
   - Where: tests/cloud.rs:1547
   - Done when: the test uses 1 s and checks that at least 1 s passed between the two requests.

3. The "not retried" check waits 200 ms. `a_cut_download_exits_5` accepts a second connection only once, after 200 ms, while the client may still be running. On a loaded machine a retry that comes later passes unseen.
   - Where: src/cloud/client.rs:848
   - Done when: the check for a second connection runs after `download` has returned, without a sleep.

4. Feed fixtures use a cursor the server cannot send. The pages answer `next: 41` after events whose last numbers are 44 and 49. By the server contract `next` is the number of the last event served, so a progress check on the cursor cannot be tested against these fixtures as they are.
   - Where: tests/cloud.rs:6585, tests/cloud.rs:6803
   - Done when: `next` equals the last `seq` of its page.

5. Two test helpers contain the same shim script. `git_spawn_log` and `yman_shimmed` repeat the git shim and its setup.
   - Where: tests/common/mod.rs:235-266, 274-301
   - Done when: one helper writes the shim.

6. Repeated setup and a repeated scenario in the cloud tests. The first is fully covered by case (a) of `cloud_key_check_edit_conflict_keeps_the_text`. The directory block, and 503 replies built by hand although `problem()` exists, add several lines to nearly every test.
   - Where: tests/cloud.rs:9239 (`cloud_edit_body_conflict_keeps_the_text`), and the `plain` directory block at the start of most tests
   - Done when: the repeated test is gone and a helper creates the directory.

7. The sandbox leaves the temp and XDG state directories unpinned. `TMPDIR`, `XDG_STATE_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME` and `SSL_CERT_*` come from the user's shell. Tests that keep the edited text leave files in the real temp directory.
   - Where: tests/common/mod.rs:122-156
   - Done when: the sandbox sets or removes them, and a run leaves no new `yman` files in the temp directory.

8. One test passes by probability. It needs at least one of five runs to die of SIGPIPE. This is documented in the test, and a failure is unlikely, but it depends on timing.
   - Where: tests/cli.rs:265-310 (`ls_into_a_closed_pipe_exits_quietly`)
   - Done when: the output is large enough to overflow the pipe on every run.
