## 2026-12-25T17:36:57Z — Bronnikov Aleksandr

The yman-task body is done in #137 (f69c05b): 3,170 bytes, rules covered. Left: the trigger checks. Finding: with the prompt 'Give me the task list.' the yman skill did not load in any of 3 runs on the new text, so the task-list case fails (same verdict on the old text); the description does not trigger there. No trigger check for yman-task was run.

## 2026-12-26T04:04:00Z — claude

8af737d (#138): the yman description now names the task list request; task-list passes 3 of 3, and the skill loaded in all 15 runs of the five cases. Left: a trigger check for yman-task.

