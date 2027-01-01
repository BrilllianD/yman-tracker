//! Plans: a task and the tasks whose `related` carries its id.
//!
//! `related` is one-way and untyped, so it carries two readings: a step
//! relates to its epic, and a waiting task relates to its blocker. The type
//! `epic` (the `type` key, or the legacy tag `epic` on a task without
//! one) tells them apart; nothing else in storage does.

use crate::config::Config;
use crate::repo::Context;
use crate::task::{self, Entry, Task, TaskType};
use anyhow::{Result, bail};
use std::path::Path;

/// The status `--waits-on` sets and `plan` reads as "waiting". Not a config
/// role: the docs have always named it, and a project without it in
/// `statuses.list` simply does not get the feature.
pub const BLOCKED: &str = "blocked";

/// `--waits-on` sets a status the project may not have; refuse before any id
/// is minted or anything is written, the way `cancel` refuses without a
/// cancel status.
pub fn require_blocked(cfg: &Config) -> Result<()> {
    if !cfg.has_status(BLOCKED) {
        bail!(
            "--waits-on needs a \"{BLOCKED}\" status; add it to statuses.list in .yman/config.toml"
        );
    }
    Ok(())
}

/// Every task that loads. Broken folders cannot relate to anything and are
/// skipped, as `show` and `rm` skip them.
pub fn tasks(ydir: &Path) -> Result<Vec<Task>> {
    Ok(task::list(ydir)?
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Task(t) => Some(t),
            Entry::Broken { .. } => None,
        })
        .collect())
}

/// Every task that loads plus every broken folder as `(id, status dir, rel)`,
/// for a report printed after the change was committed.
struct Loaded {
    tasks: Vec<Task>,
    broken: Vec<(String, Option<String>, String)>,
}

/// A failure here is a warning and `None`: the change is in, and an error exit
/// would tell a script that retries on failure that it was not.
fn tasks_after_commit(ydir: &Path) -> Option<Loaded> {
    match task::list(ydir) {
        Ok(entries) => {
            let mut tasks = Vec::new();
            let mut broken = Vec::new();
            for entry in entries {
                match entry {
                    Entry::Task(t) => tasks.push(t),
                    entry @ Entry::Broken { .. } => {
                        let rel = entry.rel();
                        if let Entry::Broken { id, status_dir, .. } = entry {
                            broken.push((id, status_dir, rel));
                        }
                    }
                }
            }
            Some(Loaded { tasks, broken })
        }
        Err(err) => {
            eprintln!("warning: committed, but could not read the tasks it affects: {err:#}");
            None
        }
    }
}

/// A container rather than a blocker: relating to it does not mean waiting.
pub fn is_epic(t: &Task) -> bool {
    t.meta.task_type() == TaskType::Epic
}

/// Does `t` relate to `id`: its own `related` carries `id`, and it is not the
/// task `id` itself. The one rule behind `ls --related`, `show`'s `related by`
/// and `plan`'s steps.
pub fn relates_to(t: &Task, id: &str) -> bool {
    t.id() != id && t.meta.related.iter().any(|r| r == id)
}

/// The tasks whose `related` carries `id`, by [`relates_to`].
pub fn steps_of<'a>(tasks: &'a [Task], id: &str) -> Vec<&'a Task> {
    tasks.iter().filter(|t| relates_to(t, id)).collect()
}

/// What `t` is still waiting on: the tasks it relates to that exist here,
/// are open, and are not epics. Sorted in id order.
pub fn waits_on(t: &Task, tasks: &[Task], cfg: &Config) -> Vec<String> {
    let mut ids: Vec<String> = t
        .meta
        .related
        .iter()
        .filter(|r| r.as_str() != t.id())
        .filter(|r| {
            tasks
                .iter()
                .any(|o| o.id() == r.as_str() && !cfg.is_terminal(&o.meta.status) && !is_epic(o))
        })
        .cloned()
        .collect();
    ids.sort_by(|x, y| task::cmp_id(x, y));
    ids.dedup();
    ids
}

/// What closing `closed` changed for everyone else, on stderr. An epic closed
/// while tasks relating to it are still open gets a warning naming them — the
/// close stands, it is already committed. Otherwise a blocked task that now
/// waits on nothing open gets a note naming the command that moves it on,
/// unless it relates to a broken folder that is not under a closed status
/// directory: that folder is named with the skipped warning instead.
/// Nothing is moved — whether the work can really start is the reader's call.
/// Closing an epic unblocks nothing: its steps relate to it as a container.
/// Called once after a whole multi-id verb, so `done 32 33` judges a task
/// waiting on both after both are closed. A failure to read the tasks back is
/// a warning, never the exit code.
pub fn report_closed(ctx: &Context, closed: &[String]) {
    if closed.is_empty() {
        return;
    }
    let Some(loaded) = tasks_after_commit(&ctx.ydir) else {
        return;
    };
    let tasks = &loaded.tasks;
    let cfg = ctx.config();
    let mut free: Vec<&str> = Vec::new();
    let mut held: Vec<String> = Vec::new();
    for id in closed {
        let Some(x) = tasks.iter().find(|t| t.id() == id) else {
            continue;
        };
        if is_epic(x) {
            let mut open: Vec<&str> = steps_of(tasks, id)
                .into_iter()
                .filter(|t| !cfg.is_terminal(&t.meta.status))
                .map(|t| t.id())
                .collect();
            if !open.is_empty() {
                open.sort_by(|x, y| task::cmp_id(x, y));
                eprintln!(
                    "warning: {id} closed with open tasks relating to it: {}",
                    open.join(", ")
                );
            }
            continue;
        }
        for t in steps_of(tasks, id) {
            if !is_free(t, tasks, cfg) {
                continue;
            }
            let blockers = held_by(t, &loaded.broken, cfg);
            if blockers.is_empty() {
                free.push(t.id());
            } else {
                held.extend(blockers);
            }
        }
    }
    held.sort();
    held.dedup();
    crate::commands::warn_skipped(&held);
    note_free(cfg, free);
}

/// What removing a task freed, on stderr: the same note a close prints, for
/// the same reason — a blocked task that waited on it now waits on nothing
/// open. `waiters` are the tasks whose `related` lost the removed id; the
/// caller passes none when the removed task was already closed (it blocked
/// nobody) or an epic (a container, not a blocker), as a close would. A task
/// held by a broken folder gets no note: `rm` has already warned about every
/// broken folder. Nothing is moved. A failure to read the tasks back is a
/// warning, never the exit code.
pub fn report_removed(ctx: &Context, waiters: &[String]) {
    if waiters.is_empty() {
        return;
    }
    let Some(loaded) = tasks_after_commit(&ctx.ydir) else {
        return;
    };
    let tasks = &loaded.tasks;
    let cfg = ctx.config();
    let free: Vec<&str> = tasks
        .iter()
        .filter(|t| {
            waiters.iter().any(|w| w == t.id())
                && is_free(t, tasks, cfg)
                && held_by(t, &loaded.broken, cfg).is_empty()
        })
        .map(|t| t.id())
        .collect();
    note_free(cfg, free);
}

/// The `rel` of every broken folder `t` relates to that is not under a closed
/// status directory. One under `done/` or `cancelled/` is already closed, so
/// it blocks nothing and cannot hide the task's release.
fn held_by(t: &Task, broken: &[(String, Option<String>, String)], cfg: &Config) -> Vec<String> {
    broken
        .iter()
        .filter(|(id, status_dir, _)| {
            relates_to(t, id) && !status_dir.as_deref().is_some_and(|s| cfg.is_terminal(s))
        })
        .map(|(_, _, rel)| rel.clone())
        .collect()
}

/// Blocked, and waiting on nothing open any more.
fn is_free(t: &Task, tasks: &[Task], cfg: &Config) -> bool {
    t.meta.status == BLOCKED && waits_on(t, tasks, cfg).is_empty()
}

fn note_free(cfg: &Config, mut free: Vec<&str>) {
    free.sort_by(|x, y| task::cmp_id(x, y));
    free.dedup();
    for id in free {
        eprintln!(
            "note: {id} no longer waits on anything open: yman move {id} {}",
            cfg.statuses.default
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Scheme;
    use crate::task::{FolderName, Meta};
    use std::path::PathBuf;

    #[test]
    fn tasks_after_commit_warns_instead_of_failing() {
        assert!(tasks_after_commit(Path::new("/nonexistent/yman-plan-test")).is_none());
    }

    fn cfg() -> Config {
        let mut cfg = Config::new(Scheme::Seq);
        cfg.statuses.list = ["todo", "doing", "blocked", "done"]
            .map(String::from)
            .to_vec();
        cfg
    }

    fn mk(id: &str, status: &str, tags: &[&str], related: &[&str]) -> Task {
        let name = format!("5.{id}.t{id}");
        let mut meta = Meta::new(status, tags.iter().map(|s| s.to_string()).collect());
        meta.related = related.iter().map(|s| s.to_string()).collect();
        Task {
            folder: FolderName::parse(&name).unwrap(),
            status_dir: None,
            ydir: PathBuf::from("/tmp/.yman"),
            title: format!("Task {id}"),
            body: String::new(),
            meta,
        }
    }

    #[test]
    fn epic_is_the_type_or_the_legacy_tag() {
        let mut typed = mk("1", "todo", &[], &[]);
        typed.meta.kind = Some(TaskType::Epic);
        assert!(is_epic(&typed));
        assert!(is_epic(&mk("1", "todo", &["Epic"], &[])));
        assert!(!is_epic(&mk("1", "todo", &["epics"], &[])));
        let mut feature = mk("1", "todo", &["epic"], &[]);
        feature.meta.kind = Some(TaskType::Feature);
        assert!(!is_epic(&feature));
    }

    #[test]
    fn steps_are_the_tasks_relating_to_the_id() {
        let tasks = vec![
            mk("1", "todo", &["epic"], &["1"]),
            mk("2", "todo", &[], &["1"]),
            mk("3", "done", &[], &["2", "1"]),
            mk("4", "todo", &[], &["2"]),
        ];
        let ids: Vec<&str> = steps_of(&tasks, "1").iter().map(|t| t.id()).collect();
        assert_eq!(ids, ["2", "3"], "self-relation is not a step");
    }

    #[test]
    fn waits_on_skips_closed_missing_self_and_epics() {
        let tasks = vec![
            mk("1", "doing", &["epic"], &[]),
            mk("2", "todo", &[], &["1"]),
            mk("3", "done", &[], &[]),
            mk("10", "doing", &[], &[]),
            mk("5", "blocked", &[], &["1", "10", "3", "99", "5", "2"]),
        ];
        assert_eq!(waits_on(&tasks[4], &tasks, &cfg()), ["2", "10"]);
        assert!(waits_on(&tasks[1], &tasks, &cfg()).is_empty());
    }
}
