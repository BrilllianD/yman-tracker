//! `yman log` in cloud mode (cloud §9.4, api §8.7 and §7): the task's log or
//! the project's event feed, one line per event, newest first.
//!
//! With an id, `GET /api/tasks/log` answers for a deleted task too and carries
//! the commits from before a conversion; a task the server never saw is exit 4
//! through `read_task`. Without an id, `GET /api/sync/events` is the only paged
//! route and the project's feed: there is no project log. Each
//! event renders through [`subject`] into git mode's commit grammar; `-n`
//! counts printed lines, so the task log re-reads with a doubled `limit` and
//! the feed reads further pages with `before`.

use crate::cli::LogArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::set::change_tokens;
use crate::cloud::wire;
use crate::cloud::wire::{Event, EventPage, LogEntry, LogPage};
use crate::commands::quote_title;
use crate::errors::NotFound;
use crate::task::format_ts;
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::HashMap;

/// One line about to print, before the actor list and the current title are
/// known.
struct Item {
    at: DateTime<Utc>,
    actor_id: Option<String>,
    actor_raw: Option<String>,
    line: Line,
    assignee_ids: Vec<String>,
}

enum Line {
    /// The event's subject, from [`subject`].
    Subject(String),
    /// A commit entry's `<hash> <subject>`, as git mode prints it.
    Commit { commit: String, subject: String },
}

/// `<at UTC>  <actor>  <subject>` (two spaces), or the commit line, which
/// keeps git's form.
fn render(item: &Item, actors: &HashMap<String, String>) -> String {
    match &item.line {
        Line::Commit { commit, subject } => format!("{} {subject}", short(commit)),
        Line::Subject(subject) => format!(
            "{}  {}  {subject}",
            format_ts(&item.at),
            wire::actor_name(&item.actor_id, &item.actor_raw, actors)
                .unwrap_or_else(|| "-".to_string())
        ),
    }
}

/// The first seven characters of a commit hash.
fn short(commit: &str) -> String {
    commit.chars().take(7).collect()
}

pub(super) fn run(target: &Target, a: LogArgs) -> Result<()> {
    let LogArgs { id, number } = a;
    match &id {
        Some(id) => task_log(target, id, number),
        None => feed(target, number),
    }
}

/// The task's log, `GET /api/tasks/log?limit=<L>`: re-read with `L * 2`
/// while fewer than `n` lines print and the server answered a full page.
/// Then the current title, when the log holds no title before its creation,
/// and the actor list when a printed line names a uuid.
fn task_log(target: &Target, id: &str, n: usize) -> Result<()> {
    // An empty id names no task either; git mode reports it not found without
    // a lookup.
    if id.is_empty() {
        return Err(NotFound::new(format!("task {id} not found")).into());
    }
    let client = Client::new(target)?;
    let mut limit = u32::try_from(n).unwrap_or(u32::MAX);
    let entries = loop {
        let mut page: LogPage =
            client.read_task("/tasks/log", id, &[("limit", limit.to_string())])?;
        for entry in &mut page.items {
            relate(&mut entry.changes, &target.project);
        }
        let full = page.items.len() == limit as usize;
        let printed = walk_log(&page.items, id, None, n, &HashMap::new()).0.len();
        if printed >= n || !full || limit == u32::MAX {
            break page.items;
        }
        limit = limit.saturating_mul(2);
    };

    let title = if needs_title(&entries, id, n) {
        let detail: wire::Detail = client.read_task("/tasks/get", id, &[])?;
        Some(detail.title)
    } else {
        None
    };

    let probe = walk_log(&entries, id, None, n, &HashMap::new()).0;
    let actors = actor_names(&client, &probe)?;
    for item in walk_log(&entries, id, title.as_deref(), n, &actors).0 {
        println!("{}", render(&item, &actors));
    }
    Ok(())
}

/// The project's feed, `GET /api/sync/events?project=<KEY>&limit=<P>` with
/// `P = min(n, 200)`, paged with `before=<next>` while fewer than `n` lines
/// print. `-n 0` sends nothing.
fn feed(target: &Target, n: usize) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let client = Client::new(target)?;
    let limit = n.min(200);
    let mut events: Vec<Event> = Vec::new();
    let mut before: Option<i64> = None;
    loop {
        let mut query: Vec<(&str, String)> = vec![
            ("project", target.project.clone()),
            ("limit", limit.to_string()),
        ];
        if let Some(next) = before {
            query.push(("before", next.to_string()));
        }
        let mut page: EventPage = client.read("/sync/events", &query)?;
        for event in &mut page.items {
            relate(&mut event.changes, &target.project);
        }
        let next = page.next;
        events.extend(page.items);
        if event_items(&events, n, &HashMap::new()).len() >= n || next.is_none() {
            break;
        }
        before = next;
    }

    let probe = event_items(&events, n, &HashMap::new());
    let actors = actor_names(&client, &probe)?;
    for item in event_items(&events, n, &actors) {
        println!("{}", render(&item, &actors));
    }
    Ok(())
}

/// Replaces the typed `relations` of an event with the untyped
/// `related: [removed, added]` pair, so the subject names the tasks as git
/// mode does. Only the task's own relations count (api §8.7): a task another
/// one waits on gets no line. A target that only changed its kind is on both
/// sides and prints nothing.
fn relate(changes: &mut Value, project: &str) {
    let Some(map) = changes.as_object_mut() else {
        return;
    };
    let Some(relations) = map.remove("relations") else {
        return;
    };
    let ids = |side: &str| {
        let mut ids: Vec<String> = Vec::new();
        for entry in relations[side].as_array().into_iter().flatten() {
            if entry["own"] != true {
                continue;
            }
            if let (Some(key), Some(local)) =
                (entry["project_key"].as_str(), entry["local_id"].as_str())
            {
                let id = wire::display_id(project, key, local);
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        ids
    };
    let pair = serde_json::json!([ids("removed"), ids("added")]);
    map.insert("related".to_string(), pair);
}

/// The `/api/actors/list?disabled=true` read, only when a printed line names a uuid:
/// an `actor_id` of an event, or an `assignee_id` value of a printed update.
/// A commit line prints no actor, so its `actor_id` counts for nothing.
fn actor_names(client: &Client, items: &[Item]) -> Result<HashMap<String, String>> {
    let needed = items.iter().any(|item| {
        !matches!(item.line, Line::Commit { .. })
            && (item.actor_id.is_some() || !item.assignee_ids.is_empty())
    });
    if !needed {
        return Ok(HashMap::new());
    }
    let list: wire::Items<wire::ActorRef> =
        client.read("/actors/list", &[("disabled", "true".to_string())])?;
    Ok(list
        .items
        .into_iter()
        .map(|actor| (actor.id, actor.handle))
        .collect())
}

/// The printed items of the task log up to `n` lines, newest first, and
/// whether a creation is reached with no title in force. The walk goes
/// backwards, so a retitle's old value and a deletion's title are the title
/// of every older entry.
fn walk_log(
    entries: &[LogEntry],
    id: &str,
    seed: Option<&str>,
    n: usize,
    actors: &HashMap<String, String>,
) -> (Vec<Item>, bool) {
    let mut title = seed.map(str::to_string);
    let mut needs = false;
    let mut items = Vec::new();
    for entry in entries {
        if items.len() >= n {
            break;
        }
        if let (Some(commit), Some(subject)) = (&entry.commit, &entry.subject) {
            items.push(Item {
                at: entry.at,
                actor_id: entry.actor_id.clone(),
                actor_raw: entry.actor_raw.clone(),
                line: Line::Commit {
                    commit: commit.clone(),
                    subject: subject.clone(),
                },
                assignee_ids: Vec::new(),
            });
            continue;
        }
        let Some(kind) = entry.kind.as_deref() else {
            continue;
        };
        if kind == "task.created" && title.is_none() {
            needs = true;
        }
        if let Some(subject) = subject(kind, &entry.changes, id, title.as_deref(), true, actors) {
            items.push(Item {
                at: entry.at,
                actor_id: entry.actor_id.clone(),
                actor_raw: entry.actor_raw.clone(),
                line: Line::Subject(subject),
                assignee_ids: assignee_ids(&entry.changes),
            });
        }
        update_title(&mut title, kind, &entry.changes);
    }
    (items, needs)
}

/// [`walk_log`] without a seed: whether the current title must be read.
fn needs_title(entries: &[LogEntry], id: &str, n: usize) -> bool {
    walk_log(entries, id, None, n, &HashMap::new()).1
}

/// The title in force for the entries older than this one.
fn update_title(title: &mut Option<String>, kind: &str, changes: &Value) {
    match kind {
        "task.deleted" | "task.moved_away" => {
            if let Some(text) = changes.get("title").and_then(Value::as_str) {
                *title = Some(text.to_string());
            }
        }
        "task.updated" => {
            if let Some((old, _)) = pair(changes, "title") {
                *title = old.as_str().map(str::to_string);
            }
        }
        _ => {}
    }
}

/// The printed items of the feed up to `n` lines, in the server's order.
fn event_items(events: &[Event], n: usize, actors: &HashMap<String, String>) -> Vec<Item> {
    let mut items = Vec::new();
    for event in events {
        if items.len() >= n {
            break;
        }
        if let Some(item) = event_item(event, actors) {
            items.push(item);
        }
    }
    items
}

fn event_item(event: &Event, actors: &HashMap<String, String>) -> Option<Item> {
    let id = feed_id(event);
    let title = (event.kind == "task.created")
        .then(|| event.row.as_ref().map(|row| row.title.as_str()))
        .flatten();
    let subject = subject(
        &event.kind,
        &event.changes,
        &id,
        title,
        event.task_id.is_some(),
        actors,
    )?;
    Some(Item {
        at: event.at,
        actor_id: event.actor_id.clone(),
        actor_raw: event.actor_raw.clone(),
        line: Line::Subject(subject),
        assignee_ids: assignee_ids(&event.changes),
    })
}

/// The `<id>` a feed event prints: the row's local id; for a deletion the id
/// it carried; for a move away the id it left; `-` when the event names
/// none.
fn feed_id(event: &Event) -> String {
    let id = match event.kind.as_str() {
        "task.deleted" => changes_str(&event.changes, "local_id"),
        "task.moved_away" => changes_first(&event.changes, "local_id"),
        _ => event.row.as_ref().and_then(|row| row.local_id.clone()),
    };
    id.unwrap_or_else(|| "-".to_string())
}

fn changes_str(changes: &Value, key: &str) -> Option<String> {
    changes.get(key)?.as_str().map(str::to_string)
}

fn changes_first(changes: &Value, key: &str) -> Option<String> {
    changes
        .get(key)?
        .as_array()?
        .first()?
        .as_str()
        .map(str::to_string)
}

/// The uuid values of a `changes.assignee_id` pair.
fn assignee_ids(changes: &Value) -> Vec<String> {
    changes
        .get("assignee_id")
        .and_then(Value::as_array)
        .map(|sides| {
            sides
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The subject of one event in git mode's commit grammar. `title` is the
/// creation's title; `has_task` says whether the event belongs to a task.
fn subject(
    kind: &str,
    changes: &Value,
    id: &str,
    title: Option<&str>,
    has_task: bool,
    actors: &HashMap<String, String>,
) -> Option<String> {
    match kind {
        "task.created" => Some(format!(
            "task({id}): add \"{}\"",
            quote_title(title.unwrap_or_default())
        )),
        "task.updated" => {
            let tokens = changes
                .as_object()
                .map(|map| change_tokens(map, actors))
                .unwrap_or_default();
            (!tokens.is_empty())
                .then(|| format!("task({id}): set {}", quote_title(&tokens.join(" "))))
        }
        "task.deleted" => Some(format!(
            "task({id}): remove \"{}\"",
            quote_title(
                changes
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            )
        )),
        "comment.added" => Some(format!("task({id}): comment")),
        "decision.added" => Some(format!("task({id}): decide")),
        // Git mode has no commit that removes a decision.
        "decision.deleted" => None,
        "attachment.added" => Some(format!(
            "task({id}): attach {}",
            changes
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
        )),
        "attachment.removed" => Some(format!(
            "task({id}): detach {}",
            changes
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
        )),
        "project.state_updated" => Some("yman: state".to_string()),
        _ if has_task => Some(format!("task({id}): {kind}")),
        _ => Some(format!("yman: {kind}")),
    }
}

/// The `[old, new]` of one changed key, when the entry has that shape.
fn pair<'a>(changes: &'a Value, key: &str) -> Option<(&'a Value, &'a Value)> {
    let entry = changes.get(key)?.as_array()?;
    Some((entry.first()?, entry.get(1)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    fn actors(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(id, name)| (id.to_string(), name.to_string()))
            .collect()
    }

    fn log_entry(at: &str, kind: Option<&str>, changes: &str) -> LogEntry {
        LogEntry {
            at: DateTime::parse_from_rfc3339(at)
                .unwrap()
                .with_timezone(&Utc),
            actor_id: None,
            actor_raw: None,
            kind: kind.map(str::to_string),
            changes: serde_json::from_str(changes).unwrap(),
            commit: None,
            subject: None,
        }
    }

    fn subjects(entries: &[LogEntry], seed: Option<&str>) -> (Vec<String>, bool) {
        let (items, needs) = walk_log(entries, "5", seed, 20, &HashMap::new());
        let texts = items
            .iter()
            .map(|item| match &item.line {
                Line::Subject(text) => text.clone(),
                Line::Commit { .. } => panic!("expected an event entry"),
            })
            .collect();
        (texts, needs)
    }

    #[test]
    fn every_kind_renders_its_subject() {
        let none = HashMap::new();
        let cases = [
            (
                "task.created",
                r#"{}"#,
                Some("Fix \"login\""),
                true,
                Some("task(5): add \"Fix 'login'\""),
            ),
            (
                "task.updated",
                r#"{"status":["todo","doing"]}"#,
                None,
                true,
                Some("task(5): set status=todo->doing"),
            ),
            ("task.updated", r#"{"steps_total":[0,1]}"#, None, true, None),
            (
                "task.deleted",
                r#"{"local_id":"5","title":"Gone"}"#,
                None,
                true,
                Some("task(5): remove \"Gone\""),
            ),
            (
                "comment.added",
                r#"{}"#,
                None,
                true,
                Some("task(5): comment"),
            ),
            (
                "decision.added",
                r#"{"id":"a","result":"open"}"#,
                None,
                true,
                Some("task(5): decide"),
            ),
            ("decision.deleted", r#"{"id":"a"}"#, None, true, None),
            (
                "attachment.added",
                r#"{"name":"f.png"}"#,
                None,
                true,
                Some("task(5): attach f.png"),
            ),
            (
                "attachment.removed",
                r#"{"id":"a","name":"f.png"}"#,
                None,
                true,
                Some("task(5): detach f.png"),
            ),
            (
                "project.state_updated",
                r#"{}"#,
                None,
                false,
                Some("yman: state"),
            ),
            (
                "task.moved_away",
                r#"{}"#,
                None,
                true,
                Some("task(5): task.moved_away"),
            ),
            (
                "history.purged",
                r#"{}"#,
                None,
                false,
                Some("yman: history.purged"),
            ),
        ];
        for (kind, body, title, has_task, want) in cases {
            assert_eq!(
                subject(kind, &changes(body), "5", title, has_task, &none).as_deref(),
                want,
                "{kind}"
            );
        }
    }

    #[test]
    fn relations_print_as_git_mode_prints_related() {
        let one = |key: &str, id: &str, own: bool| {
            format!(
                r#"{{"kind":"k","to":"u","project_key":"{key}","local_id":"{id}","own":{own}}}"#
            )
        };
        let (two, ops, echo) = (
            one("LGT", "2", true),
            one("OPS", "3", true),
            one("LGT", "6", false),
        );
        let cases = [
            (format!(r#"{{"added":[{two}]}}"#), Some("related=+2")),
            (
                format!(r#"{{"added":[{ops}],"removed":[{two}]}}"#),
                Some("related=+OPS-3,-2"),
            ),
            // The other end of a `--waits-on`.
            (format!(r#"{{"added":[{echo}]}}"#), None),
            (format!(r#"{{"added":[{echo},{two}]}}"#), Some("related=+2")),
            // A new kind for the same target.
            (format!(r#"{{"added":[{two}],"removed":[{two}]}}"#), None),
        ];
        for (relations, want) in cases {
            let mut body = changes(&format!(r#"{{"relations":{relations}}}"#));
            relate(&mut body, "LGT");
            assert_eq!(
                subject("task.updated", &body, "5", None, true, &HashMap::new()),
                want.map(|token| format!("task(5): set {token}")),
                "{relations}"
            );
        }
    }

    #[test]
    fn a_retitle_gives_the_creation_its_old_title() {
        let entries = [
            log_entry(
                "2026-12-21T10:01:00Z",
                Some("task.updated"),
                r#"{"title":["Fix login","Fix logout"]}"#,
            ),
            log_entry("2026-12-21T10:00:00Z", Some("task.created"), "{}"),
        ];
        let (texts, needs) = subjects(&entries, None);
        assert_eq!(texts, ["task(5): set title", "task(5): add \"Fix login\""]);
        assert!(!needs);
    }

    #[test]
    fn a_creation_without_a_title_needs_the_detail() {
        let entries = [
            log_entry(
                "2026-12-21T10:01:00Z",
                Some("task.updated"),
                r#"{"status":["todo","doing"]}"#,
            ),
            log_entry("2026-12-21T10:00:00Z", Some("task.created"), "{}"),
        ];
        let (_, needs) = subjects(&entries, None);
        assert!(needs);
        assert!(needs_title(&entries, "5", 20));

        // With the current title as the seed, the creation reads it.
        let (texts, _) = subjects(&entries, Some("Fix login"));
        assert_eq!(
            texts,
            [
                "task(5): set status=todo->doing",
                "task(5): add \"Fix login\""
            ]
        );
    }

    #[test]
    fn a_deletion_carries_the_title_of_the_creation_it_ends() {
        let entries = [
            log_entry(
                "2026-12-21T10:01:00Z",
                Some("task.deleted"),
                r#"{"local_id":"5","title":"Old"}"#,
            ),
            log_entry("2026-12-21T10:00:00Z", Some("task.created"), "{}"),
        ];
        let (texts, needs) = subjects(&entries, None);
        assert_eq!(texts, ["task(5): remove \"Old\"", "task(5): add \"Old\""]);
        assert!(!needs);
    }

    #[test]
    fn only_the_lines_before_the_cut_are_walked() {
        let entries = [
            log_entry(
                "2026-12-21T10:02:00Z",
                Some("task.updated"),
                r#"{"steps_total":[0,1]}"#,
            ),
            log_entry(
                "2026-12-21T10:01:00Z",
                Some("task.updated"),
                r#"{"status":["todo","doing"]}"#,
            ),
            log_entry("2026-12-21T10:00:00Z", Some("task.created"), "{}"),
        ];
        assert!(!needs_title(&entries, "5", 1));
        assert!(needs_title(&entries, "5", 2));
    }

    #[test]
    fn a_commit_entry_keeps_gits_form() {
        let entry = LogEntry {
            at: DateTime::parse_from_rfc3339("2026-12-21T09:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
            actor_id: None,
            actor_raw: None,
            kind: None,
            changes: Value::Null,
            commit: Some("2ce4b20aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string()),
            subject: Some("task(5): add \"X\"".to_string()),
        };
        let (items, needs) = walk_log(&[entry], "5", None, 20, &HashMap::new());
        assert!(!needs);
        assert_eq!(
            render(&items[0], &HashMap::new()),
            "2ce4b20 task(5): add \"X\""
        );
    }

    /// A git project's log is commit lines only: none of them prints an
    /// actor, so the run must not spend a request on the actor list.
    #[test]
    fn a_commit_only_log_reads_no_actors() {
        let entry = LogEntry {
            at: DateTime::parse_from_rfc3339("2026-12-21T09:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
            actor_id: Some("a1".to_string()),
            actor_raw: None,
            kind: None,
            changes: Value::Null,
            commit: Some("2ce4b20aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string()),
            subject: Some("task(5): add \"X\"".to_string()),
        };
        let (items, _) = walk_log(&[entry], "5", None, 20, &HashMap::new());

        // A port that was bound and dropped refuses the connection, so a
        // read would fail instead of answering an empty map.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let target = Target {
            url: format!("http://{addr}"),
            project: "LGT".to_string(),
            leftover: false,
        };
        let client = Client::with_token(&target, "yms_test".to_string()).unwrap();
        assert!(actor_names(&client, &items).unwrap().is_empty());
    }

    #[test]
    fn the_line_has_the_time_the_actor_and_two_spaces() {
        let mut entry = log_entry(
            "2026-12-21T13:04:00.5+03:00",
            Some("comment.added"),
            r#"{}"#,
        );
        entry.actor_id = Some("a1".to_string());
        let (items, _) = walk_log(&[entry], "5", None, 20, &HashMap::new());
        assert_eq!(
            render(&items[0], &actors(&[("a1", "claude")])),
            "2026-12-21T10:04:00Z  claude  task(5): comment"
        );
        assert_eq!(
            render(&items[0], &HashMap::new()),
            "2026-12-21T10:04:00Z  -  task(5): comment"
        );
    }
}
