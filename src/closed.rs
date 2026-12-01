//! `closed_at`: when a task last entered a terminal status.
//!
//! A task closed by this binary carries the time in `m.yml` (`Meta::closed`).
//! A task closed by an older yman does not; for those the commit history
//! answers, through one `git log` per command (never one per task).

use crate::repo::{Context, LOCAL};
use crate::task::Task;
use chrono::{DateTime, Utc};
use std::collections::HashMap;

/// One entry per input, same order: `None` exactly when the status is not
/// terminal. Spawns git only when some terminal task has no stored `closed`.
pub fn closed_at(ctx: &Context, tasks: &[&Task]) -> Vec<Option<DateTime<Utc>>> {
    let config = ctx.config();
    let mut out: Vec<Option<DateTime<Utc>>> = tasks
        .iter()
        .map(|t| {
            if config.is_terminal(&t.meta.status) {
                t.meta.closed
            } else {
                None
            }
        })
        .collect();
    let needed: Vec<usize> = (0..tasks.len())
        .filter(|&i| config.is_terminal(&tasks[i].meta.status) && out[i].is_none())
        .collect();
    if needed.is_empty() {
        return out;
    }

    // Reads never refuse: a failed walk is an empty one, and `updated` answers.
    // `main`, not `wt`: a `log` runs no hook, and the hook-free runner would
    // spend a second process listing configured hooks.
    let log = ctx
        .main
        .out(&[
            "log",
            "--format=%at%x09%s",
            "--fixed-strings",
            "--grep=status=",
            LOCAL,
        ])
        .unwrap_or_default();
    let mut latest: HashMap<String, DateTime<Utc>> = HashMap::new();
    for line in log.lines() {
        let Some((at, subject)) = line.split_once('\t') else {
            continue;
        };
        let Some(ts) = at
            .parse::<i64>()
            .ok()
            .and_then(|s| DateTime::from_timestamp(s, 0))
        else {
            continue;
        };
        let Some(id) = entering_close(subject, |s| config.is_terminal(s)) else {
            continue;
        };
        let slot = latest.entry(id).or_insert(ts);
        if ts > *slot {
            *slot = ts;
        }
    }
    for i in needed {
        let t = tasks[i];
        out[i] = Some(
            latest
                .get(t.id())
                .filter(|c| **c >= t.meta.created)
                .map_or(t.meta.updated, |c| (*c).min(t.meta.updated)),
        );
    }
    out
}

/// The task id when `subject` is `task(<id>): set <tokens>` with a token
/// `status=<old>-><new>` and `<new>` terminal, whatever `<old>` is.
pub fn entering_close(subject: &str, is_terminal: impl Fn(&str) -> bool) -> Option<String> {
    let rest = subject.strip_prefix("task(")?;
    let (id, tokens) = rest.split_once("): set ")?;
    tokens
        .split(' ')
        .filter_map(|t| t.strip_prefix("status="))
        .filter_map(|v| v.split_once("->"))
        .any(|(_, new)| is_terminal(new))
        .then(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal(s: &str) -> bool {
        matches!(s, "done" | "canceled" | "wont-do")
    }

    fn id(subject: &str) -> Option<String> {
        entering_close(subject, terminal)
    }

    #[test]
    fn a_move_into_a_terminal_status_names_the_task() {
        assert_eq!(id("task(7): set status=open->done"), Some("7".into()));
        assert_eq!(id("task(7): set status=todo->canceled"), Some("7".into()));
        assert_eq!(id("task(7): set status=done->canceled"), Some("7".into()));
    }

    #[test]
    fn a_reopen_or_another_subject_names_nothing() {
        assert_eq!(id("task(7): set status=done->todo"), None);
        assert_eq!(id("task(7): add \"status=todo->done\""), None);
        assert_eq!(id("task(7): set priority=3->1"), None);
        assert_eq!(id("sync: set status=todo->done"), None);
    }

    #[test]
    fn status_names_with_a_dash_split_on_the_first_arrow() {
        assert_eq!(
            id("task(12): set status=on-hold->wont-do"),
            Some("12".into())
        );
        assert_eq!(id("task(12): set status=wont-do->on-hold"), None);
    }

    #[test]
    fn other_tokens_around_the_status_token_are_skipped() {
        assert_eq!(
            id("task(3): set priority=3->1 status=todo->done tags=a,b"),
            Some("3".into())
        );
        assert_eq!(
            id("task(3): set status=todo->done assignee=x->Ann Lee"),
            Some("3".into())
        );
    }

    #[test]
    fn a_quoted_title_token_after_the_status_token_is_skipped() {
        assert_eq!(
            id("task(3): set status=todo->done title=\"a->done\""),
            Some("3".into())
        );
        assert_eq!(id("task(3): set status=todo->open title=\"a->done\""), None);
    }
}
