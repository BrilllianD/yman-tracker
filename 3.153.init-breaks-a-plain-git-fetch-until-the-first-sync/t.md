# `init` breaks a plain `git fetch` until the first sync

Small and visible to every new user with an offline or refused first publish, so do it early.

🟡 `init` can break a plain `git fetch`. The exact refspec `+refs/tasks/main:refs/yman/remote` is added as soon as origin has a URL, before anything is published there. After `init --offline`, or when publishing was refused, every plain `git fetch`, `git pull` and `git remote update` in the user's repository fails with "couldn't find remote ref refs/tasks/main". The whole fetch is lost, not only the tracker ref: new commits on origin's `main` do not arrive until the first successful `yman sync`. For a user who may not push to `refs/tasks/main` it lasts until the refspec is removed by hand. setup.md:75-77 and 119 describe the refspec but not this effect.

- Where: src/commands/init.rs:73-75, src/commands/init.rs:184-186
- Done when: a test runs `yman init --offline` against an origin without tasks and a following plain `git fetch` exits 0.
