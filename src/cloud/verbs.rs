//! `yman start`, `done`, `cancel`, `reopen`, `move` and `prio` in cloud mode
//! (cloud §6.2-6.3, api §8.3-8.4): one request per call, a verb `POST` or a
//! plain `PATCH` for one id, one `POST /tasks/bulk` with `atomic: false` for
//! several, and git mode's change lines.
//!
//! Every pure refusal git mode makes without project config runs before a
//! client is built and before any request, for every id at once: an empty id
//! is `task  not found` and a blank `-m` is `empty comment`. The status names
//! a verb uses, the cancel status and the reopen check belong to the server,
//! so its messages print unchanged.

use crate::cli::{MoveArgs, PrioArgs, VerbArgs};
use crate::cloud::Target;
use crate::cloud::client::{self, Client};
use crate::cloud::set;
use crate::cloud::wire;
use crate::errors::NotFound;
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::collections::HashMap;
use ureq::http::Method;

pub(super) fn verb(target: &Target, verb: &'static str, a: VerbArgs) -> Result<()> {
    let comment = checks(&a.ids, a.message)?;
    if let [id] = a.ids.as_slice() {
        single(target, id, Body::Verb(verb, wire::VerbBody { comment }))
    } else {
        bulk(target, &a.ids, verb, None, comment)
    }
}

pub(super) fn run_move(target: &Target, a: MoveArgs) -> Result<()> {
    let comment = checks(&a.ids, a.message)?;
    if let [id] = a.ids.as_slice() {
        let patch = wire::TaskPatch {
            status: Some(a.status),
            comment,
            ..Default::default()
        };
        single(target, id, Body::Patch(&patch))
    } else {
        let fields = wire::BulkSet {
            status: Some(a.status),
            priority: None,
        };
        bulk(target, &a.ids, "set", Some(fields), comment)
    }
}

pub(super) fn run_prio(target: &Target, a: PrioArgs) -> Result<()> {
    let comment = checks(&a.ids, a.message)?;
    if let [id] = a.ids.as_slice() {
        let patch = wire::TaskPatch {
            priority: Some(a.priority),
            comment,
            ..Default::default()
        };
        single(target, id, Body::Patch(&patch))
    } else {
        let fields = wire::BulkSet {
            status: None,
            priority: Some(a.priority),
        };
        bulk(target, &a.ids, "set", Some(fields), comment)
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

/// The failure a bulk answer stopped on, through the one §7 mapping: a
/// `task_not_found` stays exit 4, `unauthenticated` reads as a missing token,
/// every other code prints the server's message with exit 1.
pub(super) fn failed_error(target: &Target, error: &Value) -> anyhow::Error {
    let status = if error.get("code").and_then(Value::as_str) == Some("unauthenticated") {
        401
    } else {
        422
    };
    client::error_for(
        &target.url,
        &target.project,
        None,
        status,
        &format!("{{\"error\":{error}}}"),
    )
}

/// What one id sends: a verb `POST` with its optional comment, or the plain
/// `PATCH` of `move`/`prio`.
enum Body<'a> {
    Verb(&'static str, wire::VerbBody),
    Patch(&'a wire::TaskPatch),
}

fn single(target: &Target, id: &str, body: Body<'_>) -> Result<()> {
    let client = Client::new(target)?;
    let path = client.project(&format!("/tasks/{}", client::encode(id)));
    let answer: wire::Patched = match body {
        Body::Verb(verb, body) => client.send(Method::POST, &format!("{path}/{verb}"), &body)?,
        Body::Patch(patch) => client.send(Method::PATCH, &path, patch)?,
    };
    set::print_patched(target, id, &answer, &HashMap::new());
    Ok(())
}

/// Several ids in one `POST /tasks/bulk` with `atomic: false`: one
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
    let answer: wire::BulkDone =
        client.send(Method::POST, &client.project("/tasks/bulk"), &body)?;
    let applied = answer.tasks.len();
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
    for (i, (task, changes)) in answer.tasks.into_iter().zip(answer.changes).enumerate() {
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
            r#"{"code":"task_not_found","message":"task 99 not found",
                "details":{"ref":"99","task":"99"}}"#,
        );
        assert_eq!(not_found.to_string(), "task 99 not found");
        assert_eq!(exit_code_for(&not_found), exit::NOT_FOUND);

        let auth = failed(
            r#"{"code":"unauthenticated","message":"authentication required","details":{}}"#,
        );
        assert_eq!(
            auth.to_string(),
            "not authenticated at https://t.example.test; set YMAN_TOKEN or run: yman login"
        );
        assert_eq!(exit_code_for(&auth), exit::ERROR);

        let closed = failed(
            r#"{"code":"not_closed","message":"task status todo is not closed",
                "details":{"status":"todo","closed":["done","cancelled"]}}"#,
        );
        assert_eq!(closed.to_string(), "task status todo is not closed");
        assert_eq!(exit_code_for(&closed), exit::ERROR);
    }
}
