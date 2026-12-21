//! The server's answer shapes (api §16) and their mapping to the git-mode
//! view structs.
//!
//! [`Row`] is the CLI row; [`view`](Row::view) makes it the
//! [`commands::ls::Row`] the git printers already take, so a cloud answer
//! prints through the same code as a local one. Times arrive as RFC 3339 and
//! are parsed into `DateTime<Utc>` here; a time that does not parse is the
//! client's `unexpected answer`, not a line of its own.
//!
//! [`display_id`] is the one rule for an id in output: the bare local id in
//! the target project, `<KEY>-<local id>` in any other, and [`moved_note`]
//! words the stderr note for an id the server answered from another project.

use crate::commands::ls;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer};

/// `GET /meta`.
#[derive(Deserialize)]
pub(super) struct Meta {
    pub(super) server_version: String,
}

/// `GET /auth/me`. `pub(super)` for `login`, which needs only the handle.
#[derive(Deserialize)]
pub(super) struct Me {
    pub(super) actor: Actor,
    #[serde(default)]
    pub(super) token: Option<TokenRec>,
}

#[derive(Deserialize)]
pub(super) struct Actor {
    pub(super) handle: String,
    pub(super) kind: String,
}

#[derive(Deserialize)]
pub(super) struct TokenRec {
    pub(super) name: String,
}

/// `GET /projects/<KEY>?counts=true`.
#[derive(Deserialize)]
pub(super) struct Project {
    pub(super) key: String,
    pub(super) name: String,
    pub(super) statuses: Statuses,
    #[serde(default)]
    pub(super) task_counts: Option<std::collections::BTreeMap<String, i64>>,
}

#[derive(Deserialize)]
pub(super) struct Statuses {
    pub(super) list: Vec<StatusName>,
}

#[derive(Deserialize)]
pub(super) struct StatusName {
    pub(super) name: String,
}

/// The api §16.1 CLI row. `id` is not read: [`Row::view`] derives the display
/// id from the project key and `local_id` with [`display_id`]. The server
/// sorts; the CLI never does.
#[derive(Deserialize)]
pub(super) struct Row {
    pub(super) local_id: String,
    pub(super) project_key: String,
    pub(super) title: String,
    pub(super) status: String,
    pub(super) priority: u8,
    #[serde(rename = "type")]
    pub(super) task_type: String,
    pub(super) assignee: Option<String>,
    pub(super) tags: Vec<String>,
    pub(super) links: Vec<String>,
    pub(super) related: Vec<String>,
    #[serde(deserialize_with = "utc")]
    pub(super) created_at: DateTime<Utc>,
    #[serde(deserialize_with = "utc")]
    pub(super) updated_at: DateTime<Utc>,
    #[serde(default, deserialize_with = "utc_opt")]
    pub(super) closed_at: Option<DateTime<Utc>>,
    pub(super) comment_count: usize,
    pub(super) attachment_count: usize,
    pub(super) dir: String,
    #[serde(default)]
    pub(super) body_md: Option<String>,
}

impl Row {
    /// The git-mode row. `comments` comes from `comment_count`, never from
    /// `attachment_count`; `closed_at` is as sent.
    pub(super) fn view(self, project: &str) -> ls::Row {
        ls::Row {
            id: display_id(project, &self.project_key, &self.local_id),
            priority: self.priority,
            status: self.status,
            title: self.title,
            task_type: self.task_type,
            tags: self.tags,
            assignee: self.assignee,
            links: self.links,
            related: self.related,
            created: self.created_at,
            updated: self.updated_at,
            closed_at: self.closed_at,
            attachments: self.attachment_count,
            comments: Some(self.comment_count),
            body: self.body_md.unwrap_or_default(),
            dir: self.dir,
        }
    }
}

/// The id as printed: the bare local id in `project`, `<KEY>-<local id>` in
/// another.
pub(super) fn display_id(project: &str, project_key: &str, local_id: &str) -> String {
    if project_key == project {
        local_id.to_string()
    } else {
        format!("{project_key}-{local_id}")
    }
}

/// The stderr note for an id the server answered from another project, or
/// `None` when it did not move (the same project, or the same display id).
pub(super) fn moved_note(
    given: &str,
    project: &str,
    project_key: &str,
    local_id: &str,
) -> Option<String> {
    if project_key == project {
        return None;
    }
    let id = display_id(project, project_key, local_id);
    (id != given).then(|| format!("note: {given} moved to {id}"))
}

/// The query pairs `ls` and `plan` share: `all=true`, `limit`, `long=true`, in
/// that order, each only when set. A `false` value is never sent.
pub(super) fn common_query(
    all: bool,
    limit: Option<usize>,
    long: bool,
) -> Vec<(&'static str, String)> {
    let mut query: Vec<(&'static str, String)> = Vec::new();
    if all {
        query.push(("all", "true".to_string()));
    }
    if let Some(n) = limit {
        query.push(("limit", n.to_string()));
    }
    if long {
        query.push(("long", "true".to_string()));
    }
    query
}

/// `GET /projects/<KEY>/tasks`.
#[derive(Deserialize)]
pub(super) struct Tasks {
    pub(super) tasks: Vec<Row>,
}

/// `GET /projects/<KEY>/tasks/<id>/plan`.
#[derive(Deserialize)]
pub(super) struct Plan {
    pub(super) task: Row,
    pub(super) counts: Vec<Count>,
    pub(super) steps: Vec<Step>,
}

#[derive(Deserialize)]
pub(super) struct Count {
    pub(super) status: String,
    pub(super) tasks: usize,
}

#[derive(Deserialize)]
pub(super) struct Step {
    #[serde(flatten)]
    pub(super) row: Row,
    pub(super) waits_on: Vec<String>,
}

/// An RFC 3339 timestamp as UTC, for the printers' `format_ts`.
fn utc<'de, D: Deserializer<'de>>(d: D) -> Result<DateTime<Utc>, D::Error> {
    let text = String::deserialize(d)?;
    DateTime::parse_from_rfc3339(&text)
        .map(|t| t.with_timezone(&Utc))
        .map_err(serde::de::Error::custom)
}

/// The same, for a field that may be `null` or absent.
fn utc_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<DateTime<Utc>>, D::Error> {
    match Option::<String>::deserialize(d)? {
        Some(text) => DateTime::parse_from_rfc3339(&text)
            .map(|t| Some(t.with_timezone(&Utc)))
            .map_err(serde::de::Error::custom),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::format_ts;

    const ROW: &str = r##"{"local_id":"14","project_key":"LGT","title":"t",
        "status":"todo","priority":2,"type":"bug","assignee":null,
        "tags":["a"],"links":["bug/1"],"related":["7"],
        "created_at":"2026-11-23T20:23:33.5+03:00",
        "updated_at":"2026-11-24T01:02:03Z","closed_at":null,
        "comment_count":2,"attachment_count":5,"dir":"2.14.t"}"##;

    #[test]
    fn a_row_views_with_the_utc_time_and_the_comment_count() {
        let row: Row = serde_json::from_str(ROW).unwrap();
        let view = row.view("LGT");
        assert_eq!(view.id, "14");
        assert_eq!(format_ts(&view.created), "2026-11-23T17:23:33Z");
        assert_eq!(format_ts(&view.updated), "2026-11-24T01:02:03Z");
        assert_eq!(view.comments, Some(2));
        assert_eq!(view.attachments, 5);
        assert_eq!(view.body, "");
    }

    #[test]
    fn a_row_keeps_the_closed_time() {
        let text = ROW.replace(
            r#""closed_at":null"#,
            r#""closed_at":"2026-11-25T00:00:00+02:00""#,
        );
        let row: Row = serde_json::from_str(&text).unwrap();
        let view = row.view("LGT");
        assert_eq!(
            view.closed_at.as_ref().map(format_ts).as_deref(),
            Some("2026-11-24T22:00:00Z")
        );
    }

    #[test]
    fn a_display_id_names_the_project_only_when_it_differs() {
        assert_eq!(display_id("LGT", "LGT", "14"), "14");
        assert_eq!(display_id("LGT", "OPS", "3"), "OPS-3");
    }

    #[test]
    fn moved_note_only_when_the_display_id_changed() {
        assert_eq!(moved_note("14", "LGT", "LGT", "14"), None);
        assert_eq!(moved_note("OPS-3", "LGT", "OPS", "3"), None);
        assert_eq!(
            moved_note("9", "LGT", "OPS", "4"),
            Some("note: 9 moved to OPS-4".to_string())
        );
    }

    #[test]
    fn common_query_sends_only_what_is_set_in_order() {
        assert_eq!(common_query(false, None, false), Vec::new());
        let want: Vec<(&str, String)> = [("all", "true"), ("limit", "3"), ("long", "true")]
            .into_iter()
            .map(|(key, value)| (key, value.to_string()))
            .collect();
        assert_eq!(common_query(true, Some(3), true), want);
    }
}
