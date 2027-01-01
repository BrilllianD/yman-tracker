//! `yman ls` in cloud mode (cloud §9.3).
//!
//! One `POST /api/tasks/list` with the flags as a JSON body: the server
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
use serde::Serialize;
use std::ops::Not;

/// The body of `POST /api/tasks/list` (api §8.5). A filter that is not set is
/// left out; the server refuses a field it does not know.
#[derive(Serialize, Debug)]
struct Filters {
    project: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    statuses: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    types: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assignee: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    priority: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    related: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    q: Option<String>,
    #[serde(skip_serializing_if = "Not::not")]
    all: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<usize>,
    #[serde(skip_serializing_if = "Not::not")]
    long: bool,
}

/// The flags as the body; `assignee` goes trimmed, `-` and empty as given.
fn filters(project: &str, a: &LsArgs) -> Result<Filters> {
    let LsArgs {
        statuses,
        tags,
        types,
        all,
        grep,
        assignee,
        priority,
        related,
        limit,
        long,
        json: _,
    } = a;
    Ok(Filters {
        project: project.to_string(),
        statuses: statuses.clone(),
        tags: tags::normalize_all(tags)?,
        types: types.iter().map(|t| TaskType::from(*t).as_str()).collect(),
        assignee: assignee.as_ref().map(|who| who.trim().to_string()),
        priority: *priority,
        related: related.clone(),
        q: grep.clone(),
        all: *all,
        limit: *limit,
        long: *long,
    })
}

pub fn run(target: &Target, a: LsArgs) -> Result<()> {
    let filters = filters(&target.project, &a)?;
    let client = Client::new(target)?;
    let answer: wire::Items<wire::Row> = client.ask("/tasks/list", &filters)?;
    let rows: Vec<ls::Row> = answer
        .items
        .into_iter()
        .map(|row| row.view(&target.project, &target.url))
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

    fn body(a: &LsArgs) -> String {
        serde_json::to_string(&filters("LGT", a).unwrap()).unwrap()
    }

    #[test]
    fn no_flags_send_the_project_only() {
        assert_eq!(body(&none()), r#"{"project":"LGT"}"#);
    }

    #[test]
    fn every_flag_becomes_a_field() {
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
        assert_eq!(
            body(&a),
            concat!(
                r#"{"project":"LGT","statuses":["todo","doing"],"tags":["auth"],"types":["bug"],"#,
                r#""assignee":"claude","priority":2,"related":"7","q":"login","all":true,"#,
                r#""limit":3,"long":true}"#
            )
        );
    }

    #[test]
    fn a_dash_or_empty_assignee_goes_as_given() {
        for who in ["-", ""] {
            let mut a = none();
            a.assignee = Some(who.to_string());
            assert_eq!(
                body(&a),
                format!(r#"{{"project":"LGT","assignee":"{who}"}}"#)
            );
        }
    }

    #[test]
    fn a_bad_tag_is_the_git_tag_error() {
        let mut a = none();
        a.tags = vec!["a b".to_string()];
        assert_eq!(
            filters("LGT", &a).unwrap_err().to_string(),
            "invalid tag \"a b\"; tags must not contain whitespace, commas or control characters"
        );
    }
}
