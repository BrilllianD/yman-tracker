## 2027-01-01T18:17:52Z — claude-code

S1 of the #145 run: on it

## 2027-01-01T19:36:38Z — claude-code

3055f7f, merged in 9c65ddc: an unusable implicit terminal status is refused, and an unknown integer version is named. Still open: recovery of folders that an older yman archived under such a name (slice S1b).

## 2027-01-01T19:36:59Z — claude-code

Correction: the merge commit on main is 4c474fe, not 9c65ddc (the merge had failed when the previous comment was written).

## 2027-01-02T16:49:21Z — Bronnikov Aleksandr

9e5099c: key check that every task under an unusable status name is accounted for (slice S1b, after f25f210)

## 2027-01-02T16:49:49Z — Bronnikov Aleksandr

Reopened: closed by a subagent before the review and the merge; closes with the merge of slice S1b.

## 2027-01-02T18:25:33Z — Bronnikov Aleksandr

a424d32: yman refuses an unusable done status and names a future config version (S1); tasks that 0.16.0 archived under such a status are found again, and sync keeps their files with the right task (S1b)

