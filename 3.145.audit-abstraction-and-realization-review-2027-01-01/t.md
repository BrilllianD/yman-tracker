# Audit: abstraction and realization review 2027-01-01

Abstraction and realization review of yman-tracker at 9c65ddc (0.16.0), 2027-01-01. Supersedes the review of 2026-10-20 (epic 86, at 4ba6d5e).

Notes:
- /mem/projects/yman/notes/yman-tracker-abstraction-review-2027-01-01.md
- /mem/projects/yman/notes/yman-tracker-realization-review-2027-01-01.md

Six of the seven 🔴 findings were reproduced with the released binary in scratch clones, the seventh was read. The notes say per finding what the check covered.

Order: priority 2 first. Of those, the two that need no unusual setup are the writers that wait (a plain `git fetch` and `yman ls` during `yman comment` reverts another clone's change) and union merge (two equal comments). `init` breaking `git fetch` is a small step with a large effect on new users.

Open tasks that were not filed again: 86, 99, 119, 120, 122, 130-133, 135. Every 🔵 finding is filed too: the steps whose titles start with "Minor:" group them by area.
