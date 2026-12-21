//! `yman show` in cloud mode (cloud §9.3, §6.1).
//!
//! One id is `GET /projects/<KEY>/tasks/<id>`; several are batches of at most
//! [`BATCH`] ids through `GET /projects/<KEY>/tasks?ids=...`, in the order
//! given and with the first missing id ending the run after the tasks before
//! it. The details carry actor uuids, not handles, so one
//! `GET /actors?disabled=true` names them when a detail holds any; the text
//! and `--json` output then go through the git printers unchanged. Two
//! spellings of one task print once, as in git mode.

use crate::cli::ShowArgs;
use crate::cloud::Target;
use crate::cloud::client::{self, Client};
use crate::cloud::wire;
use crate::commands::ls;
use crate::commands::show::{AttachmentView, View, json_object, print_text};
use crate::discussion::Chunk;
use crate::errors::NotFound;
use crate::task::format_ts;
use anyhow::Result;
use std::collections::HashMap;

/// The most ids one `ids` request carries (api §8.5).
const BATCH: usize = 100;

pub fn run(target: &Target, a: ShowArgs) -> Result<()> {
    // Several ids print as an array in `--json`; a repeated id counts once.
    let mut distinct: Vec<String> = Vec::new();
    for id in &a.ids {
        if !distinct.contains(id) {
            distinct.push(id.clone());
        }
    }
    let many = distinct.len() > 1;

    let client = Client::new(target)?;
    let comments = a.comments.map(|n| ("comments_last", n.to_string()));
    let mut found: Vec<(String, wire::Detail)> = Vec::new();
    let mut failure: Option<String> = None;
    if many {
        let (chunks, pending) = batches(&distinct);
        for chunk in chunks {
            let mut query: Vec<(&str, String)> = vec![("ids", chunk.join(","))];
            if let Some((key, value)) = &comments {
                query.push((key, value.clone()));
            }
            let answer: wire::Details = client.get(&client.project("/tasks"), &query)?;
            if let Some(missing) = take(chunk, answer, &mut found, &target.project) {
                failure = Some(missing);
                break;
            }
        }
        if failure.is_none() {
            failure = pending;
        }
    } else {
        let id = &distinct[0];
        // An empty id is a `400` on the server (api §8); git mode reports it
        // not found without a lookup.
        if id.is_empty() {
            failure = Some(id.clone());
        } else {
            let mut query: Vec<(&str, String)> = Vec::new();
            if let Some((key, value)) = &comments {
                query.push((key, value.clone()));
            }
            let path = client.project(&format!("/tasks/{}", client::encode(id)));
            found.push((id.clone(), client.get_task(id, &path, &query)?));
        }
    }

    let actors = if names_an_actor(&found) {
        let list: Vec<wire::ActorRef> =
            client.get("/actors", &[("disabled", "true".to_string())])?;
        list.into_iter()
            .map(|actor| (actor.id, actor.handle))
            .collect()
    } else {
        HashMap::new()
    };

    for (given, detail) in &found {
        if let Some(note) = wire::moved_note(
            given,
            &target.project,
            &detail.project_key,
            &detail.local_id,
        ) {
            eprintln!("{note}");
        }
    }

    let mut objects: Vec<String> = Vec::new();
    for (n, (_, detail)) in found.into_iter().enumerate() {
        let view = view(detail, &target.project, &target.url, &actors, a.comments);
        if a.json {
            objects.push(json_object(&view));
        } else {
            if n > 0 {
                println!();
            }
            print_text(&view);
        }
    }
    if a.json && !objects.is_empty() {
        if many {
            println!("[{}]", objects.join(","));
        } else {
            println!("{}", objects[0]);
        }
    }

    failure.map_or(Ok(()), |id| {
        Err(NotFound::new(format!("task {id} not found")).into())
    })
}

/// Whether a detail names an actor by uuid, so one `/actors` request is
/// needed: the assignee, a comment's author or an attachment's `by`.
fn names_an_actor(found: &[(String, wire::Detail)]) -> bool {
    found.iter().any(|(_, d)| {
        d.assignee_id.is_some()
            || d.comments.iter().any(|c| c.author_id.is_some())
            || d.attachments.iter().any(|at| at.added_by.is_some())
    })
}

/// The distinct ids cut for the `ids` request: chunks of [`BATCH`], and the
/// id that ends the list because the server would not take it as sent: a
/// comma (it splits on one) or an empty id (api §8 makes it a `400`).
fn batches(ids: &[String]) -> (Vec<&[String]>, Option<String>) {
    let cut = ids
        .iter()
        .position(|id| id.is_empty() || id.contains(','))
        .unwrap_or(ids.len());
    let (head, pending) = ids.split_at(cut);
    (head.chunks(BATCH).collect(), pending.first().cloned())
}

/// One answer walked against the ids that were sent: an id the server reports
/// missing stops the walk and is returned. Otherwise the next detail pairs
/// with that id when the id names it; an id the server collapsed into an
/// already kept detail is skipped; anything else takes the next detail, a
/// former id the detail cannot show. A detail already kept for another
/// spelling of the same task is skipped. A short task list does not end the
/// walk: the server may pair several spellings with one task, so the ids after
/// it can still be missing.
fn take(
    given: &[String],
    answer: wire::Details,
    out: &mut Vec<(String, wire::Detail)>,
    project: &str,
) -> Option<String> {
    let mut tasks = answer.tasks.into_iter().peekable();
    let mut missing = answer.missing.into_iter().peekable();
    for id in given {
        if missing.peek() == Some(id) {
            missing.next();
            return Some(id.clone());
        }
        if tasks.peek().is_some_and(|d| names(id, project, d)) {
            let detail = tasks.next().unwrap();
            if !kept(out, &detail) {
                out.push((id.clone(), detail));
            }
            continue;
        }
        if out.iter().any(|(_, detail)| names(id, project, detail)) {
            continue;
        }
        let Some(detail) = tasks.next() else {
            continue;
        };
        if !kept(out, &detail) {
            out.push((id.clone(), detail));
        }
    }
    // A reported missing id is never dropped, even when the walk ran out of
    // ids or tasks to pair it with.
    missing.next()
}

/// Whether `id` names this detail: its bare local id in `project`, or its
/// `<KEY>-<local id>` spelling.
fn names(id: &str, project: &str, d: &wire::Detail) -> bool {
    (d.project_key == project && id == d.local_id)
        || id == format!("{}-{}", d.project_key, d.local_id)
}

/// Whether this task is already paired, whichever spelling brought it in.
fn kept(out: &[(String, wire::Detail)], d: &wire::Detail) -> bool {
    out.iter()
        .any(|(_, k)| k.project_key == d.project_key && k.local_id == d.local_id)
}

/// The name of an actor: the handle of the uuid, else the raw name the server
/// kept, else `None`.
fn actor_name(
    id: &Option<String>,
    raw: &Option<String>,
    actors: &HashMap<String, String>,
) -> Option<String> {
    id.as_ref()
        .and_then(|id| actors.get(id).cloned())
        .or_else(|| raw.clone())
}

/// One detail as the git printer takes it. `decisions` is always 0 (the
/// server stores none) and `missing` is always false (there are no files);
/// `trimmed` follows the server's `-n` cut, and `discussion_total` is
/// `comment_total`. The cloud keys come from the detail, and `url` from the
/// detail's own project key, as in [`wire::Row::view`].
fn view(
    d: wire::Detail,
    project: &str,
    base: &str,
    actors: &HashMap<String, String>,
    comments: Option<usize>,
) -> View {
    let url = wire::task_url(base, &format!("{}-{}", d.project_key, d.local_id));
    let dir = d.dir.unwrap_or_default();
    let assignee = actor_name(&d.assignee_id, &d.assignee_raw, actors);
    let attachments = d
        .attachments
        .into_iter()
        .map(|at| AttachmentView {
            name: at.name,
            added: at.added_at,
            by: actor_name(&at.added_by, &at.added_by_raw, actors)
                .unwrap_or_else(|| "-".to_string()),
            missing: false,
        })
        .collect();
    let discussion = d
        .comments
        .into_iter()
        .map(|c| Chunk::Comment {
            ts: format_ts(&c.created_at),
            author: actor_name(&c.author_id, &c.author_raw, actors)
                .unwrap_or_else(|| "-".to_string()),
            text: c.body_md,
        })
        .collect();
    View {
        row: ls::Row {
            id: wire::display_id(project, &d.project_key, &d.local_id),
            priority: d.priority,
            status: d.status,
            title: d.title,
            task_type: d.task_type,
            tags: d.tags,
            assignee,
            links: d.links,
            related: d.related,
            created: d.created_at,
            updated: d.updated_at,
            closed_at: d.closed_at,
            attachments: d.attachment_count,
            comments: None,
            body: d.body_md,
            dir: dir.clone(),
            due: d.due,
            estimate_minutes: d.estimate_minutes,
            url: Some(url),
        },
        folder: dir,
        related_by: d.related_by,
        decisions: 0,
        attachments,
        discussion,
        discussion_total: d.comment_total,
        trimmed: comments.is_some_and(|n| n < d.comment_total),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    /// One detail, with the fields a test varies as JSON fragments: the
    /// `assignee_id` uuid (`null` or `"<uuid>"`), the `assignee_raw` name
    /// (`null` or a string), the `comments` array and `comment_total`.
    fn detail(
        local_id: &str,
        assignee_id: &str,
        assignee_raw: &str,
        comments: &str,
        comment_total: usize,
    ) -> wire::Detail {
        let text = format!(
            r#"{{"local_id":"{local_id}","project_key":"LGT","title":"t",
                "status":"todo","priority":2,"type":"bug",
                "assignee_id":{assignee_id},"assignee_raw":{assignee_raw},
                "tags":[],"links":[],"related":[],"related_by":[],
                "created_at":"2026-11-23T20:23:33Z",
                "updated_at":"2026-11-23T20:23:33Z","closed_at":null,
                "attachment_count":0,"dir":"2.{local_id}.t","body_md":"",
                "comments":{comments},"comment_total":{comment_total},
                "attachments":[]}}"#
        );
        serde_json::from_str(&text).unwrap()
    }

    fn plain(local_id: &str) -> wire::Detail {
        detail(local_id, "null", "null", "[]", 0)
    }

    #[test]
    fn batches_cut_at_a_comma_and_at_a_hundred() {
        let many: Vec<String> = (1..=101).map(|n| n.to_string()).collect();
        let (chunks, pending) = batches(&many);
        assert_eq!(chunks.iter().map(|c| c.len()).collect::<Vec<_>>(), [100, 1]);
        assert_eq!(pending, None);

        let one = ids(&["1"]);
        let mixed = ids(&["1", "a,b", "2"]);
        let (chunks, pending) = batches(&mixed);
        assert_eq!(chunks, [&one[..]]);
        assert_eq!(pending, Some("a,b".to_string()));

        let blank = ids(&["1", "", "2"]);
        let (chunks, pending) = batches(&blank);
        assert_eq!(chunks, [&one[..]]);
        assert_eq!(pending, Some(String::new()));
    }

    #[test]
    fn take_stops_at_the_first_missing_id() {
        let answer = wire::Details {
            tasks: vec![plain("14"), plain("9"), plain("21")],
            missing: ids(&["20"]),
        };
        let mut out = Vec::new();
        let failure = take(&ids(&["14", "9", "20", "21"]), answer, &mut out, "LGT");
        assert_eq!(failure, Some("20".to_string()));
        let kept: Vec<&str> = out.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(kept, ["14", "9"]);
    }

    #[test]
    fn take_keeps_a_missing_id_when_the_tasks_run_out() {
        let answer = wire::Details {
            tasks: vec![plain("14")],
            missing: ids(&["20"]),
        };
        let mut out = Vec::new();
        let failure = take(&ids(&["14", "LGT-14", "20"]), answer, &mut out, "LGT");
        assert_eq!(failure, Some("20".to_string()));
        let kept: Vec<&str> = out.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(kept, ["14"]);
    }

    #[test]
    fn one_task_under_two_spellings_prints_once() {
        let answer = wire::Details {
            tasks: vec![plain("14"), plain("14")],
            missing: Vec::new(),
        };
        let mut out = Vec::new();
        assert_eq!(take(&ids(&["14", "old-14"]), answer, &mut out, "LGT"), None);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn take_pairs_by_id_when_the_server_collapses_a_spelling() {
        let mut ops = plain("4");
        ops.project_key = "OPS".to_string();
        let answer = wire::Details {
            tasks: vec![plain("14"), ops],
            missing: Vec::new(),
        };
        let mut out = Vec::new();
        assert_eq!(
            take(&ids(&["LGT-14", "14", "9"]), answer, &mut out, "LGT"),
            None
        );
        let kept: Vec<(String, String)> = out
            .iter()
            .map(|(id, d)| (id.clone(), d.local_id.clone()))
            .collect();
        assert_eq!(
            kept,
            [
                ("LGT-14".to_string(), "14".to_string()),
                ("9".to_string(), "4".to_string())
            ]
        );
    }

    #[test]
    fn trimmed_follows_the_server_cut_not_the_sent_list() {
        let comments = r#"[{"author_id":null,"author_raw":null,"body_md":"c","created_at":"2026-11-24T10:00:00Z"}]"#;
        let view = view(
            detail("14", "null", "null", comments, 3),
            "LGT",
            "https://t.example.test",
            &HashMap::new(),
            Some(1),
        );
        assert_eq!(view.discussion.len(), 1);
        assert_eq!(view.discussion_total, 3);
        assert!(view.trimmed);
        match &view.discussion[0] {
            Chunk::Comment { author, .. } => assert_eq!(author, "-"),
            Chunk::Raw(_) => panic!("expected a comment"),
        }
    }

    #[test]
    fn an_unknown_assignee_uuid_falls_back_to_the_raw_name() {
        let view = view(
            detail("14", r#""gone""#, r#""old-name""#, "[]", 0),
            "LGT",
            "https://t.example.test",
            &HashMap::new(),
            None,
        );
        assert_eq!(view.row.assignee.as_deref(), Some("old-name"));
    }
}
