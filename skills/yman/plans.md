# Plans: an epic and its steps

A plan is an ordinary task, the epic, plus steps that relate to it. `related` is one-way and untyped: direction and status carry the meaning, and `plan`, `ls --related` and `show`'s `related by:` read it from the epic's end, so adding a step never edits the epic. Syncing and the other commands are in [SKILL.md](SKILL.md).

```sh
yman add "Ship sync v2" --type epic -p 2 -m "Goal: ... Done when: yman plan <id> lists no steps"
yman add "Fetch before merge" -p 2 --relate 30 -m "Where: ... Done when: ..."   # 30 is the epic
yman add --sections - --relate 30 -p 2 <<'EOF'   # many steps, one task per `# Title`
# Fetch before merge
Where: ... Done when: ...
# Push after merge
Where: ... Done when: ...
EOF
yman plan 30 -n 3              # what is next: counts per status, open steps, best priority first
yman plan 30 -a                # progress: every step with its status
yman show 30 -n 0              # the goal and its body
```

`plan` prints the epic, `status: <s>   steps: <N>   todo 2, doing 1, ...` (every step, closed included), then one row per open step: `P ID STATUS TITLE`, plus `waits on <ids>` on a `blocked` step. `--json` has `counts` and `steps[].waits_on`. `show` a step only when its body is needed for the work itself; `plan <id> -l` prints the bodies too.

- Order steps with priority. A step that must wait gets `--waits-on <id>` (on `add` or `set`, repeatable): in one commit it relates to the step it waits on, as well as the epic, and sits in status `blocked`. `blocked` has to be in `statuses.list`; without it `--waits-on` fails, so relate with `--relate` and say `Waits on <id>` in the body.
- Closing a step reports on stderr what it freed: `note: 34 no longer waits on anything open: yman move 34 todo`. Run that move (with `-m "unblocked"`); nothing moves by itself. An epic (the old tag `epic` still reads as one) is a container and never counts as something to wait on.
- Close the epic last, when `yman plan <epic>` lists no steps, with a `done -m` that sums up the result. Closing it earlier still succeeds but warns `warning: 30 closed with open tasks relating to it: 35, 36`: reopen it or finish those.
- Nest plans by relating an epic to a bigger one.
- The link is always `--relate`: a renumber rewrites `related` and never the prose, so an id in a body is a hint for people, not a relation.
