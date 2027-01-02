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

## 2027-01-02T16:32:51Z — Bronnikov Aleksandr

phase: design
decision: Recovered tasks keep the status in their m.yml and stay open until yman move; a folder whose id a visible task uses stays hidden with a warning; hand-kept copies in a directory that is not a status are listed
why: m.yml is the source of truth, and nothing is overwritten or given a new id without the person
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

## 2027-01-02T16:43:26Z — Bronnikov Aleksandr

phase: -
decision: sync's two merge repairs also take a shadowed folder when no visible folder of its id has an m.yml (the plan gives them only tasks and bare folders)
why: A 0.16.0 close against an attach on another clone leaves an f/ remnant at the top level; by the shadow rule it would hide the real task and the rejoin would never run
evidence: measured: sync_keeps_files_added_to_a_task_under_an_unusable_status goes red when these folders are left out
result: open

## 2027-01-02T16:43:26Z — Bronnikov Aleksandr

phase: -
decision: Added a folder without m.yml to a_broken_folder_in_a_status_dir_is_listed_with_its_path
why: The plan's planted defect for step 1 stayed green on it: its hand-made folder has an m.yml
evidence: measured: red with the defect after the addition
result: open

## 2027-01-02T16:49:21Z — Bronnikov Aleksandr

phase: -
decision: The key check of S1b looks for each text in its task's own folder, not anywhere in the worktree, and the two tasks B only attaches to have no attachment before the edits
why: A search of the whole worktree and a fixture where every task already had an f/ file both stayed green with bare folders not given to the merge repairs
evidence: measured: with the earlier attachment git carried f/ by directory rename and the planted defect passed; without it the test fails with from-b[3] is not in done/5.3.title-3
result: open

