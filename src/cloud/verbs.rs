//! `yman claim`, `start`, `done`, `cancel`, `reopen`, `move` and `prio` in
//! cloud mode (cloud §6.2-6.3, api §8.3-8.4): one request per call, the verb's
//! address or `/api/tasks/update` for one id, one `/api/tasks/bulk` with
//! `atomic: false` for several, and git mode's change lines. `claim` takes one
//! id and no `-a`: the server gives the task to the token's actor, or refuses
//! it as taken.
//!
//! Every pure refusal git mode makes without project config runs before a
//! client is built and before any request, for every id at once: an empty id
//! is `task  not found` and a blank `-m` is `empty comment`. The status names
//! a verb uses, the cancel status and the reopen check belong to the server,
//! so its messages print unchanged.

use crate::cli::{ClaimArgs, MoveArgs, PrioArgs, VerbArgs};
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::refusal::{self, Sent};
use crate::cloud::set;
use crate::cloud::wire;
use crate::errors::NotFound;
use crate::task::one_line;
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::collections::HashMap;

pub(super) fn verb(target: &Target, verb: &'static str, a: VerbArgs) -> Result<()> {
    let VerbArgs { ids, message } = a;
    let comment = checks(&ids, message)?;
    if let [id] = ids.as_slice() {
        single(target, id, Body::Verb(verb, wire::VerbBody { comment }))
    } else {
        bulk(target, &ids, verb, None, comment)
    }
}

pub(super) fn claim(target: &Target, a: ClaimArgs) -> Result<()> {
    let ClaimArgs {
        id,
        assignee,
        message,
    } = a;
    if assignee.is_some() {
        bail!(
            "claim takes no -a in cloud mode, the task goes to the token's actor; run: yman claim {}",
            id
        );
    }
    let comment = checks(std::slice::from_ref(&id), message)?;
    let client = Client::new(target)?;
    let answer: wire::Claimed = client.send_about(
        "/tasks/claim",
        &id,
        &wire::OnTask {
            task: &id,
            project: &target.project,
            body: wire::VerbBody { comment },
        },
    )?;
    // `changes` holds the new assignee's uuid and the answer its handle.
    // Without a usable handle the uuid names itself: with no entry both sides
    // would read `-` and the line would be dropped.
    let mut actors = HashMap::new();
    let changes = &answer.patched.changes;
    if let Some(uuid) = changes
        .get("assignee_id")
        .and_then(|pair| pair.get(1))
        .and_then(Value::as_str)
    {
        let name = answer
            .assignee
            .as_str()
            .map(one_line)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| uuid.to_string());
        actors.insert(uuid.to_string(), name);
    }
    set::print_patched(target, &id, &answer.patched, &actors);
    Ok(())
}

pub(super) fn run_move(target: &Target, a: MoveArgs) -> Result<()> {
    let MoveArgs {
        ids,
        status,
        message,
    } = a;
    let comment = checks(&ids, message)?;
    if let [id] = ids.as_slice() {
        let patch = wire::TaskPatch {
            status: Some(status),
            comment,
            ..Default::default()
        };
        single(target, id, Body::Patch(&patch))
    } else {
        let fields = wire::BulkSet {
            status: Some(status),
            priority: None,
        };
        bulk(target, &ids, "set", Some(fields), comment)
    }
}

pub(super) fn run_prio(target: &Target, a: PrioArgs) -> Result<()> {
    let PrioArgs {
        ids,
        priority,
        message,
    } = a;
    let comment = checks(&ids, message)?;
    if let [id] = ids.as_slice() {
        let patch = wire::TaskPatch {
            priority: Some(priority),
            comment,
            ..Default::default()
        };
        single(target, id, Body::Patch(&patch))
    } else {
        let fields = wire::BulkSet {
            status: None,
            priority: Some(priority),
        };
        bulk(target, &ids, "set", Some(fields), comment)
    }
}

/// The refusals every id of a call must pass before any request: an empty id
/// is git's `task  not found` (exit 4), a blank `-m` is `empty comment`, and
/// a comment is trimmed as in `set`.
fn checks(ids: &[String], message: Option<String>) -> Result<Option<String>> {
    for id in ids {
        if id.is_empty() {
            return Err(NotFound::new(format!("task {id} not found")).into());
        }
    }
    let Some(message) = message else {
        return Ok(None);
    };
    let text = message.trim();
    if text.is_empty() {
        bail!("empty comment");
    }
    Ok(Some(text.to_string()))
}

/// The failure a bulk answer stopped on, worded from its error object like a
/// refused request: a `tasks.task_not_found` stays exit 4, every other code
/// exits 1. The answer itself was a `200`, so the status only says "refused";
/// the server never puts a `5xx` there.
pub(super) fn failed_error(target: &Target, error: &Value) -> anyhow::Error {
    let sent = Sent {
        path: "/tasks/bulk",
        id: None,
    };
    refusal::error_for(&target.url, &target.project, &sent, 422, &error.to_string())
}

/// What one id sends: a verb with its optional comment, or the plain update
/// of `move`/`prio`.
enum Body<'a> {
    Verb(&'static str, wire::VerbBody),
    Patch(&'a wire::TaskPatch),
}

fn single(target: &Target, id: &str, body: Body<'_>) -> Result<()> {
    let client = Client::new(target)?;
    let project = &target.project;
    let answer: wire::Patched = match body {
        Body::Verb(verb, body) => client.send(
            &format!("/tasks/{verb}"),
            &wire::OnTask {
                task: id,
                project,
                body,
            },
        )?,
        Body::Patch(body) => client.send(
            "/tasks/update",
            &wire::OnTask {
                task: id,
                project,
                body,
            },
        )?,
    };
    set::print_patched(target, id, &answer, &HashMap::new());
    Ok(())
}

/// Several ids in one `POST /api/tasks/bulk` with `atomic: false`: one
/// `Idempotency-Key` per invocation, then the change lines of the applied ids
/// in request order, the notes, and the error of the id that stopped the run.
fn bulk(
    target: &Target,
    ids: &[String],
    op: &'static str,
    set_fields: Option<wire::BulkSet>,
    comment: Option<String>,
) -> Result<()> {
    let client = Client::new(target)?;
    let commented = comment.is_some();
    let body = wire::Bulk {
        tasks: ids.to_vec(),
        op,
        set: set_fields,
        comment,
        atomic: false,
    };
    let answer: wire::BulkDone = client.send(
        "/tasks/bulk",
        &wire::InProject {
            project: &target.project,
            body,
        },
    )?;
    let applied = answer.items.len();
    if applied != answer.changes.len()
        || applied > ids.len()
        || (answer.failed.is_none() && applied < ids.len())
        || (answer.failed.is_some() && applied == ids.len())
    {
        return Err(anyhow!(
            "unexpected answer from {}; the server may be newer than this yman",
            target.url
        ));
    }
    for (i, (task, changes)) in answer.items.into_iter().zip(answer.changes).enumerate() {
        let patched = wire::Patched {
            task,
            changes,
            commented,
            notes: Vec::new(),
        };
        set::print_patched(target, &ids[i], &patched, &HashMap::new());
    }
    wire::print_notes(&answer.notes);
    match answer.failed {
        Some(failed) => Err(failed_error(target, &failed.error)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{exit, exit_code_for};

    fn target() -> Target {
        Target {
            url: "https://t.example.test".to_string(),
            project: "LGT".to_string(),
            leftover: false,
        }
    }

    #[test]
    fn an_empty_id_is_not_found_before_any_request() {
        let ids = vec!["1".to_string(), String::new()];
        let err = checks(&ids, None).unwrap_err();
        assert_eq!(err.to_string(), "task  not found");
        assert_eq!(exit_code_for(&err), exit::NOT_FOUND);
    }

    #[test]
    fn a_blank_comment_is_refused_and_a_comment_is_trimmed() {
        let ids = vec!["1".to_string()];
        let err = checks(&ids, Some("  ".to_string())).unwrap_err();
        assert_eq!(err.to_string(), "empty comment");
        assert_eq!(exit_code_for(&err), exit::ERROR);
        assert_eq!(
            checks(&ids, Some(" x ".to_string())).unwrap(),
            Some("x".to_string())
        );
        assert_eq!(checks(&ids, None).unwrap(), None);
    }

    fn failed(error: &str) -> anyhow::Error {
        failed_error(&target(), &serde_json::from_str(error).unwrap())
    }

    #[test]
    fn failed_error_keeps_the_exit_code_of_a_bulk_failure() {
        let not_found = failed(
            r#"{"code":"tasks.task_not_found","params":{"ref":"99"},"errors":[],
                "detail":"task 99 not found","request_id":"r-1"}"#,
        );
        assert_eq!(not_found.to_string(), "task 99 not found");
        assert_eq!(exit_code_for(&not_found), exit::NOT_FOUND);

        let auth = failed(
            r#"{"code":"request.unauthenticated","params":{},"errors":[],
                "detail":"authentication required","request_id":"r-1"}"#,
        );
        assert_eq!(
            auth.to_string(),
            "not authenticated at https://t.example.test; set YMAN_TOKEN or run: yman login"
        );
        assert_eq!(exit_code_for(&auth), exit::ERROR);

        let closed = failed(
            r#"{"code":"tasks.not_closed",
                "params":{"status":"todo","closed":["done","cancelled"]},"errors":[],
                "detail":"not closed","request_id":"r-1"}"#,
        );
        assert_eq!(closed.to_string(), "task status todo is not closed");
        assert_eq!(exit_code_for(&closed), exit::ERROR);
    }
}
