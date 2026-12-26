---
name: yman-task
description: 'File the user''s own prompt as yman tasks marked user-written and unverified, so an agent re-checks each before working on it. Use on /yman-task, or when the user asks to file or write down their bugs, wishes or ideas as tasks in a repository with `.yman/`. Filing only: no investigation, no fixes.'
---

# yman-task: file the user's words as unverified tasks

The text after `/yman-task` is the user's own list of problems or wishes. File each as a yman task. Filing only: no fixes, no investigating the code; the agent that later picks the task up checks the claim. The `yman` skill has the full command reference.

## Steps

1. `yman status` must succeed. If `.yman` is not initialized, stop and say so; do not run `yman init` unasked.
2. `yman tags`: reuse the existing tags (`bug`, `feature`, `ui`, ...) next to the two markers, `user-request` (the user wrote it) and `needs-agent` (re-check before work starts); never invent a near-duplicate.
3. Split the prompt into tasks, one per independent problem or wish. When it is unclear whether two points are one task, keep them together. When nothing is actionable, ask and file nothing.
4. Look for duplicates: `yman ls -q "<key word>" -n 5` per task. A clear open duplicate is not added again: `yman comment <id> -m "User reported again: <their words>"`, and report it.
5. Add each task. Title in English, imperative, at most 70 characters:

   ```sh
   yman add "<Title>" -t user-request -t needs-agent -t <bug|feature|...> \
     --body-file - <<'EOF'
   <the problem or wish restated in English, 1-5 lines>

   User wrote:
   > <the user's original words for this task, verbatim, in their language>

   Origin: written by the user, not verified. Agent: before working, re-check
   it against the code - reproduce or confirm the claim, find the place,
   rewrite the body if it is wrong - then claim it.
   EOF
   ```

   - No `-a`: unassigned, so `yman ls --assignee -` offers it to the next agent.
   - `-p` only when the user states urgency (0-2 for urgent).
   - Tasks from one prompt that truly depend on each other: `--relate` the later one to the earlier one.
6. `yman sync` once at the end. Skip it under `autosync: push`; `no "origin" remote` means nothing to publish.
7. Report a table `ID | Title | Tags` and any duplicates commented instead of added. Nothing else.

## Rules

- Restate, never invent: no causes, file paths, fixes or acceptance criteria the user did not give.
- Never shorten or translate the quoted original: it is the source of truth for the re-check.
- Never `yman edit`, `add -e` or `rm`.

## Picking such a task up later

Re-check a `needs-agent` task first: reproduce or confirm the claim in the code, rewrite the body with what you found (`yman set <id> --body-file -`, keeping the quote), drop the marker with `yman set <id> --untag needs-agent -m "checked: <one line>"`, and only then claim it. A claim that does not hold is closed with `yman cancel <id> -m "<why>"`; where that exits 1 because the tracker has no `statuses.cancel` (every version 1 config), use `yman done <id> -m "cancelled: <why>"`, and never edit `config.toml` to add one.
