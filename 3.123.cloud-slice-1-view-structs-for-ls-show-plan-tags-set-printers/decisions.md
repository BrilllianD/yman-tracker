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

## 2026-12-19T22:01:59Z — Bronnikov Aleksandr

phase: -
decision: show builds one View per task and prints it inside the existing per-id loop, not all views first
why: keeps stdout/stderr interleaving of multi-id show and the partial output before a failing related_by read exactly as today
evidence: inferred: show.rs:39-63 reads related_by, d.md and decisions per task right before printing it
result: open

## 2026-12-19T22:01:59Z — Bronnikov Aleksandr

phase: -
decision: set change-line printer is print_changes(id: &str, lines: &[String]) and prints 'no changes' itself for an empty list; tags rename/rm change lines stay inline
why: one printer owns both set outcomes so cloud set reaches parity through one call; the outline scopes tags to its list printers only
evidence: inferred: set.rs:171 and :222-224 are the only stdout writes of set apply; outline Slice 2 task 1 names plain tags printers
result: open

## 2026-12-19T22:01:59Z — Bronnikov Aleksandr

phase: -
decision: Key check proves its exact expected strings against the pre-slice build by running the same test in a detached worktree at e064602
why: expected strings taken from the new build would pin whatever Task 1 prints, not prove it unchanged
evidence: inferred: tests/cli.rs is unchanged since a4d9f96, so HEAD's file runs at e064602 as is
result: open

