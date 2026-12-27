//! `yman set` in cloud mode (cloud §6.2, api §8.3): one `/api/tasks/update` per
//! call, the change lines of git mode built from the answer's `changes`, and the
//! server's notes.
//!
//! Every pure refusal of git mode that needs no project config runs before a
//! client is built and before any request. Status names, the blocked status
//! `--waits-on` needs and whether a related id exists are the server's to
//! check.

use crate::cli::SetArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::commands;
use crate::errors::NotFound;
use crate::tags;
use crate::task::{self, TaskType};
use anyhow::{Result, bail};
use serde_json::Value;
use std::collections::HashMap;

pub(super) fn run(target: &Target, a: SetArgs) -> Result<()> {
    // An empty id names no folder either; git's `find` reports it through the
    // same line and exit 4, before anything is looked up.
    if a.id.is_empty() {
        return Err(NotFound::new(format!("task {} not found", a.id)).into());
    }
    let title = a.title.as_deref().map(task::clean_title).transpose()?;
    let assignee_given = a.assignee.is_some() || a.no_assignee;
    let assignee = match a.assignee {
        // `-a ""` and `-a -` clear the assignee, as `--no-assignee` does.
        Some(value) => Some(commands::assignee_arg(value)?),
        None => a.no_assignee.then_some(None),
    };
    let tags_add = tags::normalize_all(&a.tag)?;
    let tags_remove = tags::normalize_all(&a.untag)?;
    commands::check_links(&a.link)?;
    let links_add = commands::dedupe(a.link);
    let relate = commands::related_args(a.relate, Some(&a.id))?;
    let waits_on = commands::related_args(a.waits_on, Some(&a.id))?;
    let body_md = match (a.body, a.body_file) {
        (Some(body), _) => Some(body),
        (None, Some(src)) => Some(commands::read_text_source(&src)?),
        (None, None) => None,
    };
    let comment = match a.message {
        Some(message) => {
            let text = message.trim();
            if text.is_empty() {
                bail!("empty comment");
            }
            Some(text.to_string())
        }
        None => None,
    };
    let patch = wire::TaskPatch {
        title,
        body_md,
        status: a.status,
        priority: a.priority,
        kind: a.kind.map(|kind| TaskType::from(kind).as_str()),
        assignee,
        tags_add,
        tags_remove,
        links_add,
        links_remove: a.unlink,
        relate,
        unrelate: a.unrelate,
        waits_on,
        comment,
    };

    let client = Client::new(target)?;
    // Only a change of assignee names a uuid in `changes`, so only then is
    // the actor list read. It comes before the write: a read that failed after
    // an applied write would report an error for a change already made.
    let actors = if assignee_given {
        let list: wire::Items<wire::ActorRef> =
            client.read("/actors/list", &[("disabled", "true".to_string())])?;
        list.items
            .into_iter()
            .map(|actor| (actor.id, actor.handle))
            .collect()
    } else {
        HashMap::new()
    };
    let answer: wire::Patched = client.send(
        "/tasks/update",
        &wire::OnTask {
            task: &a.id,
            project: &target.project,
            body: patch,
        },
    )?;
    print_patched(target, &a.id, &answer, &actors);
    Ok(())
}

/// The change lines of git mode, in git's fixed order: the scalar fields,
/// then the assignee, the three list fields, the body and the comment. Every
/// other key of `changes` — `category`, `closed_at`, `blocked_by` — has no
/// git line and is ignored.
pub(super) fn change_lines(
    changes: &serde_json::Map<String, Value>,
    commented: bool,
    actors: &HashMap<String, String>,
) -> Vec<String> {
    walk(changes, commented, actors)
        .into_iter()
        .map(|(_, line)| line)
        .filter(|line| !line.is_empty())
        .collect()
}

/// The tokens of git mode's `set` subject, in the same fixed order as
/// [`change_lines`], so a cloud `log` subject and a git `set` commit cannot
/// drift. `comment` has no token.
pub(super) fn change_tokens(
    changes: &serde_json::Map<String, Value>,
    actors: &HashMap<String, String>,
) -> Vec<String> {
    walk(changes, false, actors)
        .into_iter()
        .map(|(token, _)| token)
        .filter(|token| !token.is_empty())
        .collect()
}

/// One walk over `changes` yielding each change's `set` subject token and
/// printed line, in git's fixed order: the scalar fields, the bare `title`,
/// the assignee, the three list fields (a `relations`-only change is the bare
/// `related` token), the body and the comment. An empty token or an empty
/// line marks what the other view does not print: `comment` appears only in
/// the line, `related` only in the token. Every other key of `changes` —
/// `category`, `closed_at`, `blocked_by` — has no git counterpart and is
/// ignored.
fn walk(
    changes: &serde_json::Map<String, Value>,
    commented: bool,
    actors: &HashMap<String, String>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for key in ["status", "type", "priority"] {
        if let Some((old, new)) = pair(changes, key) {
            let (old, new) = (scalar(old), scalar(new));
            out.push((
                format!("{key}={old}->{new}"),
                format!("{key} {old} -> {new}"),
            ));
        }
    }
    if let Some((old, new)) = pair(changes, "title") {
        out.push((
            "title".to_string(),
            format!("title {} -> {}", scalar(old), scalar(new)),
        ));
    }
    if changes.contains_key("assignee_id") || changes.contains_key("assignee_raw") {
        // An absent key counts as `null` on both sides, so a raw name that
        // changed without a uuid still reads.
        let old_id = value_string(changes, "assignee_id", 0);
        let old_raw = value_string(changes, "assignee_raw", 0);
        let new_id = value_string(changes, "assignee_id", 1);
        let new_raw = value_string(changes, "assignee_raw", 1);
        let old = wire::actor_name(&old_id, &old_raw, actors).unwrap_or_else(|| "-".to_string());
        let new = wire::actor_name(&new_id, &new_raw, actors).unwrap_or_else(|| "-".to_string());
        if old != new {
            out.push((
                format!("assignee={old}->{new}"),
                format!("assignee {old} -> {new}"),
            ));
        }
    }
    for key in ["tags", "links", "related"] {
        if let Some((old, new)) = pair(changes, key) {
            let old = strings(old);
            let new = strings(new);
            // Added in the new list's order, removed in the old one's, as
            // `apply_set` prints them.
            let mut parts: Vec<String> = new
                .iter()
                .filter(|v| !old.contains(*v))
                .map(|v| format!("+{v}"))
                .collect();
            parts.extend(
                old.iter()
                    .filter(|v| !new.contains(*v))
                    .map(|v| format!("-{v}")),
            );
            if !parts.is_empty() {
                out.push((
                    format!("{key}={}", parts.join(",")),
                    format!("{key} {}", parts.join(" ")),
                ));
            }
        }
    }
    // The server records typed relations as `{kind, to}` with uuid targets;
    // there is no local id to print, so the subject gets the bare token.
    if !changes.contains_key("related") && changes.contains_key("relations") {
        out.push(("related".to_string(), String::new()));
    }
    if changes.contains_key("body_md") {
        out.push(("body".to_string(), "body updated".to_string()));
    }
    if commented {
        out.push((String::new(), "commented".to_string()));
    }
    out
}

/// `print_changes` under the task's id, then the moved note and the notes on
/// stderr. The id is [`wire::Created::shown_id`], else the id as given: a task
/// the server moved to another project prints `<KEY>-<id>` and says so, and
/// one without a local id keeps the id it was asked for.
pub(super) fn print_patched(
    target: &Target,
    given: &str,
    answer: &wire::Patched,
    actors: &HashMap<String, String>,
) {
    let id = answer
        .task
        .shown_id(&target.project)
        .unwrap_or_else(|| given.to_string());
    commands::set::print_changes(
        &id,
        &change_lines(&answer.changes, answer.commented, actors),
    );
    if let Some(local_id) = answer.task.local_id.as_deref() {
        // An absent project key is the target project, so it never reads as a
        // move.
        let key = answer
            .task
            .project_key
            .as_deref()
            .unwrap_or(&target.project);
        if let Some(note) = wire::moved_note(given, &target.project, key, local_id) {
            eprintln!("{note}");
        }
    }
    wire::print_notes(&answer.notes);
}

/// The `[old, new]` of one changed key, when the entry has that shape.
fn pair<'a>(
    changes: &'a serde_json::Map<String, Value>,
    key: &str,
) -> Option<(&'a Value, &'a Value)> {
    let entry = changes.get(key)?.as_array()?;
    Some((entry.first()?, entry.get(1)?))
}

/// One side of a `changes` pair as a scalar: a string as is, `null` as `-`,
/// anything else by its JSON text.
fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "-".to_string(),
        other => other.to_string(),
    }
}

/// One side of a `changes` pair as a string, `None` for `null` or an absent
/// key.
fn value_string(
    changes: &serde_json::Map<String, Value>,
    key: &str,
    side: usize,
) -> Option<String> {
    changes
        .get(key)?
        .as_array()?
        .get(side)?
        .as_str()
        .map(str::to_string)
}

/// One side of a `changes` pair as a list of strings; an absent or non-array
/// side is empty.
fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(text: &str) -> serde_json::Map<String, Value> {
        match serde_json::from_str(text).unwrap() {
            Value::Object(map) => map,
            _ => panic!("not an object: {text}"),
        }
    }

    fn actors(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(id, name)| (id.to_string(), name.to_string()))
            .collect()
    }

    fn want(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn change_lines_follow_git_order_not_the_map_order() {
        // Alphabetical keys, plus the noise the server sends with no git line.
        let changes = map(
            r#"{"body_md":[null,null],"category":["open","open"],"closed_at":[null,null],
               "links":[[],["L"]],"priority":[2,1],"related":[[],["2"]],
               "status":["todo","doing"],"tags":[["old"],["ui"]],"title":["Old","New"],
               "type":["feature","bug"]}"#,
        );
        assert_eq!(
            change_lines(&changes, false, &HashMap::new()),
            want(&[
                "status todo -> doing",
                "type feature -> bug",
                "priority 2 -> 1",
                "title Old -> New",
                "tags +ui -old",
                "links +L",
                "related +2",
                "body updated",
            ])
        );
    }

    /// The same fixed order and spellings as the `set` commit subject: the
    /// title is bare, the assignee carries names, list fields `+added,-removed`
    /// with commas, and the comment has no token.
    #[test]
    fn change_tokens_follow_git_order() {
        let changes = map(
            r#"{"body_md":[null,null],"category":["open","open"],"closed_at":[null,null],
               "links":[[],["L"]],"priority":[2,1],"related":[[],["2"]],
               "status":["todo","doing"],"tags":[["old"],["ui"]],"title":["Old","New"],
               "type":["feature","bug"],
               "assignee_id":["a","b"],"assignee_raw":[null,null]}"#,
        );
        let names = actors(&[("a", "alice"), ("b", "carol")]);
        assert_eq!(
            change_tokens(&changes, &names),
            want(&[
                "status=todo->doing",
                "type=feature->bug",
                "priority=2->1",
                "title",
                "assignee=alice->carol",
                "tags=+ui,-old",
                "links=+L",
                "related=+2",
                "body",
            ])
        );
        assert!(change_tokens(&map("{}"), &HashMap::new()).is_empty());
    }

    /// A typed relation has uuid targets and no local id; the subject keeps
    /// the bare `related` token and `change_lines` prints nothing for it.
    #[test]
    fn a_relations_only_change_is_the_bare_related_token() {
        let changes = map(r#"{"relations":{"added":[{"kind":"relates","to":"u"}]}}"#);
        assert_eq!(change_tokens(&changes, &HashMap::new()), want(&["related"]));
        assert!(change_lines(&changes, false, &HashMap::new()).is_empty());
    }

    #[test]
    fn an_empty_change_set_is_only_the_comment() {
        let empty = map("{}");
        assert_eq!(
            change_lines(&empty, true, &HashMap::new()),
            want(&["commented"])
        );
        assert_eq!(change_lines(&empty, false, &HashMap::new()), want(&[]));
    }

    #[test]
    fn an_assignee_line_names_both_sides() {
        let names = actors(&[("a", "alice"), ("b", "carol")]);

        let cleared = map(r#"{"assignee_id":["a",null]}"#);
        assert_eq!(
            change_lines(&cleared, false, &names),
            want(&["assignee alice -> -"])
        );

        let set = map(r#"{"assignee_id":[null,"b"],"assignee_raw":["bob",null]}"#);
        assert_eq!(
            change_lines(&set, false, &names),
            want(&["assignee bob -> carol"])
        );
    }

    #[test]
    fn a_list_line_adds_in_new_order_and_removes_in_old_order() {
        let changes = map(r#"{"tags":[["a","b"],["b","c","d"]]}"#);
        assert_eq!(
            change_lines(&changes, false, &HashMap::new()),
            want(&["tags +c +d -a"])
        );
    }
}
