# Exit 3: the special cases

The usual loop (`yman status`, edit, `yman sync --continue`) is in [SKILL.md](SKILL.md) under "Recovering from exit 3". These are the stops it does not settle.

`sync` or `--continue` can also stop with
`duplicate task id <id>: <a>, <b>; delete one folder, then: yman sync --continue`
(still exit 3): two folders ended up with one id, for example both sides closed
the same task to two different statuses. Delete the folder you do not want and
continue. When both sides closed it through yman, `--continue` first refuses
with `still unmerged` on the two `m.yml` copies: delete the unwanted folder,
settle the kept `m.yml` (one value per key, no markers), then continue.

When the message says `they are different tasks, rename one folder to a free id`
instead of `delete one folder`, two tasks share the id: delete neither. Pick an
id for which this prints nothing, rename one folder (`5.<id>.<slug>`), then
continue:

```sh
yman git log --oneline HEAD MERGE_HEAD -- ':(glob)**/[0-9].<id>.*/**'
```

When it says `<folder> has no m.yml, move out what you need and delete it`, that
folder holds only files left behind: move them into the task they belong to.

Any other failure once the merge has started ends
`<cause>; the merge is still in progress; fix that, then: yman sync --continue
(or: yman sync --abort)`, also exit 3 with no unmerged files: read the cause
first, fix it, then continue or abort.

`<folder> holds file(s) that are in no commit or that you staged by hand; delete
<folder> to let the removal of task <id> win, …`: one side removed the task, and
the other side's files in its folder are ones you edited or kept. Delete the
folder to let the removal win, or abort.

It can also stop with `task <id> is split: <old> holds file(s) <live> already
has; keep one copy of each in <live>, delete <old>, …`: one side moved the task
while the other attached a file of the same name. Keep one copy in the live
folder, delete the old folder, then `yman sync --continue`.

A file listed with `(no conflict markers: binary, modify/delete, or the merge
driver failed)` holds only one side, so `--continue` keeps refusing it with
`still unmerged: <file>; no markers to remove in <file>, …`. Pick a side and
stage it yourself, then continue:

```sh
yman git checkout --theirs -- <file>   # or --ours; paths are relative to .yman
yman git add <file>                    # or: yman git rm <file> to keep a deletion
yman sync --continue
```
