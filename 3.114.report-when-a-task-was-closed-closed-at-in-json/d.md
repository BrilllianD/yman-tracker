## 2026-11-30T00:53:49Z — Bronnikov Aleksandr

Contract agreed for yman-tracker-server (2026-11-30): attachment `plan.md`, section "Contract" (12 rules) and one task section for the implementer. Not implemented; ships in 0.11.0 together with task 113. The `m.yml` key order is shared with task 113: `..., links, related, type, closed, <unknown>`.

## 2026-11-30T10:39:55Z — Bronnikov Aleksandr

Owner's answers of 2026-11-30 (yman-tracker-server, stage 3, G2 and G3), applied to the plan
`~/.claude/plans/ytserver-finish/yman-114-plan.md`:

- G3: `closed_at` is re-stamped on every change of status into a terminal status, a move between
  two terminal statuses included (`done` to `canceled` gives the new time). A `set` that does
  not change the status keeps the value. The history fallback counts every `status=<old>-><new>`
  whose `<new>` is terminal. The server does the same for its native projects.
- G2: the stored key and the history fallback stay, with no migration step; an opt-in backfill
  command is a task of its own.

## 2026-12-01T22:21:11Z — Bronnikov Aleksandr

on it

## 2026-12-01T22:24:46Z — Bronnikov Aleksandr

1381798: closed_at in ls/show --json, m.yml closed key, history fallback

