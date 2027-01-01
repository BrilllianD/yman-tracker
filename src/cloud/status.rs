//! `yman status` in cloud mode (cloud §6.1).
//!
//! Three reads — `/api/server/meta` for the server version, `/api/auth/me` for
//! the acting actor, `/api/projects/get` with `counts=true` for the project
//! and its counts — then a pure text or JSON renderer. The JSON keeps every
//! git-mode key with its neutral value, so a script testing `merge.in_progress`
//! or `worktree.dirty` keeps working, and adds a `cloud` object.

use crate::cli::StatusArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
#[cfg(test)]
use crate::cloud::wire::{Actor, StatusName, Statuses, TokenRec};
use crate::cloud::wire::{Me, Meta, Project};
use crate::json;
use anyhow::{Result, anyhow};
use std::collections::BTreeMap;

/// Everything both output forms report.
struct Report {
    url: String,
    server_version: String,
    key: String,
    name: String,
    handle: String,
    kind: String,
    token: Option<String>,
    /// Listed statuses in `statuses.list` order, zero included.
    counts: Vec<(String, i64)>,
    /// Tasks in statuses the project does not list.
    other: i64,
}

/// The three reads of cloud §6.5 and their answer shapes: `/api/server/meta`,
/// `/api/auth/me` and `/api/projects/get`, in that order.
pub(super) struct Snapshot {
    pub(super) meta: Meta,
    pub(super) me: Me,
    pub(super) project: Project,
    pub(super) counts: BTreeMap<String, i64>,
}

/// Make the shared three reads; every later failure keeps the client's error
/// and exit code.
pub(super) fn snapshot(target: &Target) -> Result<Snapshot> {
    let client = Client::new(target)?;
    let meta: Meta = client.read("/server/meta", &[])?;
    let me: Me = client.read("/auth/me", &[])?;
    let query = [
        ("project", target.project.clone()),
        ("counts", "true".to_string()),
    ];
    let project: Project = client.read("/projects/get", &query)?;
    let surprising = || {
        anyhow!(
            "unexpected answer from {}; the server may be newer than this yman",
            target.url
        )
    };
    let counts = project.task_counts.clone().ok_or_else(surprising)?;
    Ok(Snapshot {
        meta,
        me,
        project,
        counts,
    })
}

pub fn run(target: &Target, a: StatusArgs) -> Result<()> {
    let StatusArgs { json: as_json } = a;
    let s = snapshot(target)?;
    let report = build(&target.url, s.meta, s.me, s.project, s.counts);
    if as_json {
        println!("{}", json(&report));
    } else {
        print!("{}", text(&report));
    }
    Ok(())
}

/// Order the counts by `statuses.list`, counting the rest as `other`.
fn build(url: &str, meta: Meta, me: Me, project: Project, counts: BTreeMap<String, i64>) -> Report {
    let listed: Vec<&str> = project
        .statuses
        .list
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    let by_status: Vec<(String, i64)> = listed
        .iter()
        .map(|name| (name.to_string(), counts.get(*name).copied().unwrap_or(0)))
        .collect();
    let other: i64 = counts
        .iter()
        .filter(|(status, _)| !listed.contains(&status.as_str()))
        .map(|(_, n)| *n)
        .sum();
    Report {
        url: url.to_string(),
        server_version: meta.server_version,
        key: project.key,
        name: project.name,
        handle: me.actor.handle,
        kind: me.actor.kind,
        token: me.token.map(|t| t.name),
        counts: by_status,
        other,
    }
}

/// The four lines of cloud §6.1. `<sep>` is two spaces.
fn text(r: &Report) -> String {
    let token = match &r.token {
        Some(name) => format!(", token \"{name}\""),
        None => String::new(),
    };
    let mut parts: Vec<String> = r
        .counts
        .iter()
        .map(|(status, n)| format!("{status} {n}"))
        .collect();
    if r.other > 0 {
        parts.push(format!("other {}", r.other));
    }
    format!(
        "backend: cloud  {}  (server {})\n\
         project: {}  {}\n\
         actor:   {} ({}{})\n\
         tasks:   {}\n",
        r.url,
        r.server_version,
        r.key,
        r.name,
        r.handle,
        r.kind,
        token,
        parts.join("  ")
    )
}

/// The git-mode keys with their neutral values, plus `cloud`, as one line.
fn json(r: &Report) -> String {
    let mut by_status = json::Object::new();
    for (status, n) in &r.counts {
        by_status = by_status.raw(status, n.to_string());
    }
    let tasks = json::Object::new()
        .raw("by_status", by_status.finish())
        .raw("other", r.other.to_string())
        .raw("broken", "0")
        .finish();
    let worktree = json::Object::new().raw("dirty", "0").finish();
    let merge = json::Object::new()
        .raw("in_progress", "false")
        .raw("unmerged", json::strings(&[]))
        .finish();
    let cloud = json::Object::new()
        .str("url", &r.url)
        .str("project", &r.key)
        .str("actor", &r.handle)
        .str("server_version", &r.server_version)
        .finish();
    json::Object::new()
        .raw("local", "null")
        .raw("remote", "null")
        .str("refresh", "manual")
        .str("autosync", "off")
        .raw("hooks", "false")
        .raw("worktree", worktree)
        .raw("merge", merge)
        .raw("tasks", tasks)
        .raw("cloud", cloud)
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: [&str; 5] = ["todo", "doing", "blocked", "done", "cancelled"];

    /// The §6.1 example's inputs, through the same ordering `run` uses.
    fn report(token: Option<&str>) -> Report {
        build(
            "https://tracker.example.com",
            Meta {
                server_version: "0.4.0".to_string(),
                max_upload_bytes: None,
            },
            Me {
                actor: Actor {
                    handle: "claude".to_string(),
                    kind: "agent".to_string(),
                    aliases: Vec::new(),
                },
                token: token.map(|name| TokenRec {
                    name: name.to_string(),
                }),
            },
            Project {
                key: "LGT".to_string(),
                name: "Logistic".to_string(),
                statuses: Statuses {
                    list: LIST
                        .iter()
                        .map(|name| StatusName {
                            name: name.to_string(),
                            category: String::new(),
                        })
                        .collect(),
                },
                task_counts: None,
            },
            [
                ("todo", 31),
                ("doing", 2),
                ("blocked", 1),
                ("done", 420),
                ("cancelled", 12),
            ]
            .into_iter()
            .map(|(status, n)| (status.to_string(), n))
            .collect(),
        )
    }

    #[test]
    fn text_names_the_token_when_there_is_one() {
        assert_eq!(
            text(&report(Some("logistic laptop"))),
            "backend: cloud  https://tracker.example.com  (server 0.4.0)\n\
             project: LGT  Logistic\n\
             actor:   claude (agent, token \"logistic laptop\")\n\
             tasks:   todo 31  doing 2  blocked 1  done 420  cancelled 12\n"
        );
    }

    #[test]
    fn text_leaves_the_token_out_when_null() {
        assert_eq!(
            text(&report(None)),
            "backend: cloud  https://tracker.example.com  (server 0.4.0)\n\
             project: LGT  Logistic\n\
             actor:   claude (agent)\n\
             tasks:   todo 31  doing 2  blocked 1  done 420  cancelled 12\n"
        );
    }

    #[test]
    fn an_unlisted_status_becomes_other() {
        let r = build(
            "https://tracker.example.com",
            Meta {
                server_version: "0.4.0".to_string(),
                max_upload_bytes: None,
            },
            Me {
                actor: Actor {
                    handle: "claude".to_string(),
                    kind: "agent".to_string(),
                    aliases: Vec::new(),
                },
                token: None,
            },
            Project {
                key: "LGT".to_string(),
                name: "Logistic".to_string(),
                statuses: Statuses {
                    list: vec![StatusName {
                        name: "todo".to_string(),
                        category: String::new(),
                    }],
                },
                task_counts: None,
            },
            [("todo", 1), ("review", 2)]
                .into_iter()
                .map(|(status, n)| (status.to_string(), n))
                .collect(),
        );
        assert!(text(&r).ends_with("tasks:   todo 1  other 2\n"));
        let line = json(&r);
        assert!(
            line.contains(r#""by_status":{"todo":1},"other":2,"broken":0"#),
            "{line}"
        );
    }

    #[test]
    fn json_is_the_spec_example_on_one_line() {
        assert_eq!(
            json(&report(Some("logistic laptop"))),
            concat!(
                r#"{"local":null,"remote":null,"refresh":"manual","autosync":"off","hooks":false,"#,
                r#""worktree":{"dirty":0},"merge":{"in_progress":false,"unmerged":[]},"#,
                r#""tasks":{"by_status":{"todo":31,"doing":2,"blocked":1,"done":420,"cancelled":12},"#,
                r#""other":0,"broken":0},"cloud":{"url":"https://tracker.example.com","#,
                r#""project":"LGT","actor":"claude","server_version":"0.4.0"}}"#
            )
        );
    }
}
