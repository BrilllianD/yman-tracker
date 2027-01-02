## 2027-01-01T21:08:50Z — Bronnikov Aleksandr

phase: -
decision: Each cloud command takes its *Args struct apart with a pattern that names every field, and one source test forbids '..' and lists each field dropped with '_'
why: The compiler names the forgotten flag at the place that must decide; a flags table in a test would be a second list that proves nothing about the command
evidence: measured: on a scratch copy of 5884624 a new field in every Args struct gave 35 E0027 errors, one per pattern
result: open

## 2027-01-01T21:08:50Z — Bronnikov Aleksandr

phase: -
decision: Plain cloud init keeps ignoring the git-mode flags in silence, and sync --no-push stays accepted; the code now names these fields
why: docs/commands.md and a test pin both today; printing a note changes visible output, which S12 must not do without the owner
evidence: measured: cloud_init_ignores_git_flags asserts exit 0 and empty stderr; docs/commands.md section 4
result: open

## 2027-01-02T16:32:52Z — Bronnikov Aleksandr

phase: design
decision: Plain yman init in cloud mode prints one note about the git-mode flags it ignores, as a task of its own
why: silence hides that --hooks or --remote did nothing
evidence: measured: owner's answer on 2027-01-02, all 23 points of the audit145 owner-questions note accepted
result: keep

