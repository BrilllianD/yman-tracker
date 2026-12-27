//! `yman inbox` in cloud mode (api §18): one `GET /api/inbox/list` for the
//! listing, one `POST /api/v1/inbox/read` for `read`.
//!
//! The listing is one page, newest first: the query asks for the unread ones
//! unless `--all`, and for `limit=N` when `-n` is given. Text mode prints one
//! line per notification; `--json` writes the server's answer through
//! `src/json.rs`, whose `event` keys are sorted at every depth (serde_json's
//! map happens to be sorted too, but `preserve_order` is off by luck, not by
//! promise). A shape this yman does not know is the client's `unexpected
//! answer` line, built here for the parts serde cannot check.

use crate::cli::{InboxAction, InboxArgs};
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::json;
use anyhow::{Result, anyhow};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ureq::http::Method;

/// `GET /api/inbox/list`: one page, the unread count of every project the token can
/// see, and the id to continue below (`next`, printed only in `--json`).
#[derive(Deserialize)]
struct Page {
    items: Vec<Item>,
    unread: u64,
    next: Option<String>,
}

/// One notification. `event` is the causing event in the sync protocol's
/// shape, so it stays an opaque map here.
#[derive(Deserialize)]
struct Item {
    id: String,
    reason: String,
    event_seq: i64,
    project_id: String,
    task_id: Option<String>,
    created_at: String,
    #[serde(default)]
    read_at: Option<String>,
    event: serde_json::Map<String, Value>,
}

/// `POST /inbox/read`: exactly one of the two, as api §18 requires.
#[derive(Serialize)]
struct ReadBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    all: Option<bool>,
}

#[derive(Deserialize)]
struct ReadAnswer {
    read: u64,
    unread: u64,
}

pub(super) fn run(target: &Target, a: InboxArgs) -> Result<()> {
    match a.action {
        None => {
            let client = Client::new(target)?;
            let page: Page = client.read("/inbox/list", &query(&a))?;
            // Both forms build the lines first, so a page with an item this
            // yman cannot render prints nothing.
            let lines = page
                .items
                .iter()
                .map(line)
                .collect::<Option<Vec<String>>>()
                .ok_or_else(|| unexpected(target))?;
            if a.json {
                println!("{}", page_json(&page));
            } else {
                for line in lines {
                    println!("{line}");
                }
            }
            Ok(())
        }
        Some(InboxAction::Read(r)) => {
            let body = ReadBody {
                ids: if r.all { None } else { Some(r.ids) },
                all: if r.all { Some(true) } else { None },
            };
            let client = Client::new(target)?;
            let answer: ReadAnswer = client.send(Method::POST, "/inbox/read", &body)?;
            println!("read {}, unread {}", answer.read, answer.unread);
            Ok(())
        }
    }
}

/// The listing query in the order the server documents it: `unread` first,
/// `limit` second, each only when it applies.
fn query(a: &InboxArgs) -> Vec<(&'static str, String)> {
    let mut query = Vec::new();
    if !a.all {
        query.push(("unread", "true".to_string()));
    }
    if let Some(n) = a.number {
        query.push(("limit", n.to_string()));
    }
    query
}

/// One text line, or `None` when the time does not parse or `event` has no
/// string `kind`: both mean a shape this yman does not know.
fn line(item: &Item) -> Option<String> {
    let created = DateTime::parse_from_rfc3339(&item.created_at).ok()?;
    let created = crate::task::format_ts(&created.with_timezone(&Utc));
    let kind = item.event.get("kind")?.as_str()?;
    let read = if item.read_at.is_some() {
        "  (read)"
    } else {
        ""
    };
    Some(format!(
        "{}  {}  {}  {}{}",
        item.id, created, item.reason, kind, read
    ))
}

/// The page as one line, in api §18's key order, the list under the key
/// `notifications`; inside `event` every object's
/// keys are sorted by byte order, arrays keep their order.
fn page_json(page: &Page) -> String {
    let notifications = json::array(page.items.iter().map(item_json));
    json::Object::new()
        .raw("notifications", notifications)
        .raw("unread", page.unread.to_string())
        .opt("next", page.next.as_deref())
        .finish()
}

fn item_json(item: &Item) -> String {
    let event = object(&item.event);
    json::Object::new()
        .str("id", &item.id)
        .str("reason", &item.reason)
        .raw("event_seq", item.event_seq.to_string())
        .str("project_id", &item.project_id)
        .opt("task_id", item.task_id.as_deref())
        .str("created_at", &item.created_at)
        .opt("read_at", item.read_at.as_deref())
        .raw("event", event)
        .finish()
}

/// An opaque JSON value rendered with `src/json.rs`; objects are sorted at
/// every depth, arrays stay in received order.
fn value(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n
            .as_i64()
            .map(|n| n.to_string())
            .or_else(|| n.as_u64().map(|n| n.to_string()))
            .or_else(|| n.as_f64().map(|n| n.to_string()))
            .unwrap_or_else(|| "null".to_string()),
        Value::String(s) => json::string(s),
        Value::Array(items) => json::array(items.iter().map(value)),
        Value::Object(map) => object(map),
    }
}

/// A JSON object rendered with `src/json.rs`; keys sorted by byte order at
/// every depth, arrays keep their received order.
fn object(map: &Map<String, Value>) -> String {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    let mut out = json::Object::new();
    for key in keys {
        out = out.raw(key, value(&map[key]));
    }
    out.finish()
}

fn unexpected(target: &Target) -> anyhow::Error {
    anyhow!(
        "unexpected answer from {}; the server may be newer than this yman",
        target.url
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(all: bool, number: Option<u32>) -> InboxArgs {
        InboxArgs {
            action: None,
            all,
            number,
            json: false,
        }
    }

    fn item() -> Item {
        Item {
            id: "n1".to_string(),
            reason: "mention".to_string(),
            event_seq: 1,
            project_id: "P".to_string(),
            task_id: None,
            created_at: "2026-12-21T10:00:00Z".to_string(),
            read_at: None,
            event: serde_json::from_str(r#"{"kind":"created"}"#).unwrap(),
        }
    }

    #[test]
    fn query_asks_for_unread_by_default() {
        assert_eq!(query(&args(false, None)), [("unread", "true".to_string())]);
    }

    #[test]
    fn query_leaves_unread_out_under_all() {
        assert!(query(&args(true, None)).is_empty());
    }

    #[test]
    fn query_passes_the_limit() {
        assert_eq!(
            query(&args(false, Some(5))),
            [("unread", "true".to_string()), ("limit", "5".to_string())]
        );
    }

    #[test]
    fn query_passes_both_under_all() {
        assert_eq!(query(&args(true, Some(5))), [("limit", "5".to_string())]);
    }

    #[test]
    fn line_formats_unread_and_read() {
        let mut item = item();
        item.created_at = "2026-12-21T10:00:00.5+03:00".to_string();
        assert_eq!(
            line(&item).unwrap(),
            "n1  2026-12-21T07:00:00Z  mention  created"
        );
        item.read_at = Some("2026-12-21T11:00:00Z".to_string());
        assert_eq!(
            line(&item).unwrap(),
            "n1  2026-12-21T07:00:00Z  mention  created  (read)"
        );
    }

    #[test]
    fn line_refuses_a_bad_time() {
        let mut item = item();
        item.created_at = "yesterday".to_string();
        assert_eq!(line(&item), None);
    }

    #[test]
    fn value_writes_every_kind() {
        let v: Value = serde_json::from_str(
            r#"{"a":null,"b":true,"c":false,"d":-3,"e":1.5,"f":"q\"b\\c\nd","g":[1,[2,3]],"h":{"b":1,"a":{"d":2,"c":3}}}"#,
        )
        .unwrap();
        assert_eq!(
            value(&v),
            r#"{"a":null,"b":true,"c":false,"d":-3,"e":1.5,"f":"q\"b\\c\nd","g":[1,[2,3]],"h":{"a":{"c":3,"d":2},"b":1}}"#
        );
    }

    #[test]
    fn page_json_key_order() {
        let mut item = item();
        item.task_id = Some("T".to_string());
        item.event = serde_json::from_str(r#"{"kind":"created","z":1,"a":{"c":3,"b":2}}"#).unwrap();
        let page = Page {
            items: vec![item],
            unread: 4,
            next: Some("n9".to_string()),
        };
        assert_eq!(
            page_json(&page),
            concat!(
                r#"{"notifications":[{"id":"n1","reason":"mention","event_seq":1,"#,
                r#""project_id":"P","task_id":"T","created_at":"2026-12-21T10:00:00Z","#,
                r#""read_at":null,"event":{"a":{"b":2,"c":3},"kind":"created","z":1}}],"#,
                r#""unread":4,"next":"n9"}"#
            )
        );
    }

    #[test]
    fn read_body_json() {
        let ids = ReadBody {
            ids: Some(vec!["n1".to_string(), "n2".to_string()]),
            all: None,
        };
        assert_eq!(
            serde_json::to_string(&ids).unwrap(),
            r#"{"ids":["n1","n2"]}"#
        );
        let all = ReadBody {
            ids: None,
            all: Some(true),
        };
        assert_eq!(serde_json::to_string(&all).unwrap(), r#"{"all":true}"#);
    }
}
