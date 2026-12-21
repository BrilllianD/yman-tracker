//! `yman ls` in cloud mode (cloud §9.3).
//!
//! One `GET /projects/<KEY>/tasks` with the flags as a query: the server
//! filters, sorts and limits, so this module only maps each row to the git
//! view and calls the git printer. `-t` is checked here first, with git's tag
//! error, so a bad tag refuses before any request; an unknown `-s` status is
//! the server's error, since only the server knows the project's statuses.

use crate::cli::LsArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::commands::ls;
use crate::tags;
use crate::task::TaskType;
use anyhow::Result;

/// The query pairs, in a fixed order, each only when set. A `false` value is
/// never sent; `assignee` goes trimmed, `-` and empty as given.
fn query(a: &LsArgs) -> Result<Vec<(&'static str, String)>> {
    let mut query: Vec<(&'static str, String)> = Vec::new();
    for status in &a.statuses {
        query.push(("status", status.clone()));
    }
    for tag in tags::normalize_all(&a.tags)? {
        query.push(("tag", tag));
    }
    for task_type in &a.types {
        query.push(("type", TaskType::from(*task_type).as_str().to_string()));
    }
    if let Some(who) = &a.assignee {
        query.push(("assignee", who.trim().to_string()));
    }
    if let Some(priority) = a.priority {
        query.push(("priority", priority.to_string()));
    }
    if let Some(id) = &a.related {
        query.push(("related", id.clone()));
    }
    if let Some(text) = &a.grep {
        query.push(("q", text.clone()));
    }
    if a.all {
        query.push(("all", "true".to_string()));
    }
    if let Some(n) = a.limit {
        query.push(("limit", n.to_string()));
    }
    if a.long {
        query.push(("long", "true".to_string()));
    }
    Ok(query)
}

pub fn run(target: &Target, a: LsArgs) -> Result<()> {
    let query = query(&a)?;
    let client = Client::new(target)?;
    let answer: wire::Tasks = client.get(&client.project("/tasks"), &query)?;
    let rows: Vec<ls::Row> = answer
        .tasks
        .into_iter()
        .map(|row| row.view(&target.project))
        .collect();
    if a.json {
        ls::print_json(&rows, &[], a.long);
    } else {
        ls::print_table(&rows, &[], a.long);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::TypeArg;

    fn none() -> LsArgs {
        LsArgs {
            statuses: Vec::new(),
            tags: Vec::new(),
            types: Vec::new(),
            all: false,
            grep: None,
            assignee: None,
            priority: None,
            related: None,
            limit: None,
            long: false,
            json: false,
        }
    }

    #[test]
    fn no_flags_send_no_query() {
        assert_eq!(query(&none()).unwrap(), Vec::new());
    }

    #[test]
    fn every_flag_becomes_a_pair_in_order() {
        let a = LsArgs {
            statuses: vec!["todo".to_string(), "doing".to_string()],
            tags: vec!["Auth".to_string()],
            types: vec![TypeArg::Bug],
            all: true,
            grep: Some("login".to_string()),
            assignee: Some(" claude ".to_string()),
            priority: Some(2),
            related: Some("7".to_string()),
            limit: Some(3),
            long: true,
            json: false,
        };
        let want: Vec<(&str, String)> = [
            ("status", "todo"),
            ("status", "doing"),
            ("tag", "auth"),
            ("type", "bug"),
            ("assignee", "claude"),
            ("priority", "2"),
            ("related", "7"),
            ("q", "login"),
            ("all", "true"),
            ("limit", "3"),
            ("long", "true"),
        ]
        .into_iter()
        .map(|(key, value)| (key, value.to_string()))
        .collect();
        assert_eq!(query(&a).unwrap(), want);
    }

    #[test]
    fn a_bad_tag_is_the_git_tag_error() {
        let mut a = none();
        a.tags = vec!["a b".to_string()];
        assert_eq!(
            query(&a).unwrap_err().to_string(),
            "invalid tag \"a b\"; tags must not contain whitespace, commas or control characters"
        );
    }
}
