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

