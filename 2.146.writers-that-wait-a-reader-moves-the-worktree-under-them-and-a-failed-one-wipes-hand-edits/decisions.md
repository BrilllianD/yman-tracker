## 2027-01-01T18:26:47Z — Bronnikov Aleksandr

phase: -
decision: Context owns the clone lock guard (ctx.lock: Option<Lock>) instead of a separate flag
why: the fact and the lock cannot diverge, and the guard still lives until run returns
evidence: inferred: Context is built once in repo::discover and lives in main's run until autosync is done
result: open

## 2027-01-01T18:26:47Z — Bronnikov Aleksandr

phase: -
decision: A reader that cannot open or lock the lock file fails its refresh instead of fast-forwarding
why: it cannot know whether a writer is active; only a filesystem without locks goes on as before
evidence: inferred: lock::acquire already stops a writer with the same error, and main downgrades a lazy failure to a warning
result: open

## 2027-01-01T19:59:19Z — Bronnikov Aleksandr

phase: -
decision: Before reading input a writer tries the clone lock without waiting, refreshes and checks, then releases it; a failed check under a busy lock is repeated under the waiting lock
why: a check without the refresh would miss tasks that are fetched but not fast-forwarded, and a check beside an active writer can fail while a folder moves
evidence: measured: in a prototype, comment 1 with its folder moved by a lock holder fails without the second check and passes with it
result: open

## 2027-01-01T19:59:19Z — Bronnikov Aleksandr

phase: -
decision: Input is read by a function that has no Context and puts the text into the command's own arguments
why: it cannot touch .yman without the lock, and every body keeps one path: load under the lock, then write
evidence: measured: the prototype passes the cli and cloud suites with three old add -e tests adjusted
result: open

## 2027-01-01T19:59:19Z — Bronnikov Aleksandr

phase: -
decision: add -e edits a temp file as in cloud mode, and text typed in an editor is kept and named when a later step fails; piped text is not saved
why: the folder in .yman would need the lock while the editor is open; a producer of piped text can run again, a person's text cannot
evidence: inferred: cloud add -e and comment -e already work this way with the same helpers
result: open

## 2027-01-02T16:32:51Z — Bronnikov Aleksandr

phase: design
decision: Piped text is not saved when the check after taking the lock fails; editor text is kept and its file is named
why: the sender of a pipe still has the text, a person in an editor does not
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

