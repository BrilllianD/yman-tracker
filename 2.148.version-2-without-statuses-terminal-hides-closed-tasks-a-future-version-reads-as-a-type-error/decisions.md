## 2027-01-01T18:25:51Z — Bronnikov Aleksandr

phase: -
decision: The implicit terminal status is refused with the pinned statuses.terminal message, not a new one
why: the check and the cure are the same, the message names the status, and one pinned string stays one
evidence: guess: a reader without statuses.terminal in the file finds the key in docs/errors.md
result: open

## 2027-01-01T19:18:41Z — claude-code

phase: -
decision: yman recovers closed tasks that an older yman archived under a status name it cannot read; the config itself is still refused
why: Owner's choice over a manual move described in the changelog
evidence: measured: owner's answer on 2027-01-01
result: open

## 2027-01-01T19:22:51Z — Bronnikov Aleksandr

phase: -
decision: Recovery widens the reader instead of moving folders: a task folder with m.yml is found in any directory under .yman; the next set moves it (slice S1b)
why: No write means no lock, commit, undo or race between clones, and readers see the tasks at once
evidence: measured: 0.16.0 code archives under готово, won't fix, a/b and .hid, and every reader goes through task_dirs, status_dir_of and task_path_of
result: open

## 2027-01-01T19:22:51Z — Bronnikov Aleksandr

phase: -
decision: A hidden folder whose id is also used by a visible task stays hidden and is named in a warning by ls and status
why: A duplicate-id error would block the visible task, and renumbering would need a writer
evidence: measured: add --status=готово followed by add gives the same id twice
result: open

