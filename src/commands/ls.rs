use crate::cli::LsArgs;
use crate::closed;
use crate::json;
use crate::plan;
use crate::repo::Context;
use crate::tags;
use crate::task::{self, Entry, Task, TaskType, format_ts};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::io::IsTerminal;

use super::table::{cmp_tasks, display_width, join_row, print_body};

/// One task as printed, every value owned so a printer never reads a file.
/// `comments` is `None` when the command never looked (`plan`, `show`); the
/// `ls` text path passes `None` only for `closed_at`, never for `comments`.
#[derive(Debug, Clone)]
pub(crate) struct Row {
    pub(crate) id: String,
    pub(crate) priority: u8,
    pub(crate) status: String,
    pub(crate) title: String,
    pub(crate) task_type: String,
    pub(crate) tags: Vec<String>,
    pub(crate) assignee: Option<String>,
    pub(crate) links: Vec<String>,
    pub(crate) related: Vec<String>,
    pub(crate) created: DateTime<Utc>,
    pub(crate) updated: DateTime<Utc>,
    pub(crate) closed_at: Option<DateTime<Utc>>,
    pub(crate) attachments: usize,
    pub(crate) comments: Option<usize>,
    pub(crate) body: String,
    pub(crate) dir: String,
    // Cloud-only keys (cloud §5): a git row leaves them `None`, and `url`
    // is the one marker of a row built from a server answer.
    pub(crate) due: Option<String>,
    pub(crate) estimate_minutes: Option<i64>,
    pub(crate) url: Option<String>,
}

impl Row {
    /// The full row, including the comment count that reads `d.md`. Used by
    /// `ls`, whose printers print it; `closed_at` is the caller's lookup.
    pub(crate) fn of(t: &Task, closed_at: Option<DateTime<Utc>>) -> Row {
        Row {
            comments: Some(t.comment_count()),
            closed_at,
            ..Row::of_meta(t)
        }
    }

    /// The row without a file read: `comments` and `closed_at` are unset.
    /// Used by `plan` and by `show`'s JSON header, which already read `d.md`
    /// themselves and must not print its warning twice.
    pub(crate) fn of_meta(t: &Task) -> Row {
        Row {
            id: t.id().to_string(),
            priority: t.priority(),
            status: t.meta.status.clone(),
            title: t.title.clone(),
            task_type: t.meta.task_type().as_str().to_string(),
            tags: t.meta.tags.clone(),
            assignee: t.meta.assignee.clone(),
            links: t.meta.links.clone(),
            related: t.meta.related.clone(),
            created: t.meta.created,
            updated: t.meta.updated,
            closed_at: None,
            attachments: t.attachment_count(),
            comments: None,
            body: t.body.clone(),
            dir: t.rel(),
            due: None,
            estimate_minutes: None,
            url: None,
        }
    }
}

pub fn run(ctx: &mut Context, a: LsArgs) -> Result<()> {
    for s in &a.statuses {
        ctx.config().check_status(s)?;
    }

    // Folded on both sides, as `-q` already is: a tag yman wrote is lowercase
    // anyway, and one written into `m.yml` by hand should still be findable.
    let want_tags = tags::normalize_all(&a.tags)?;
    let needle = a.grep.as_deref().map(str::to_lowercase);
    let mut tasks: Vec<Task> = Vec::new();
    let mut broken: Vec<(String, String, String)> = Vec::new();

    // Same rule as `assignee_arg`, without its refusal, because reads never
    // refuse: a value it would reject just matches nothing.
    let want_assignee: Option<Option<&str>> = a.assignee.as_deref().map(|v| {
        let v = v.trim();
        (!task::is_unassigned(v)).then_some(v)
    });

    let mut scan = task::scan(&ctx.ydir)?;
    scan.shadowed
        .retain(|(dir, _)| task::status_names_dir(&ctx.ydir, dir));
    task::warn_shadowed(&scan.shadowed);
    for entry in task::entries(&ctx.ydir, scan.tasks) {
        let rel = entry.rel();
        match entry {
            Entry::Broken { id, error, .. } => broken.push((id, rel, error)),
            Entry::Task(t) => {
                let keep_status = if a.statuses.is_empty() {
                    a.all || !ctx.config().is_terminal(&t.meta.status)
                } else {
                    a.statuses.contains(&t.meta.status)
                };
                let keep_tags = want_tags
                    .iter()
                    .all(|want| t.meta.tags.iter().any(|have| tags::fold(have) == *want));
                let keep_assignee = match want_assignee {
                    None => true,
                    Some(None) => t.meta.assignee.is_none(),
                    Some(Some(who)) => t.meta.assignee.as_deref().map(str::trim) == Some(who),
                };
                let keep_type = a.types.is_empty()
                    || a.types
                        .iter()
                        .any(|x| TaskType::from(*x) == t.meta.task_type());
                let keep_priority = a.priority.is_none_or(|p| p == t.priority());
                // Exact match, like `--relate` writes it: an unknown id is an
                // empty listing, not a warning, so reads stay quiet. A task
                // never relates to itself.
                let keep_related = a
                    .related
                    .as_deref()
                    .is_none_or(|id| plan::relates_to(&t, id));
                // Plain substring, lowercased on both sides: no regex crate,
                // and an agent's query is a word or two, not a pattern.
                let keep_text = needle.as_deref().is_none_or(|n| {
                    t.title.to_lowercase().contains(n) || t.body.to_lowercase().contains(n)
                });
                if keep_status
                    && keep_tags
                    && keep_type
                    && keep_assignee
                    && keep_priority
                    && keep_related
                    && keep_text
                {
                    tasks.push(t);
                }
            }
        }
    }

    tasks.sort_by(|x, y| cmp_tasks(ctx.config(), x, y));
    // `-n` counts tasks; broken folders are always listed after them, because
    // a problem must not be hidden by a limit.
    if let Some(n) = a.limit {
        tasks.truncate(n);
    }

    if a.json {
        let closed = closed::closed_at(ctx, &tasks.iter().collect::<Vec<_>>());
        let rows: Vec<Row> = tasks
            .iter()
            .zip(closed)
            .map(|(t, c)| Row::of(t, c))
            .collect();
        print_json(&rows, &broken, a.long);
    } else {
        let rows: Vec<Row> = tasks.iter().map(|t| Row::of(t, None)).collect();
        print_table(&rows, &broken, a.long);
    }
    Ok(())
}

pub(crate) fn print_table(rows: &[Row], broken: &[(String, String, String)], long: bool) {
    let mut cells: Vec<[String; 7]> = Vec::new();
    for r in rows {
        cells.push([
            r.priority.to_string(),
            r.id.clone(),
            r.status.clone(),
            r.title.clone(),
            r.tags.join(","),
            count(r.attachments),
            count(r.comments.unwrap_or(0)),
        ]);
    }
    for (_, name, error) in broken {
        cells.push([
            "!".into(),
            name.clone(),
            "broken".into(),
            error.clone(),
            String::new(),
            String::new(),
            String::new(),
        ]);
    }
    if cells.is_empty() {
        return;
    }

    let header = ["P", "ID", "STATUS", "TITLE", "TAGS", "F", "C"];
    let show_header = std::io::stdout().is_terminal();
    let mut width = [0usize; 7];
    if show_header {
        for (i, h) in header.iter().enumerate() {
            width[i] = h.len();
        }
    }
    for row in &cells {
        for (i, cell) in row.iter().enumerate() {
            width[i] = width[i].max(display_width(cell));
        }
    }
    if show_header {
        println!("{}", join_row(&header.map(String::from), &width));
    }
    for (i, row) in cells.iter().enumerate() {
        println!("{}", join_row(row, &width));
        if long && let Some(r) = rows.get(i) {
            print_body(&r.body);
        }
    }
}

fn count(n: usize) -> String {
    if n == 0 { String::new() } else { n.to_string() }
}

pub(crate) fn print_json(rows: &[Row], broken: &[(String, String, String)], long: bool) {
    let mut items: Vec<String> = Vec::new();
    for r in rows {
        let mut obj = super::task_json(r)
            .raw("links", json::strings(&r.links))
            .raw("related", json::strings(&r.related))
            .str("created", &format_ts(&r.created))
            .str("updated", &format_ts(&r.updated))
            .opt("closed_at", r.closed_at.as_ref().map(format_ts).as_deref())
            .raw("attachments", r.attachments.to_string())
            .raw("comments", r.comments.unwrap_or(0).to_string())
            .str("dir", &r.dir);
        if long {
            obj = obj.str("body", r.body.trim_matches('\n'));
        }
        items.push(super::cloud_keys(obj, r).finish());
    }
    for (id, name, error) in broken {
        items.push(
            json::Object::new()
                .str("id", id)
                .str("dir", name)
                .str("error", error)
                .finish(),
        );
    }
    println!("{}", json::array(items));
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn row(assignee: Option<String>) -> Row {
        Row {
            id: "7".to_string(),
            priority: 2,
            status: "todo".to_string(),
            title: "t".to_string(),
            task_type: "bug".to_string(),
            tags: vec!["a".to_string(), "b".to_string()],
            assignee,
            links: Vec::new(),
            related: Vec::new(),
            created: Utc.timestamp_opt(0, 0).unwrap(),
            updated: Utc.timestamp_opt(0, 0).unwrap(),
            closed_at: None,
            attachments: 0,
            comments: None,
            body: String::new(),
            dir: "5.7.x".to_string(),
            due: None,
            estimate_minutes: None,
            url: None,
        }
    }

    #[test]
    fn cloud_keys_leave_a_git_row_unchanged() {
        assert_eq!(
            super::super::cloud_keys(json::Object::new(), &row(None)).finish(),
            "{}"
        );
    }

    #[test]
    fn cloud_keys_append_the_three_keys_last() {
        let mut r = row(None);
        r.url = Some("u".to_string());
        r.estimate_minutes = Some(90);
        assert_eq!(
            super::super::cloud_keys(json::Object::new(), &r).finish(),
            r#"{"due":null,"estimate_minutes":90,"url":"u"}"#
        );
    }

    #[test]
    fn task_json_writes_the_seven_keys_in_order() {
        assert_eq!(
            super::super::task_json(&row(None)).finish(),
            r#"{"id":"7","priority":2,"status":"todo","title":"t","type":"bug","tags":["a","b"],"assignee":null}"#
        );
    }

    #[test]
    fn task_json_keeps_the_assignee_verbatim() {
        assert_eq!(
            super::super::task_json(&row(Some(" x ".to_string()))).finish(),
            r#"{"id":"7","priority":2,"status":"todo","title":"t","type":"bug","tags":["a","b"],"assignee":" x "}"#
        );
    }

    #[test]
    fn of_meta_copies_the_stored_assignee_verbatim() {
        let mut task = Task {
            folder: crate::task::FolderName::parse("5.7.t").unwrap(),
            status_dir: None,
            ydir: std::path::PathBuf::from("/tmp/.yman"),
            title: "t".to_string(),
            body: String::new(),
            meta: crate::task::Meta::new("todo".to_string(), Vec::new()),
        };
        task.meta.assignee = Some(" x ".to_string());
        let row = Row::of_meta(&task);
        assert_eq!(row.assignee.as_deref(), Some(" x "));
        assert!(
            super::super::task_json(&row)
                .finish()
                .contains(r#""assignee":" x ""#)
        );
    }

    #[test]
    fn of_meta_keeps_the_body_untrimmed() {
        let task = Task {
            folder: crate::task::FolderName::parse("5.7.t").unwrap(),
            status_dir: None,
            ydir: std::path::PathBuf::from("/tmp/.yman"),
            title: "t".to_string(),
            body: "\nline\n\n".to_string(),
            meta: crate::task::Meta::new("todo".to_string(), Vec::new()),
        };
        assert_eq!(Row::of_meta(&task).body, "\nline\n\n");
    }
}
