## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: Split #123 into two slices (ls+plan Row and task_json first, show View + tags + set second, key check last) and release it alone as 0.11.1
why: one slice would weigh 8 against the cap of 5; a patch release because git-mode output does not change
evidence: inferred: sizing from the code map, 7 files plus two new view types
result: open

## 2026-12-19T21:52:44Z — Bronnikov Aleksandr

phase: -
decision: Row has two builders: Row::of(t, closed_at) reads d.md for the comment count (ls); Row::of_meta(t) reads no file and leaves comments None (plan steps and head, show's task_json head)
why: Row::of reading d.md everywhere would add a d.md read per plan step and a second read in show, which prints the non-UTF-8 and unreadable d.md warnings to stderr where they never appeared or twice
evidence: measured: discussion::read_text (src/discussion.rs:31) eprintln!s on non-UTF-8 or read error; plan.rs never calls comment_count; show.rs:46 already reads d.md
result: open

