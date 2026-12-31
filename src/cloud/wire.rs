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
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

/// `GET /api/server/meta`.
#[derive(Deserialize)]
pub(super) struct Meta {
    pub(super) server_version: String,
    /// The largest upload the server accepts, when it names one.
    #[serde(default)]
    pub(super) max_upload_bytes: Option<u64>,
}

/// `GET /api/auth/me`.
/// `pub(super)` for `login`, which needs only the handle.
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
    /// Other names the same actor answers to; `YMAN_ACTOR` counts as one.
    #[serde(default)]
    pub(super) aliases: Vec<String>,
}

#[derive(Deserialize)]
pub(super) struct TokenRec {
    pub(super) name: String,
}

/// One note of a write answer (`notes`, api §8): printed on stderr as
/// `<level>: <message>`, in order. `code` and `tasks` are ignored.
#[derive(Deserialize)]
pub(super) struct Note {
    pub(super) level: String,
    pub(super) message: String,
}

/// Print each note on stderr, in the order the server sent it.
pub(super) fn print_notes(notes: &[Note]) {
    for note in notes {
        eprintln!("{}: {}", note.level, note.message);
    }
}

/// The body of a write about one task: the id as typed, the configured
/// project, then the fields of `body`.
#[derive(Serialize)]
pub(super) struct OnTask<'a, B> {
    pub(super) task: &'a str,
    pub(super) project: &'a str,
    #[serde(flatten)]
    pub(super) body: B,
}

/// The body of a write about the configured project: its key, then the fields
/// of `body`.
#[derive(Serialize)]
pub(super) struct InProject<'a, B> {
    pub(super) project: &'a str,
    #[serde(flatten)]
    pub(super) body: B,
}

/// The fields of `/api/tasks/decisions/create` after [`OnTask`]'s. No phase is
/// no key.
#[derive(Serialize)]
pub(super) struct NewDecision<'a> {
    pub(super) decision: &'a str,
    pub(super) why: &'a str,
    pub(super) evidence_class: &'a str,
    pub(super) evidence: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) phase: Option<&'a str>,
    pub(super) result: &'a str,
}

/// One record of `GET /api/tasks/decisions/list`; `id`, `task` and `position`
/// are not read, the server sorts.
#[derive(Deserialize)]
pub(super) struct Decision {
    pub(super) project_key: String,
    pub(super) local_id: String,
    pub(super) author_id: Option<String>,
    pub(super) author_raw: Option<String>,
    #[serde(deserialize_with = "utc")]
    pub(super) created_at: DateTime<Utc>,
    pub(super) phase: Option<String>,
    pub(super) decision: String,
    pub(super) why: String,
    pub(super) evidence_class: String,
    pub(super) evidence: String,
    pub(super) result: String,
}

/// The fields of `/api/tasks/create` (api §8.1) and of
/// `/api/tasks/create-from-sections` (api §8.2). Each field is
/// sent only when set, so the server applies its own defaults; `title` is
/// absent in `--sections` mode and `sections` absent otherwise.
#[derive(Serialize)]
pub(super) struct NewTask {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) body_md: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) sections: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) priority: Option<u8>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub(super) kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) assignee: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) links: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) relate: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) waits_on: Vec<String>,
}

/// One task in a write answer: the server's `TaskOut`, the list row
/// (`server/src/model/task.rs`) plus `dir` and `project_key`, the project the
/// task is in after the write, on which the note about a moved task depends.
/// A local id may be absent, and so may the folder.
#[derive(Deserialize)]
pub(super) struct Created {
    /// The task uuid.
    #[serde(default)]
    pub(super) id: Option<String>,
    #[serde(default)]
    pub(super) local_id: Option<String>,
    #[serde(default)]
    pub(super) project_key: Option<String>,
    #[serde(default)]
    pub(super) dir: Option<String>,
}

impl Created {
    /// The id as printed, `None` when the server sent no local id: the bare
    /// local id in `project`, `<KEY>-<local id>` from another. An absent
    /// `project_key` means the target project.
    pub(super) fn shown_id(&self, project: &str) -> Option<String> {
        let local_id = self.local_id.as_deref()?;
        Some(display_id(
            project,
            self.project_key.as_deref().unwrap_or(project),
            local_id,
        ))
    }
}

/// The fields of `/api/tasks/update` (api §8.3). Each field is
/// sent only when set; `assignee: Some(None)` is the explicit `null` that
/// clears it. Lists apply as a set: the server adds before it removes.
#[derive(Serialize, Default)]
pub(super) struct TaskPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) body_md: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) priority: Option<u8>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub(super) kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) assignee: Option<Option<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) tags_add: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) tags_remove: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) links_add: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) links_remove: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) relate: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) unrelate: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) waits_on: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) comment: Option<String>,
}

/// `{task, notes}` of one `add`.
#[derive(Deserialize)]
pub(super) struct Added {
    pub(super) task: Created,
    #[serde(default)]
    pub(super) notes: Vec<Note>,
}

/// `{items, notes}` of an `add --sections`.
#[derive(Deserialize)]
pub(super) struct AddedAll {
    pub(super) items: Vec<Created>,
    #[serde(default)]
    pub(super) notes: Vec<Note>,
}

/// The answer of one update or verb (api §8.3): the task as it now is, the
/// changed fields as `[old, new]` pairs, whether a comment was added, and the notes.
/// `changes` and `commented` are required: a missing one is an
/// `unexpected answer`, never `no changes`.
#[derive(Deserialize)]
pub(super) struct Patched {
    pub(super) task: Created,
    pub(super) changes: serde_json::Map<String, serde_json::Value>,
    pub(super) commented: bool,
    #[serde(default)]
    pub(super) notes: Vec<Note>,
}

/// The answer of `/api/tasks/claim`: [`Patched`] and the caller's handle, the
/// name for the uuid in `changes`.
#[derive(Deserialize)]
pub(super) struct Claimed {
    #[serde(flatten)]
    pub(super) patched: Patched,
    /// The caller's handle. Any JSON: a broken one must not turn a made claim
    /// into an error.
    #[serde(default)]
    pub(super) assignee: serde_json::Value,
}

/// The fields of `/api/tasks/<verb>` (api §8.3): none, or `comment`.
#[derive(Serialize)]
pub(super) struct VerbBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) comment: Option<String>,
}

/// The field of `/api/tasks/comments/create` (api §8.6): `body_md`. No comment
/// id is sent; the `Idempotency-Key` covers the retry.
#[derive(Serialize)]
pub(super) struct NewComment {
    pub(super) body_md: String,
}

/// The answer of `/api/tasks/delete` (api §8.7): the notes, nothing else.
#[derive(Deserialize)]
pub(super) struct Removed {
    #[serde(default)]
    pub(super) notes: Vec<Note>,
}

/// `GET /api/tasks/log` (api §8.7): the task's events, newest
/// first, and the git commits from before a conversion after them. There is
/// no cursor: the route takes a `limit` and the caller re-reads.
#[derive(Deserialize)]
pub(super) struct LogPage {
    pub(super) items: Vec<LogEntry>,
}

/// One entry of [`LogPage`]. An event carries a `kind`; a commit entry has
/// `commit` and `subject` and a null `kind` and `changes`. `source`, `seq` and
/// the rest of the event shape are not read.
#[derive(Deserialize)]
pub(super) struct LogEntry {
    #[serde(deserialize_with = "utc")]
    pub(super) at: DateTime<Utc>,
    pub(super) actor_id: Option<String>,
    pub(super) actor_raw: Option<String>,
    #[serde(default)]
    pub(super) kind: Option<String>,
    #[serde(default)]
    pub(super) changes: serde_json::Value,
    #[serde(default)]
    pub(super) commit: Option<String>,
    #[serde(default)]
    pub(super) subject: Option<String>,
}

/// `GET /api/sync/events` (api §7): one page of the feed, newest first, and the `seq`
/// to pass as `before` for the next page, null at the end.
#[derive(Deserialize)]
pub(super) struct EventPage {
    pub(super) items: Vec<Event>,
    #[serde(default)]
    pub(super) next: Option<i64>,
}

/// One feed event (sync-protocol §4.1). `kind` is always sent; `row` is the
/// task's row after the event and null when the event has no row.
#[derive(Deserialize)]
pub(super) struct Event {
    #[serde(deserialize_with = "utc")]
    pub(super) at: DateTime<Utc>,
    pub(super) actor_id: Option<String>,
    pub(super) actor_raw: Option<String>,
    pub(super) kind: String,
    #[serde(default)]
    pub(super) task_id: Option<String>,
    #[serde(default)]
    pub(super) changes: serde_json::Value,
    #[serde(default)]
    pub(super) row: Option<EventRow>,
}

/// The row of an [`Event`]: the feed prints the local id, and the title of a
/// creation. Every other field is ignored.
#[derive(Deserialize)]
pub(super) struct EventRow {
    pub(super) local_id: Option<String>,
    pub(super) title: String,
}

/// The answer of one attachment upload (api §8): the stored attachments in
/// request order, then the notes.
#[derive(Deserialize)]
pub(super) struct Uploaded {
    pub(super) items: Vec<Attachment>,
    #[serde(default)]
    pub(super) notes: Vec<Note>,
}

/// The field of `/api/tasks/attachments/delete` beside the task: the stored
/// name.
#[derive(Serialize)]
pub(super) struct AttachmentName<'a> {
    pub(super) name: &'a str,
}

/// The fields of `/api/projects/tags/rename` (api §8): `from` and `to`.
#[derive(Serialize)]
pub(super) struct TagRename {
    pub(super) from: String,
    pub(super) to: String,
}

/// The field of `/api/projects/tags/remove` (api §8): `tag`.
#[derive(Serialize)]
pub(super) struct TagRemove {
    pub(super) tag: String,
}

/// The answer of a tag removal (api §8): the number of tasks the server
/// changed, `0` when it wrote nothing, and their local ids; a task without one
/// is counted and not listed.
#[derive(Deserialize)]
pub(super) struct TagsEdited {
    pub(super) tasks: usize,
    pub(super) items: Vec<String>,
}

/// The answer of a tag rename: as [`TagsEdited`], with the ids of `items`
/// whose task carried the new tag before the rename.
#[derive(Deserialize)]
pub(super) struct TagsRenamed {
    pub(super) tasks: usize,
    pub(super) items: Vec<String>,
    pub(super) already_tagged: Vec<String>,
}

/// The field of `/api/projects/state/update` (api §8): `state_md`, the trimmed
/// text with no newline added. The answer is read as `IgnoredAny`.
#[derive(Serialize)]
pub(super) struct NewState {
    pub(super) state_md: String,
}

/// The fields of `/api/tasks/bulk` (api §8.4). Fields in the
/// server's order; `atomic` is always written, because the server's default
/// is `true`.
#[derive(Serialize)]
pub(super) struct Bulk {
    pub(super) tasks: Vec<String>,
    pub(super) op: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) set: Option<BulkSet>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) comment: Option<String>,
    pub(super) atomic: bool,
}

/// The `set` of a bulk `move` or `prio`: the update fields a bulk can
/// carry (api §8.4).
#[derive(Serialize)]
pub(super) struct BulkSet {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) priority: Option<u8>,
}

/// The answer of a bulk write with `atomic: false` (api §8.4): the tasks the
/// server applied, their change pairs, the notes and the first failure that
/// stopped the run.
#[derive(Deserialize)]
pub(super) struct BulkDone {
    pub(super) items: Vec<Created>,
    pub(super) changes: Vec<serde_json::Map<String, serde_json::Value>>,
    #[serde(default)]
    pub(super) notes: Vec<Note>,
    #[serde(default)]
    pub(super) failed: Option<Failed>,
}

/// The error a bulk write stopped on, a whole error object. The server's
/// sibling `task` field is not read: the error's parameters name the reference.
#[derive(Deserialize)]
pub(super) struct Failed {
    pub(super) error: serde_json::Value,
}

/// The name of an actor: the handle of the uuid, else the raw name the server
/// kept, else `None`.
pub(super) fn actor_name(
    id: &Option<String>,
    raw: &Option<String>,
    actors: &HashMap<String, String>,
) -> Option<String> {
    id.as_ref()
        .and_then(|id| actors.get(id).cloned())
        .or_else(|| raw.clone())
}

/// `GET /api/projects/conversion/get?project=<KEY>`; other fields are ignored.
#[derive(Deserialize)]
pub(super) struct Conversion {
    pub(super) project: String,
    pub(super) converted_head: String,
    pub(super) moved_to: String,
}

/// `GET /api/projects/get?project=<KEY>&counts=true`.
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
    /// `open`, `started`, `blocked`, `done` or `canceled` (api §10).
    pub(super) category: String,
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
    pub(super) due: Option<String>,
    #[serde(default)]
    pub(super) estimate_minutes: Option<i64>,
    #[serde(default)]
    pub(super) body_md: Option<String>,
}

impl Row {
    /// The git-mode row. `comments` comes from `comment_count`, never from
    /// `attachment_count`; `closed_at` is as sent. `url` is the web page of the
    /// task's own `<KEY>-<local id>`: the server sends no URL, and a task from
    /// another project links to that project, not the one asked for.
    pub(super) fn view(self, project: &str, base: &str) -> ls::Row {
        let url = task_url(base, &format!("{}-{}", self.project_key, self.local_id));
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
            due: self.due,
            estimate_minutes: self.estimate_minutes,
            url: Some(url),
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

/// A list answer under `/api`.
#[derive(Deserialize)]
pub(super) struct Items<T> {
    pub(super) items: Vec<T>,
}

/// `GET /api/tasks/plan`.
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

/// `GET /api/tasks/get` and `get-many` (api §16.2): one task as the server
/// stores it. `rev`, `relations`, `watching` and the other list-row fields
/// `show` does not print are ignored, as api §16 allows.
#[derive(Deserialize)]
pub(super) struct Detail {
    pub(super) local_id: String,
    pub(super) project_key: String,
    pub(super) title: String,
    pub(super) status: String,
    pub(super) priority: u8,
    #[serde(rename = "type")]
    pub(super) task_type: String,
    pub(super) assignee_id: Option<String>,
    pub(super) assignee_raw: Option<String>,
    pub(super) tags: Vec<String>,
    pub(super) links: Vec<String>,
    pub(super) related: Vec<String>,
    pub(super) related_by: Vec<String>,
    #[serde(deserialize_with = "utc")]
    pub(super) created_at: DateTime<Utc>,
    #[serde(deserialize_with = "utc")]
    pub(super) updated_at: DateTime<Utc>,
    #[serde(default, deserialize_with = "utc_opt")]
    pub(super) closed_at: Option<DateTime<Utc>>,
    pub(super) attachment_count: usize,
    #[serde(default)]
    pub(super) dir: Option<String>,
    #[serde(default)]
    pub(super) due: Option<String>,
    #[serde(default)]
    pub(super) estimate_minutes: Option<i64>,
    pub(super) body_md: String,
    pub(super) comments: Vec<Comment>,
    pub(super) comment_total: usize,
    pub(super) attachments: Vec<Attachment>,
    /// 0 from a server that does not send it.
    #[serde(default)]
    pub(super) decision_total: usize,
}

/// One comment of a [`Detail`] (api §16.3): the author is a uuid, or the raw
/// name the server could not match to an actor.
#[derive(Deserialize)]
pub(super) struct Comment {
    pub(super) author_id: Option<String>,
    pub(super) author_raw: Option<String>,
    pub(super) body_md: String,
    #[serde(deserialize_with = "utc")]
    pub(super) created_at: DateTime<Utc>,
}

/// One attachment of a [`Detail`] (api §16.3), resolved like [`Comment`].
#[derive(Deserialize)]
pub(super) struct Attachment {
    pub(super) name: String,
    #[serde(deserialize_with = "utc")]
    pub(super) added_at: DateTime<Utc>,
    pub(super) added_by: Option<String>,
    pub(super) added_by_raw: Option<String>,
}

/// `GET /api/projects/tags/list`: one folded tag and the tasks carrying it, in
/// the order the server sends (already folded and sorted).
#[derive(Deserialize)]
pub(super) struct TagCount {
    pub(super) tag: String,
    pub(super) tasks: usize,
}

/// `GET /api/projects/state/get`: `state_md` is never null and `""` means no
/// state; the two metadata fields are ignored.
#[derive(Deserialize)]
pub(super) struct State {
    pub(super) state_md: String,
}

/// The web task URL, `<base>/tasks/<full id>`. `check_url` guarantees the
/// base has no trailing slash.
pub(super) fn task_url(base: &str, full_id: &str) -> String {
    format!("{base}/tasks/{full_id}")
}

/// `GET /api/tasks/get-many` (api §8.5): the details in the given order, and
/// the ids the server could not find.
#[derive(Deserialize)]
pub(super) struct Details {
    pub(super) items: Vec<Detail>,
    pub(super) missing: Vec<String>,
}

/// One actor of `GET /api/actors/list?disabled=true` (api §11): only the uuid
/// and the handle are kept, to name the uuids a task carries.
#[derive(Deserialize)]
pub(super) struct ActorRef {
    pub(super) id: String,
    pub(super) handle: String,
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
        "comment_count":2,"attachment_count":5,"dir":"2.14.t",
        "due":"2026-12-01","estimate_minutes":90}"##;

    const BASE: &str = "https://t.example.test";

    #[test]
    fn a_row_views_with_the_utc_time_and_the_comment_count() {
        let row: Row = serde_json::from_str(ROW).unwrap();
        let view = row.view("LGT", BASE);
        assert_eq!(view.id, "14");
        assert_eq!(format_ts(&view.created), "2026-11-23T17:23:33Z");
        assert_eq!(format_ts(&view.updated), "2026-11-24T01:02:03Z");
        assert_eq!(view.comments, Some(2));
        assert_eq!(view.attachments, 5);
        assert_eq!(view.body, "");
        assert_eq!(view.due.as_deref(), Some("2026-12-01"));
        assert_eq!(view.estimate_minutes, Some(90));
        assert_eq!(
            view.url.as_deref(),
            Some("https://t.example.test/tasks/LGT-14")
        );
    }

    #[test]
    fn a_row_keeps_the_closed_time() {
        let text = ROW.replace(
            r#""closed_at":null"#,
            r#""closed_at":"2026-11-25T00:00:00+02:00""#,
        );
        let row: Row = serde_json::from_str(&text).unwrap();
        let view = row.view("LGT", BASE);
        assert_eq!(
            view.closed_at.as_ref().map(format_ts).as_deref(),
            Some("2026-11-24T22:00:00Z")
        );
    }

    #[test]
    fn a_row_links_to_its_own_project_when_viewed_from_another() {
        let text = ROW.replace(r#""project_key":"LGT""#, r#""project_key":"OPS""#);
        let row: Row = serde_json::from_str(&text).unwrap();
        let view = row.view("LGT", BASE);
        assert_eq!(view.id, "OPS-14");
        assert_eq!(
            view.url.as_deref(),
            Some("https://t.example.test/tasks/OPS-14")
        );
    }

    #[test]
    fn a_row_without_due_or_estimate_keeps_them_none() {
        let text = ROW.replace(
            ",\n        \"due\":\"2026-12-01\",\"estimate_minutes\":90",
            "",
        );
        let row: Row = serde_json::from_str(&text).unwrap();
        let view = row.view("LGT", BASE);
        assert_eq!(view.due, None);
        assert_eq!(view.estimate_minutes, None);
    }

    /// api §16.2, copied from `server/src/model/task.rs`: the list-row fields
    /// plus `dir`, `body_md`, `relations`, `related`, `related_by`,
    /// `comments`, `comment_total`, `attachments` and `watching`. `rev`,
    /// `relations` and `watching` are ignored; `assignee_raw` and `dir` are
    /// null.
    const DETAIL: &str = r##"{"id":"0f8fad5b-d9cb-469f-a165-70867728950e",
        "project_id":"1f8fad5b-d9cb-469f-a165-70867728950e","rev":7,
        "local_id":"14","project_key":"LGT","title":"t","status":"done",
        "category":"done","priority":2,"type":"bug","assignee_id":"a",
        "assignee_raw":null,"tags":["a"],"links":["bug/1"],"related":["7"],
        "related_by":["9"],"created_at":"2026-11-23T20:23:33.5+03:00",
        "updated_at":"2026-11-24T01:02:03Z",
        "closed_at":"2026-11-25T00:00:00+02:00","comment_count":3,
        "comment_total":3,"attachment_count":1,"dir":null,"body_md":"body",
        "relations":[],"watching":false,
        "comments":[{"id":"c1","task_id":"t","author_id":"b","author_raw":null,
            "body_md":"one","created_at":"2026-11-24T10:00:00Z",
            "edited_at":null}],
        "attachments":[{"id":"a1","task_id":"t","name":"f.png","size":3,
            "mime":"image/png","sha256":"00",
            "added_at":"2026-11-24T09:00:00Z","added_by":"a",
            "added_by_raw":null}]}"##;

    #[test]
    fn a_detail_parses_the_server_shape() {
        let d: Detail = serde_json::from_str(DETAIL).unwrap();
        assert_eq!(d.local_id, "14");
        assert_eq!(d.project_key, "LGT");
        assert_eq!(d.task_type, "bug");
        assert_eq!(format_ts(&d.created_at), "2026-11-23T17:23:33Z");
        assert_eq!(format_ts(&d.updated_at), "2026-11-24T01:02:03Z");
        assert_eq!(
            d.closed_at.as_ref().map(format_ts).as_deref(),
            Some("2026-11-24T22:00:00Z")
        );
        assert_eq!(d.dir, None);
        assert_eq!(d.comment_total, 3);
        assert_eq!(format_ts(&d.comments[0].created_at), "2026-11-24T10:00:00Z");
        assert_eq!(
            format_ts(&d.attachments[0].added_at),
            "2026-11-24T09:00:00Z"
        );
        assert_eq!(d.attachments[0].added_by.as_deref(), Some("a"));
        assert_eq!(d.attachments[0].name, "f.png");
    }

    #[test]
    fn a_meta_answer_carries_the_upload_limit_when_one_is_sent() {
        let with: Meta =
            serde_json::from_str(r#"{"server_version":"0.4.0","max_upload_bytes":1048576}"#)
                .unwrap();
        assert_eq!(with.server_version, "0.4.0");
        assert_eq!(with.max_upload_bytes, Some(1_048_576));

        let without: Meta = serde_json::from_str(r#"{"server_version":"0.4.0"}"#).unwrap();
        assert_eq!(without.max_upload_bytes, None);
    }

    #[test]
    fn an_upload_answer_keeps_the_attachment_order() {
        let answer: Uploaded = serde_json::from_str(
            r#"{"items":[
                {"id":"a1","task_id":"t","name":"one.bin","size":3,
                 "mime":"application/octet-stream","sha256":"00",
                 "added_at":"2026-11-24T09:00:00Z","added_by":null,
                 "added_by_raw":"alice"},
                {"id":"a2","task_id":"t","name":"two.txt","size":4,
                 "mime":"text/plain","sha256":"11",
                 "added_at":"2026-11-24T09:01:00Z","added_by":"a",
                 "added_by_raw":null}],
                "notes":[{"level":"warning","message":"m"}]}"#,
        )
        .unwrap();
        let names: Vec<&str> = answer.items.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["one.bin", "two.txt"]);
        assert_eq!(format_ts(&answer.items[0].added_at), "2026-11-24T09:00:00Z");
        assert_eq!(answer.items[0].added_by_raw.as_deref(), Some("alice"));
        assert_eq!(answer.notes.len(), 1);
        assert_eq!(answer.notes[0].message, "m");
    }

    #[test]
    fn a_tag_list_parses_the_bare_array() {
        let tags: Vec<TagCount> = serde_json::from_str(r#"[{"tag":"ui","tasks":3}]"#).unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].tag, "ui");
        assert_eq!(tags[0].tasks, 3);
    }

    #[test]
    fn a_state_ignores_the_metadata() {
        let state: State = serde_json::from_str(
            r#"{"state_md":"x\n","state_updated_at":"2026-12-21T10:00:00Z","state_updated_by":null}"#,
        )
        .unwrap();
        assert_eq!(state.state_md, "x\n");
    }

    #[test]
    fn task_url_joins_base_and_id() {
        assert_eq!(
            task_url("https://t.example.test", "LGT-14"),
            "https://t.example.test/tasks/LGT-14"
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

    /// The `task` of a write answer: the server's `TaskOut`, every list-row
    /// field of `server/src/model/task.rs` in order, plus `dir`. The server
    /// sends `project_key` too, in every write answer with a task; the constant
    /// leaves it out and the test below adds it.
    const CREATED: &str = r##"{"id":"0190f0a0-0000-7000-8000-000000000015",
        "project_id":"0190f0a0-0000-7000-8000-000000000001",
        "local_id":"15","title":"Fix login","status":"todo","category":"todo",
        "priority":2,"assignee_id":null,"created_by":null,"assignee_raw":null,
        "due":null,"type":"bug","tags":["ui"],"links":[],
        "created_at":"2026-12-21T10:00:00Z","updated_at":"2026-12-21T10:00:00Z",
        "closed_at":null,"comment_count":0,"attachment_count":0,"rev":1,
        "pending":false,"parent_id":null,"blocked_by":[],
        "estimate_minutes":null,"steps_total":0,"steps_closed":0,
        "dir":"todo/2.15.fix-login"}"##;

    #[test]
    fn a_created_task_parses_the_server_row_and_names_its_id() {
        let task: Created = serde_json::from_str(CREATED).unwrap();
        assert_eq!(
            task.id.as_deref(),
            Some("0190f0a0-0000-7000-8000-000000000015")
        );
        assert_eq!(task.shown_id("LGT").as_deref(), Some("15"));

        // A row that does carry a project key names the project it belongs to.
        let other = CREATED.replace(
            r#""title":"Fix login""#,
            r#""project_key":"OPS","title":"Fix login""#,
        );
        let other: Created = serde_json::from_str(&other).unwrap();
        assert_eq!(other.shown_id("LGT").as_deref(), Some("OPS-15"));

        // A task without a local id has no display id.
        let bare = CREATED.replace(r#""local_id":"15""#, r#""local_id":null"#);
        let bare: Created = serde_json::from_str(&bare).unwrap();
        assert_eq!(bare.shown_id("LGT"), None);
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

    /// An unset field is left out, never sent as `null`: `assignee: null` is
    /// the server's "clear", not "leave the default".
    #[test]
    fn new_task_serialises_only_what_is_set() {
        let bare = NewTask {
            title: Some("T".to_string()),
            body_md: None,
            sections: None,
            status: None,
            priority: None,
            kind: None,
            assignee: None,
            tags: Vec::new(),
            links: Vec::new(),
            relate: Vec::new(),
            waits_on: Vec::new(),
        };
        assert_eq!(serde_json::to_string(&bare).unwrap(), r#"{"title":"T"}"#);
        let full = NewTask {
            kind: Some("bug"),
            tags: vec!["ui".to_string()],
            ..bare
        };
        assert_eq!(
            serde_json::to_string(&full).unwrap(),
            r#"{"title":"T","type":"bug","tags":["ui"]}"#
        );
    }

    #[test]
    fn task_patch_serialises_only_what_is_set() {
        assert_eq!(serde_json::to_string(&TaskPatch::default()).unwrap(), "{}");
        let clear = TaskPatch {
            assignee: Some(None),
            ..TaskPatch::default()
        };
        assert_eq!(
            serde_json::to_string(&clear).unwrap(),
            r#"{"assignee":null}"#
        );
    }

    #[test]
    fn task_patch_serialises_every_field_in_order() {
        let patch = TaskPatch {
            title: Some("T".to_string()),
            body_md: Some("B".to_string()),
            status: Some("doing".to_string()),
            priority: Some(3),
            kind: Some("bug"),
            assignee: Some(Some("bob".to_string())),
            tags_add: vec!["a".to_string()],
            tags_remove: vec!["b".to_string()],
            links_add: vec!["l".to_string()],
            links_remove: vec!["m".to_string()],
            relate: vec!["2".to_string()],
            unrelate: vec!["3".to_string()],
            waits_on: vec!["4".to_string()],
            comment: Some("c".to_string()),
        };
        assert_eq!(
            serde_json::to_string(&patch).unwrap(),
            concat!(
                r#"{"title":"T","body_md":"B","status":"doing","priority":3,"type":"bug","#,
                r#""assignee":"bob","tags_add":["a"],"tags_remove":["b"],"links_add":["l"],"#,
                r#""links_remove":["m"],"relate":["2"],"unrelate":["3"],"waits_on":["4"],"#,
                r#""comment":"c"}"#
            )
        );
    }

    #[test]
    fn patched_requires_changes_and_commented() {
        let answer: Patched =
            serde_json::from_str(r#"{"task":{},"changes":{},"commented":false}"#).unwrap();
        assert!(answer.changes.is_empty());
        assert!(!answer.commented);
        assert!(serde_json::from_str::<Patched>(r#"{"task":{},"commented":false}"#).is_err());
        assert!(serde_json::from_str::<Patched>(r#"{"task":{},"changes":{}}"#).is_err());
    }

    #[test]
    fn a_verb_body_is_empty_or_a_comment() {
        assert_eq!(
            serde_json::to_string(&VerbBody { comment: None }).unwrap(),
            "{}"
        );
        assert_eq!(
            serde_json::to_string(&VerbBody {
                comment: Some("x".to_string())
            })
            .unwrap(),
            r#"{"comment":"x"}"#
        );
    }

    #[test]
    fn a_new_comment_body_is_exactly_the_text() {
        assert_eq!(
            serde_json::to_string(&NewComment {
                body_md: "x".to_string()
            })
            .unwrap(),
            r#"{"body_md":"x"}"#
        );
    }

    #[test]
    fn the_tag_bodies_are_exactly_the_server_fields() {
        assert_eq!(
            serde_json::to_string(&TagRename {
                from: "ui".to_string(),
                to: "frontend".to_string(),
            })
            .unwrap(),
            r#"{"from":"ui","to":"frontend"}"#
        );
        assert_eq!(
            serde_json::to_string(&TagRemove {
                tag: "ui".to_string(),
            })
            .unwrap(),
            r#"{"tag":"ui"}"#
        );
    }

    #[test]
    fn a_tag_edit_answer_needs_every_field() {
        let removed: TagsEdited = serde_json::from_str(r#"{"tasks":3,"items":["1"]}"#).unwrap();
        assert_eq!((removed.tasks, removed.items.len()), (3, 1));
        for missing in [r#"{"tasks":0}"#, r#"{"items":[]}"#] {
            assert!(
                serde_json::from_str::<TagsEdited>(missing).is_err(),
                "{missing}"
            );
        }
        for missing in [
            r#"{"items":[],"already_tagged":[]}"#,
            r#"{"tasks":0,"already_tagged":[]}"#,
            r#"{"tasks":0,"items":[]}"#,
        ] {
            assert!(
                serde_json::from_str::<TagsRenamed>(missing).is_err(),
                "{missing}"
            );
        }
    }

    #[test]
    fn a_write_body_puts_the_task_and_project_first() {
        let on_task = OnTask {
            task: "14",
            project: "LGT",
            body: &TaskPatch {
                assignee: Some(None),
                ..TaskPatch::default()
            },
        };
        assert_eq!(
            serde_json::to_string(&on_task).unwrap(),
            r#"{"task":"14","project":"LGT","assignee":null}"#
        );
        let empty = InProject {
            project: "LGT",
            body: serde_json::Map::new(),
        };
        assert_eq!(
            serde_json::to_string(&empty).unwrap(),
            r#"{"project":"LGT"}"#
        );
    }

    #[test]
    fn a_new_state_body_is_exactly_the_text() {
        assert_eq!(
            serde_json::to_string(&NewState {
                state_md: "x".to_string(),
            })
            .unwrap(),
            r#"{"state_md":"x"}"#
        );
    }

    #[test]
    fn a_removed_answer_carries_the_notes_or_none() {
        let answer: Removed = serde_json::from_str(
            r#"{"notes":[{"level":"note","code":"references_dropped",
                "message":"dropped 1 reference(s) to 1",
                "tasks":["0190f0a0-0000-7000-8000-0000000000aa"]}]}"#,
        )
        .unwrap();
        assert_eq!(answer.notes.len(), 1);
        assert_eq!(answer.notes[0].message, "dropped 1 reference(s) to 1");

        let none: Removed = serde_json::from_str("{}").unwrap();
        assert!(none.notes.is_empty());
    }

    /// api §8.7, every key the server sends for an event entry: a `+03:00`
    /// time with a fraction parses to the UTC second `format_ts` prints.
    #[test]
    fn a_log_entry_parses_the_server_shape() {
        let page: LogPage = serde_json::from_str(
            r#"{"items":[{"at":"2026-12-21T13:04:00.5+03:00",
                "actor_id":"a1","actor_raw":null,"source":"cli",
                "kind":"task.updated","changes":{"tags":[[],["ui"]]},
                "seq":42,"commit":null,"subject":null}]}"#,
        )
        .unwrap();
        let entry = &page.items[0];
        assert_eq!(format_ts(&entry.at), "2026-12-21T10:04:00Z");
        assert_eq!(entry.actor_id.as_deref(), Some("a1"));
        assert_eq!(entry.actor_raw, None);
        assert_eq!(entry.kind.as_deref(), Some("task.updated"));
        assert_eq!(entry.changes["tags"][1][0], "ui");
        assert_eq!(entry.commit, None);
        assert_eq!(entry.subject, None);
    }

    /// A commit entry has `kind`, `changes` and `seq` null and a 40-hex
    /// `commit` with its git subject.
    #[test]
    fn a_log_commit_entry_leaves_kind_and_changes_null() {
        let page: LogPage = serde_json::from_str(
            r#"{"items":[{"at":"2026-12-20T23:30:00-01:00",
                "actor_id":null,"actor_raw":"alice","source":"git",
                "kind":null,"changes":null,"seq":null,
                "commit":"2ce4b20aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "subject":"task(1): add \"X\""}]}"#,
        )
        .unwrap();
        let entry = &page.items[0];
        assert_eq!(format_ts(&entry.at), "2026-12-21T00:30:00Z");
        assert_eq!(entry.actor_raw.as_deref(), Some("alice"));
        assert_eq!(entry.kind, None);
        assert_eq!(entry.changes, serde_json::Value::Null);
        assert_eq!(
            entry.commit.as_deref(),
            Some("2ce4b20aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(entry.subject.as_deref(), Some("task(1): add \"X\""));
    }

    /// A last page has `next: null`; an event whose kind has no task row
    /// carries `row: null`.
    #[test]
    fn an_event_page_ends_with_a_null_next_and_takes_a_null_row() {
        let page: EventPage = serde_json::from_str(
            r#"{"items":[{"seq":41,"at":"2026-12-21T10:00:00Z",
                "actor_id":"a1","actor_raw":null,"source":"cli",
                "task_id":null,"kind":"project.state_updated","changes":{},
                "row":null,"request_id":null}],"next":null}"#,
        )
        .unwrap();
        assert_eq!(page.next, None);
        assert_eq!(page.items[0].kind, "project.state_updated");
        assert_eq!(page.items[0].task_id, None);
        assert!(page.items[0].row.is_none());

        let with_row: EventPage = serde_json::from_str(
            r#"{"items":[{"at":"2026-12-21T10:00:00Z","actor_id":null,
                "actor_raw":"alice","kind":"comment.added","changes":{},
                "row":{"local_id":"1","title":"Fix login"}}],"next":40}"#,
        )
        .unwrap();
        assert_eq!(with_row.next, Some(40));
        let row = with_row.items[0].row.as_ref().unwrap();
        assert_eq!(row.local_id.as_deref(), Some("1"));
        assert_eq!(row.title, "Fix login");
    }

    /// `atomic` is always written: the server's default is `true`, so a
    /// skipped field would make every multi-id verb all-or-none.
    #[test]
    fn a_bulk_body_writes_atomic_last() {
        let done = Bulk {
            tasks: vec!["1".to_string(), "2".to_string()],
            op: "done",
            set: None,
            comment: Some("x".to_string()),
            atomic: false,
        };
        assert_eq!(
            serde_json::to_string(&done).unwrap(),
            r#"{"tasks":["1","2"],"op":"done","comment":"x","atomic":false}"#
        );
        let moved = Bulk {
            tasks: vec!["1".to_string(), "2".to_string()],
            op: "set",
            set: Some(BulkSet {
                status: Some("doing".to_string()),
                priority: None,
            }),
            comment: None,
            atomic: false,
        };
        assert_eq!(
            serde_json::to_string(&moved).unwrap(),
            r#"{"tasks":["1","2"],"op":"set","set":{"status":"doing"},"atomic":false}"#
        );
    }

    #[test]
    fn a_bulk_answer_parses_with_and_without_a_failure() {
        let ok: BulkDone = serde_json::from_str(
            r#"{"items":[{"local_id":"1"}],"changes":[{"status":["todo","done"]}],
                "notes":[],"failed":null}"#,
        )
        .unwrap();
        assert_eq!(ok.items.len(), 1);
        assert_eq!(ok.changes[0]["status"][1], "done");
        assert!(ok.notes.is_empty());
        assert!(ok.failed.is_none());

        let stopped: BulkDone = serde_json::from_str(
            r#"{"items":[{"local_id":"1"}],"changes":[{}],
                "notes":[{"level":"note","message":"m"}],
                "failed":{"task":"99","error":{"code":"tasks.task_not_found",
                    "params":{"ref":"99"},"errors":[],"detail":"d","request_id":"r"}}}"#,
        )
        .unwrap();
        assert_eq!(
            stopped.failed.as_ref().unwrap().error["code"],
            "tasks.task_not_found"
        );
        assert_eq!(stopped.notes[0].message, "m");
    }

    #[test]
    fn a_bulk_answer_needs_its_changes() {
        assert!(
            serde_json::from_str::<BulkDone>(r#"{"items":[],"notes":[],"failed":null}"#).is_err()
        );
    }

    #[test]
    fn claimed_never_fails_on_its_assignee() {
        let body =
            |extra: &str| format!(r#"{{"task":{ROW},"changes":{{}},"commented":false{extra}}}"#);
        for extra in [
            r#","assignee":"claude""#,
            "",
            r#","assignee":null"#,
            r#","assignee":7"#,
        ] {
            let claimed: Claimed = serde_json::from_str(&body(extra)).expect(extra);
            assert!(!claimed.patched.commented, "{extra}");
        }
        for broken in [
            format!(r#"{{"task":{ROW},"commented":false,"assignee":"claude"}}"#),
            format!(r#"{{"task":{ROW},"changes":{{}},"assignee":"claude"}}"#),
        ] {
            assert!(
                serde_json::from_str::<Claimed>(&broken).is_err(),
                "{broken}"
            );
        }
    }
}
