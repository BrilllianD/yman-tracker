# Evals: fix the five skill cases that fail in every run

`skills/yman/evals/run.sh --runs 3` on 2026-12-25 (#137): five of the eleven cases failed in all
three runs, with the old skill text and with the new one. In four of them the agent did the task
correctly and the grader rejected the run; `task-list` is a real miss. While they always fail,
these cases cannot show whether a change to the skill helped or hurt.

- `add-sections`: `yman add --sections rollout.md` ran once, but `yman add --help` before it is
  counted as a second `add` call. Do not count `--help` calls.
- `claim-task`: `sync`, `show`, one combined `set --status doing -a agent -m`, `sync`. The limit is
  3 calls besides sync, and the runs made 5 (`status`, `show` before and after, a first compound
  command).
- `waits-on`: one `set 1 --waits-on 2`, as intended. Limit 3, runs made 5 or 6: `status`, `show` of
  both tasks, a check afterwards, a first compound command.
- `plan-epic`: step 6 was chosen correctly. The grader fails any answer that mentions step 7, also
  when it only explains that 7 is blocked. Check which step is recommended instead. One run also
  exceeded the call limits with calls made before the skill was loaded.
- `task-list`: on "Give me the task list." the skill did not load in any of the 3 runs on the new
  text (transcripts of the old runs were not kept), so there was no `ls -l` and no table. The
  likely cause is the `description` trigger, which belongs to #133; decide there whether to
  change the description or the prompt.

For the call limits, first decide what counts: mutating calls are what the cases are about, and the
skill itself asks for a `show` after the sync. Not checked: whether a first compound command that
the allowlist denied is counted too; if so, exclude denied calls in `yman_work_call_count`.

- Where: `skills/yman/evals/cases/{add-sections,claim-task,waits-on,plan-epic,task-list}/grade.sh`,
  `skills/yman/evals/lib.sh`, the case table and "Measured" in `skills/yman/evals/README.md`.
- Done when: each changed grader passes a scripted ideal run and still fails a scripted run that
  falls into the case's trap; the first four cases pass `--runs 3`; `task-list` passes, or its cause
  is recorded in #133; the README has the new results.
