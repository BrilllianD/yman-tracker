//! `yman init` in cloud mode: check the token and the project, then print a
//! short summary (cloud §6.5).
//!
//! Plain `init` creates nothing, on the server or in git or on disk: it makes
//! the same three reads as `status` and prints five lines. The git-only flags
//! are accepted and ignored. `init --cloud` and the `.yman.toml` write are not
//! part of this arm.

use crate::cloud::Target;
use crate::cloud::status::{self, Snapshot};
use crate::cloud::wire::Project;
use anyhow::Result;
use std::collections::BTreeMap;

pub fn run(target: &Target) -> Result<()> {
    let s = status::snapshot(target)?;
    print!("{}", summary(&target.url, &s));
    Ok(())
}

/// Tasks in open statuses: the sum of `counts` over `statuses.list` entries
/// whose category is neither `done` nor `canceled`. An empty category (an
/// older server) counts as open; a count for an unlisted status is not
/// counted.
fn open_count(project: &Project, counts: &BTreeMap<String, i64>) -> i64 {
    project
        .statuses
        .list
        .iter()
        .filter(|s| s.category != "done" && s.category != "canceled")
        .map(|s| counts.get(&s.name).copied().unwrap_or(0))
        .sum()
}

/// The five lines of the cloud §6.5 summary: two leading spaces, labels
/// padded to 10 columns.
fn summary(url: &str, s: &Snapshot) -> String {
    format!(
        concat!(
            "initialized cloud tracker\n",
            "  server:   {}  ({})\n",
            "  project:  {}  {}\n",
            "  actor:    {}\n",
            "  tasks:    {} open\n"
        ),
        url,
        s.meta.server_version,
        s.project.key,
        s.project.name,
        s.me.actor.handle,
        open_count(&s.project, &s.counts)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::wire::{Actor, Me, Meta, StatusName, Statuses};

    fn statuses(pairs: &[(&str, &str)]) -> Statuses {
        Statuses {
            list: pairs
                .iter()
                .map(|(name, category)| StatusName {
                    name: name.to_string(),
                    category: category.to_string(),
                })
                .collect(),
        }
    }

    fn counts(pairs: &[(&str, i64)]) -> BTreeMap<String, i64> {
        pairs
            .iter()
            .map(|(name, n)| (name.to_string(), *n))
            .collect()
    }

    fn project(list: &[(&str, &str)]) -> Project {
        Project {
            key: "LGT".to_string(),
            name: "Logistic".to_string(),
            statuses: statuses(list),
            task_counts: None,
        }
    }

    fn snapshot(project: Project, counts: BTreeMap<String, i64>) -> Snapshot {
        Snapshot {
            meta: Meta {
                server_version: "0.4.0".to_string(),
                max_upload_bytes: None,
            },
            me: Me {
                actor: Actor {
                    handle: "claude".to_string(),
                    kind: "agent".to_string(),
                    aliases: Vec::new(),
                },
                token: None,
            },
            project,
            counts,
        }
    }

    #[test]
    fn open_count_sums_the_open_categories() {
        let p = project(&[
            ("todo", "open"),
            ("doing", "started"),
            ("blocked", "blocked"),
            ("done", "done"),
            ("cancelled", "canceled"),
        ]);
        let c = counts(&[
            ("todo", 31),
            ("doing", 2),
            ("blocked", 1),
            ("done", 420),
            ("cancelled", 12),
        ]);
        assert_eq!(open_count(&p, &c), 34);
    }

    #[test]
    fn open_count_goes_by_category_not_by_name() {
        let p = project(&[("closed", "done"), ("todo", "open")]);
        let c = counts(&[("closed", 5), ("todo", 3)]);
        assert_eq!(open_count(&p, &c), 3);
    }

    #[test]
    fn open_count_counts_an_empty_category() {
        let p = project(&[("review", "")]);
        let c = counts(&[("review", 4)]);
        assert_eq!(open_count(&p, &c), 4);
    }

    #[test]
    fn open_count_ignores_an_unlisted_status() {
        let p = project(&[("todo", "open")]);
        let c = counts(&[("todo", 2), ("review", 9)]);
        assert_eq!(open_count(&p, &c), 2);
    }

    #[test]
    fn summary_is_the_five_lines() {
        let p = project(&[
            ("todo", "open"),
            ("doing", "started"),
            ("blocked", "blocked"),
            ("done", "done"),
            ("cancelled", "canceled"),
        ]);
        let c = counts(&[
            ("todo", 31),
            ("doing", 2),
            ("blocked", 1),
            ("done", 420),
            ("cancelled", 12),
        ]);
        assert_eq!(
            summary("https://tracker.example.com", &snapshot(p, c)),
            concat!(
                "initialized cloud tracker\n",
                "  server:   https://tracker.example.com  (0.4.0)\n",
                "  project:  LGT  Logistic\n",
                "  actor:    claude\n",
                "  tasks:    34 open\n"
            )
        );
    }
}
