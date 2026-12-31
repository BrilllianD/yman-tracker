//! The words for a refusal of an `/api` request. The codes are in the server's
//! `docs/api.md` section 3, the sentences in its `docs/yman-cloud.md` section 7.
//!
//! The server sends a code with its parameters and no sentence for the user;
//! [`error_for`] builds the sentence. Every text the server does send is
//! folded into one line before it is printed.

use crate::cloud::client::{BodyConflict, unexpected};
use crate::errors::{NotFound, Taken, Unreachable};
use crate::task::one_line;
use anyhow::anyhow;
use serde_json::Value;

/// The request a refusal answers. `path` is without `/api`; `id` is set only
/// when "task not found" is about the id of the command. `tasks.taken` needs it
/// too, as its parameters do not name the task: without it that refusal becomes
/// the general one, exit 1.
pub(super) struct Sent<'a> {
    pub(super) path: &'a str,
    pub(super) id: Option<&'a str>,
}

/// The mapping from a non-`2xx` answer of `/api` to an error. `url` is the
/// configured base URL, `project` the target key.
pub(super) fn error_for(
    url: &str,
    project: &str,
    sent: &Sent<'_>,
    status: u16,
    body: &str,
) -> anyhow::Error {
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    let Some(code) = body["code"].as_str() else {
        return without_code(url, status);
    };
    let request_id = text(&body["request_id"]).filter(|id| !id.is_empty());
    if status >= 500 {
        return failed(url, status, request_id.as_deref());
    }
    sentence(url, project, sent, status, code, &body)
        .unwrap_or_else(|| refused(url, code, &body["detail"], request_id.as_deref()))
}

/// An answer that is not the error object of `/api`: from a proxy or from
/// something else.
fn without_code(url: &str, status: u16) -> anyhow::Error {
    match status {
        500.. => failed(url, status, None),
        401 => not_authenticated(url),
        413 => anyhow!("{url} refused the request as too large (413)"),
        _ => unexpected(url),
    }
}

fn not_authenticated(url: &str) -> anyhow::Error {
    anyhow!("not authenticated at {url}; set YMAN_TOKEN or run: yman login")
}

fn failed(url: &str, status: u16, request_id: Option<&str>) -> anyhow::Error {
    let tail = request_id
        .map(|id| format!("\n  request_id: {id}"))
        .unwrap_or_default();
    Unreachable::new(format!("{url} failed ({status}){tail}")).into()
}

/// The general text, for a code `yman` has no sentence for.
fn refused(url: &str, code: &str, detail: &Value, request_id: Option<&str>) -> anyhow::Error {
    let mut parts = Vec::new();
    parts.extend(text(detail).filter(|detail| !detail.is_empty()));
    parts.extend(request_id.map(|id| format!("(request_id: {id})")));
    let tail = if parts.is_empty() {
        String::new()
    } else {
        format!("\n  {}", parts.join(" "))
    };
    let code = one_line(code);
    anyhow!("{url} refused the request ({code}){tail}")
}

/// The sentence of `docs/yman-cloud.md` section 7 for `code`; `None` when the code has none,
/// or a parameter its sentence needs is absent or of another type.
fn sentence(
    url: &str,
    project: &str,
    sent: &Sent<'_>,
    status: u16,
    code: &str,
    body: &Value,
) -> Option<anyhow::Error> {
    let params = &body["params"];
    let param = |name: &str| text(&params[name]);
    let number = |name: &str| params[name].as_u64();
    Some(match code {
        "request.unauthenticated" => not_authenticated(url),
        "request.forbidden" => match param("reason")?.as_str() {
            "token_projects" => anyhow!("this token has no access to project {project}"),
            "level" => anyhow!(
                "you have {} access to project {project}; this needs {}",
                param("level")?,
                param("required")?
            ),
            reason => anyhow!("forbidden: {reason}"),
        },
        "projects.conversion_not_found" => {
            anyhow!("project {project} was not converted from git; nothing to retire")
        }
        "request.csrf_failed" => anyhow!("CSRF check failed"),
        "request.payload_too_large" => {
            anyhow!("payload too large, at most {} bytes", number("max_bytes")?)
        }
        "request.rate_limited" => anyhow!(
            "too many requests to {url}; retry in {} s",
            number("retry_after_secs")?
        ),
        "request.validation_failed" => {
            let lines = field_reasons(sent.path, &body["errors"])?;
            anyhow!("{lines}")
        }
        "request.idempotency_mismatch" => {
            anyhow!("the idempotency key was used for a different request")
        }
        "request.client_outdated" => anyhow!(
            "yman {} is too old for {url} (needs {} or newer)",
            env!("CARGO_PKG_VERSION"),
            param("minimum")?
        ),
        "auth.invalid_credentials" => {
            anyhow!("wrong e-mail or password, or the link is not valid")
        }
        "auth.mail_not_configured" => anyhow!("mail is not configured"),
        "tasks.task_not_found" => {
            let id = match sent.id {
                Some(id) => id.to_string(),
                None => param("ref")?,
            };
            NotFound::new(format!("task {id} not found")).into()
        }
        "tasks.invalid_status" => {
            let allowed: Option<Vec<String>> =
                params["allowed"].as_array()?.iter().map(text).collect();
            anyhow!(
                "unknown status \"{}\"; allowed: {}",
                param("status")?,
                allowed?.join(", ")
            )
        }
        "tasks.sections_invalid" => anyhow!("sections refused: {}", param("reason")?),
        "tasks.relation_invalid" => anyhow!("relation refused: {}", param("reason")?),
        "tasks.body_conflict" => BodyConflict("the body changed after base_rev".to_string()).into(),
        "tasks.range_not_satisfiable" => anyhow!(
            "range not satisfiable, the file has {} bytes",
            number("size")?
        ),
        "tasks.no_cancel_status" => anyhow!("the project has no cancel status"),
        "tasks.no_blocked_status" => anyhow!("the project has no blocked status"),
        "tasks.not_closed" => anyhow!("task status {} is not closed", param("status")?),
        // The sentence of git mode's `claim`, byte for byte.
        "tasks.taken" => {
            let owner = match &params["assignee"] {
                Value::Null => "unassigned".to_string(),
                who => format!("assigned to {}", text(who)?),
            };
            Taken::new(format!(
                "task {} is taken: {}, {owner}",
                sent.id?,
                param("status")?
            ))
            .into()
        }
        "projects.project_not_found" => {
            anyhow!("no project {project} at {url}; check .yman.toml")
        }
        "projects.project_archived" => anyhow!("project {project} is archived"),
        "projects.status_in_use" => anyhow!(
            "status {} is used by {} tasks",
            param("status")?,
            number("tasks")?
        ),
        "projects.unsupported_in_git_project" => {
            anyhow!("{} is not supported in a git project", param("field")?)
        }
        "projects.git_project" => {
            anyhow!("project {project} is mirrored from git; use git mode in its repository")
        }
        "actors.last_admin" => anyhow!("the change would leave no enabled admin"),
        "repositories.read_only" => anyhow!("repository is read-only"),
        // Two families of codes share a sentence.
        _ => match (param("kind"), param("id")) {
            (Some(kind), Some(id)) if code.ends_with("_not_found") => {
                anyhow!("{kind} {id} not found")
            }
            _ if status == 409 => {
                anyhow!("{} conflicts with an existing value", param("field")?)
            }
            _ => return None,
        },
    })
}

/// A string of the server, folded into one line.
fn text(value: &Value) -> Option<String> {
    value.as_str().map(one_line)
}

/// One `field: reason` line per entry of `errors`. `None` when there is no
/// entry or one of them lacks a part. A comment that is too long has its own
/// sentence: its field is `comment`, or `body_md` when `path` adds a comment.
/// A `decide` value that is too long is named by its flag.
fn field_reasons(path: &str, errors: &Value) -> Option<String> {
    let lines: Option<Vec<String>> = errors
        .as_array()?
        .iter()
        .map(|entry| {
            let field = text(&entry["field"])?;
            let reason = text(&entry["code"])?;
            let comment = field.rsplit('.').next() == Some("comment")
                || (field == "body_md" && path == "/tasks/comments/create");
            let flag = (path == "/tasks/decisions/create")
                .then_some(field.as_str())
                .and_then(|field| match field {
                    "decision" => Some(("message", 8000)),
                    "why" => Some(("why", 8000)),
                    "evidence" => Some(("evidence", 8000)),
                    "phase" => Some(("phase", 200)),
                    _ => None,
                });
            Some(if comment && reason == "too_long" {
                "comment is longer than 256 KB".to_string()
            } else if let (Some((flag, limit)), "too_long") = (flag, reason.as_str()) {
                format!("--{flag} is longer than {limit} characters")
            } else {
                format!("{field}: {reason}")
            })
        })
        .collect();
    lines
        .filter(|lines| !lines.is_empty())
        .map(|lines| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{exit, exit_code_for};

    const URL: &str = "https://t.example.test";

    fn object(code: &str, params: &str) -> String {
        format!(
            r#"{{"code":"{code}","params":{params},"errors":[],"detail":"why","request_id":"r-1"}}"#
        )
    }

    fn fields(errors: &str) -> String {
        format!(
            r#"{{"code":"request.validation_failed","params":{{}},"errors":{errors},"detail":"why","request_id":"r-1"}}"#
        )
    }

    fn sent(id: Option<&str>) -> Sent<'_> {
        Sent { path: "/x", id }
    }

    fn general(code: &str) -> String {
        format!("{URL} refused the request ({code})\n  why (request_id: r-1)")
    }

    /// `(status, body, sent_id, message, exit)`: every row of
    /// `docs/yman-cloud.md` section 7 and every answer that is not the error
    /// object.
    #[test]
    fn error_for_maps_the_contract() {
        let html = "<html><body>Internal Server Error</body></html>";
        let auth = format!("not authenticated at {URL}; set YMAN_TOKEN or run: yman login");
        let v = env!("CARGO_PKG_VERSION");
        let unexpected_answer =
            format!("unexpected answer from {URL}; the server may be newer than this yman");
        let too_large = format!("{URL} refused the request as too large (413)");

        // Rows whose body is the error object with these params; the
        // request has no sent id and the command fails with exit 1.
        let plain: Vec<(u16, &str, &str, String)> = vec![
            (401, "request.unauthenticated", "{}", auth.clone()),
            (
                403,
                "request.forbidden",
                r#"{"reason":"token_projects"}"#,
                "this token has no access to project LGT".into(),
            ),
            (
                403,
                "request.forbidden",
                r#"{"reason":"level","level":"read","required":"write"}"#,
                "you have read access to project LGT; this needs write".into(),
            ),
            (
                403,
                "request.forbidden",
                r#"{"reason":"role"}"#,
                "forbidden: role".into(),
            ),
            (403, "request.csrf_failed", "{}", "CSRF check failed".into()),
            (
                413,
                "request.payload_too_large",
                r#"{"max_bytes":4096}"#,
                "payload too large, at most 4096 bytes".into(),
            ),
            (
                429,
                "request.rate_limited",
                r#"{"retry_after_secs":30}"#,
                format!("too many requests to {URL}; retry in 30 s"),
            ),
            (
                409,
                "request.idempotency_mismatch",
                "{}",
                "the idempotency key was used for a different request".into(),
            ),
            (
                426,
                "request.client_outdated",
                r#"{"minimum":"0.13.0"}"#,
                format!("yman {v} is too old for {URL} (needs 0.13.0 or newer)"),
            ),
            (
                404,
                "request.route_not_found",
                r#"{"kind":"route","id":"/api/inbox/list"}"#,
                "route /api/inbox/list not found".into(),
            ),
            (
                404,
                "tasks.comment_not_found",
                r#"{"kind":"comment","id":"c1"}"#,
                "comment c1 not found".into(),
            ),
            (
                409,
                "request.id_taken",
                r#"{"field":"id"}"#,
                "id conflicts with an existing value".into(),
            ),
            (
                409,
                "projects.key_taken",
                r#"{"field":"key"}"#,
                "key conflicts with an existing value".into(),
            ),
            (
                401,
                "auth.invalid_credentials",
                "{}",
                "wrong e-mail or password, or the link is not valid".into(),
            ),
            (
                409,
                "auth.mail_not_configured",
                "{}",
                "mail is not configured".into(),
            ),
            (
                422,
                "tasks.invalid_status",
                r#"{"status":"nowhere","allowed":["todo","doing"]}"#,
                r#"unknown status "nowhere"; allowed: todo, doing"#.into(),
            ),
            (
                422,
                "tasks.sections_invalid",
                r#"{"reason":"no_heading","line":1}"#,
                "sections refused: no_heading".into(),
            ),
            (
                422,
                "tasks.relation_invalid",
                r#"{"reason":"cycle","kind":"parent","to":"LGT-1"}"#,
                "relation refused: cycle".into(),
            ),
            (
                416,
                "tasks.range_not_satisfiable",
                r#"{"size":7}"#,
                "range not satisfiable, the file has 7 bytes".into(),
            ),
            (
                409,
                "tasks.no_cancel_status",
                "{}",
                "the project has no cancel status".into(),
            ),
            (
                409,
                "tasks.no_blocked_status",
                "{}",
                "the project has no blocked status".into(),
            ),
            (
                409,
                "tasks.not_closed",
                r#"{"status":"todo","closed":["done"]}"#,
                "task status todo is not closed".into(),
            ),
            (
                404,
                "projects.project_not_found",
                r#"{"key":"LGT"}"#,
                format!("no project LGT at {URL}; check .yman.toml"),
            ),
            (
                409,
                "projects.project_archived",
                r#"{"key":"LGT"}"#,
                "project LGT is archived".into(),
            ),
            (
                409,
                "projects.status_in_use",
                r#"{"status":"blocked","tasks":3}"#,
                "status blocked is used by 3 tasks".into(),
            ),
            (
                409,
                "projects.unsupported_in_git_project",
                r#"{"field":"priority","capability":"x"}"#,
                "priority is not supported in a git project".into(),
            ),
            (
                409,
                "projects.git_project",
                r#"{"key":"LGT","git_url":"g"}"#,
                "project LGT is mirrored from git; use git mode in its repository".into(),
            ),
            (
                404,
                "projects.conversion_not_found",
                r#"{"key":"LGT"}"#,
                "project LGT was not converted from git; nothing to retire".into(),
            ),
            (
                409,
                "actors.last_admin",
                "{}",
                "the change would leave no enabled admin".into(),
            ),
            (
                409,
                "repositories.read_only",
                r#"{"reason":"archived"}"#,
                "repository is read-only".into(),
            ),
            // No sentence: a bad request, a code without one, an unknown one.
            (
                400,
                "request.bad_request",
                r#"{"reason":"unreadable"}"#,
                general("request.bad_request"),
            ),
            (
                409,
                "repositories.ref_refused",
                r#"{"rule_id":"r","pattern":"main"}"#,
                general("repositories.ref_refused"),
            ),
            (409, "tasks.taken", "{}", general("tasks.taken")),
            // Only a conflict's field means "already exists".
            (
                400,
                "request.unknown",
                r#"{"field":"key"}"#,
                general("request.unknown"),
            ),
            // A parameter the sentence needs is absent or of another type.
            (403, "request.forbidden", "{}", general("request.forbidden")),
            (
                403,
                "request.forbidden",
                r#"{"reason":"level","level":"read"}"#,
                general("request.forbidden"),
            ),
            (
                429,
                "request.rate_limited",
                r#"{"retry_after_secs":"30"}"#,
                general("request.rate_limited"),
            ),
            (
                422,
                "tasks.invalid_status",
                r#"{"status":"x","allowed":[1]}"#,
                general("tasks.invalid_status"),
            ),
            (422, "tasks.not_closed", "null", general("tasks.not_closed")),
            (
                404,
                "tasks.comment_not_found",
                r#""c1""#,
                general("tasks.comment_not_found"),
            ),
            (
                409,
                "projects.unsupported_in_git_project",
                "[]",
                general("projects.unsupported_in_git_project"),
            ),
        ];
        let mut rows: Vec<(u16, String, Option<&str>, String, i32)> = plain
            .into_iter()
            .map(|(status, code, params, text)| {
                (status, object(code, params), None, text, exit::ERROR)
            })
            .collect();

        // A taken task: the sentence needs the id of the command, so these
        // rows send one.
        let taken = |params: &str| object("tasks.taken", params);
        rows.extend([
            (
                409,
                taken(r#"{"status":"doing","assignee":"mira","rev":812}"#),
                Some("14"),
                "task 14 is taken: doing, assigned to mira".to_string(),
                exit::TAKEN,
            ),
            (
                409,
                taken(r#"{"status":"blocked","assignee":null}"#),
                Some("14"),
                "task 14 is taken: blocked, unassigned".to_string(),
                exit::TAKEN,
            ),
            (
                409,
                taken(r#"{"status":"done"}"#),
                Some("14"),
                "task 14 is taken: done, unassigned".to_string(),
                exit::TAKEN,
            ),
            (
                409,
                taken(r#"{"status":"doing","assignee":7}"#),
                Some("14"),
                general("tasks.taken"),
                exit::ERROR,
            ),
            (
                409,
                taken(r#"{"status":"doing","assignee":"mira"}"#),
                None,
                general("tasks.taken"),
                exit::ERROR,
            ),
        ]);

        let task = |params: &str| object("tasks.task_not_found", params);
        rows.extend([
            (
                404,
                task(r#"{"ref":"LGT-99"}"#),
                Some("14"),
                "task 14 not found".to_string(),
                exit::NOT_FOUND,
            ),
            (
                404,
                task(r#"{"ref":"LGT-99"}"#),
                None,
                "task LGT-99 not found".to_string(),
                exit::NOT_FOUND,
            ),
            (
                404,
                task("{}"),
                None,
                general("tasks.task_not_found"),
                exit::ERROR,
            ),
            (
                422,
                fields(
                    r#"[{"field":"title","code":"required"},{"field":"tags","code":"invalid"}]"#,
                ),
                None,
                "title: required\ntags: invalid".to_string(),
                exit::ERROR,
            ),
            (
                422,
                fields(r#"[{"field":"tasks.0.comment","code":"too_long"}]"#),
                None,
                "comment is longer than 256 KB".to_string(),
                exit::ERROR,
            ),
            (
                422,
                fields("[]"),
                None,
                general("request.validation_failed"),
                exit::ERROR,
            ),
            (
                422,
                fields(r#"[{"field":"title"}]"#),
                None,
                general("request.validation_failed"),
                exit::ERROR,
            ),
            // Server text is one line.
            (
                400,
                r#"{"code":"request.bad_request","detail":"a\nb\u001b[2J","request_id":"r\r\n1"}"#
                    .to_string(),
                None,
                format!(
                    "{URL} refused the request (request.bad_request)\n  a b [2J (request_id: r 1)"
                ),
                exit::ERROR,
            ),
            (
                400,
                r#"{"code":"x.y","detail":"why"}"#.to_string(),
                None,
                format!("{URL} refused the request (x.y)\n  why"),
                exit::ERROR,
            ),
            (
                400,
                r#"{"code":"x.y","detail":"","request_id":"r-1"}"#.to_string(),
                None,
                format!("{URL} refused the request (x.y)\n  (request_id: r-1)"),
                exit::ERROR,
            ),
            (
                400,
                r#"{"code":"x.y","detail":7}"#.to_string(),
                None,
                format!("{URL} refused the request (x.y)"),
                exit::ERROR,
            ),
        ]);
        for (status, code) in [
            (500, "request.internal"),
            (503, "request.unavailable"),
            (503, "repositories.storage_unavailable"),
            (503, "projects.mirror_unreachable"),
        ] {
            rows.push((
                status,
                object(code, "{}"),
                None,
                format!("{URL} failed ({status})\n  request_id: r-1"),
                exit::UNREACHABLE,
            ));
        }

        // Answers that are not the error object.
        for (status, body, message, code) in [
            (401, html, &auth, exit::ERROR),
            (401, "", &auth, exit::ERROR),
            (404, html, &unexpected_answer, exit::ERROR),
            (404, "{}", &unexpected_answer, exit::ERROR),
            (404, r#"{"code":7}"#, &unexpected_answer, exit::ERROR),
            (413, html, &too_large, exit::ERROR),
            (418, "[1]", &unexpected_answer, exit::ERROR),
        ] {
            rows.push((status, body.to_string(), None, message.clone(), code));
        }
        for (status, body) in [(500, "{}"), (502, html), (503, "{}")] {
            rows.push((
                status,
                body.to_string(),
                None,
                format!("{URL} failed ({status})"),
                exit::UNREACHABLE,
            ));
        }

        // `body_md` is a comment's text only where a comment is added.
        for (path, field, text) in [
            (
                "/tasks/comments/create",
                "body_md",
                "comment is longer than 256 KB",
            ),
            ("/tasks/update", "body_md", "body_md: too_long"),
            ("/tasks/create", "body_md", "body_md: too_long"),
            ("/tasks/update", "comment", "comment is longer than 256 KB"),
            (
                "/tasks/bulk",
                "set.comment",
                "comment is longer than 256 KB",
            ),
            (
                "/tasks/decisions/create",
                "decision",
                "--message is longer than 8000 characters",
            ),
            (
                "/tasks/decisions/create",
                "why",
                "--why is longer than 8000 characters",
            ),
            (
                "/tasks/decisions/create",
                "evidence",
                "--evidence is longer than 8000 characters",
            ),
            (
                "/tasks/decisions/create",
                "phase",
                "--phase is longer than 200 characters",
            ),
            ("/x", "why", "why: too_long"),
        ] {
            let body = fields(&format!(r#"[{{"field":"{field}","code":"too_long"}}]"#));
            let sent = Sent { path, id: None };
            let err = error_for(URL, "LGT", &sent, 422, &body);
            assert_eq!(err.to_string(), text, "{path} {field}");
        }

        let body = fields(r#"[{"field":"why","code":"invalid_character"}]"#);
        let sent_why = Sent {
            path: "/tasks/decisions/create",
            id: None,
        };
        let err = error_for(URL, "LGT", &sent_why, 422, &body);
        assert_eq!(err.to_string(), "why: invalid_character");

        for (status, body, sent_id, want_message, want_exit) in rows {
            let err = error_for(URL, "LGT", &sent(sent_id), status, &body);
            assert_eq!(err.to_string(), want_message, "{status} {body}");
            assert_eq!(exit_code_for(&err), want_exit, "{status} {body}");
        }
    }

    /// `edit` recognises the body conflict by its type.
    #[test]
    fn a_body_conflict_keeps_its_type() {
        let body = object("tasks.body_conflict", r#"{"rev":8,"body_md":"theirs"}"#);
        let err = error_for(URL, "LGT", &sent(Some("14")), 409, &body);
        assert!(err.downcast_ref::<BodyConflict>().is_some(), "{err}");
        assert_eq!(err.to_string(), "the body changed after base_rev");
        assert_eq!(exit_code_for(&err), exit::ERROR);
    }
}
