use crate::cli::ShowArgs;
use crate::closed;
use crate::discussion;
use crate::json;
use crate::plan;
use crate::repo::Context;
use crate::task::{self, Task, format_ts};
use anyhow::Result;
use chrono::{DateTime, Utc};

use super::ls::Row;

/// One attachment as printed. `missing` is the builder's answer to whether
/// the file still exists, so no printer stats it again.
#[derive(Debug)]
pub(crate) struct AttachmentView {
    pub(crate) name: String,
    pub(crate) added: DateTime<Utc>,
    pub(crate) by: String,
    pub(crate) missing: bool,
}

/// One task as `show` prints it, every value owned and every file read
/// already made. `discussion` is sorted and cut to `-n`; `discussion_total`
/// is what the file held before cutting.
#[derive(Debug)]
pub(crate) struct View {
    pub(crate) row: Row,
    pub(crate) folder: String,
    pub(crate) related_by: Vec<String>,
    pub(crate) decisions: usize,
    pub(crate) attachments: Vec<AttachmentView>,
    pub(crate) discussion: Vec<discussion::Chunk>,
    pub(crate) discussion_total: usize,
    pub(crate) trimmed: bool,
}

impl View {
    /// Every read `show` makes, in the order it made them before: related-by,
    /// `d.md`, decisions, then one stat per attachment. `row.comments` stays
    /// `None`: `show` prints `discussion_total`, not the comment count.
    pub(crate) fn of(
        ctx: &Context,
        t: &Task,
        closed_at: Option<DateTime<Utc>>,
        comments: Option<usize>,
    ) -> Result<View> {
        let related_by = related_by(&ctx.ydir, t.id())?;

        // Both output forms trim the discussion the same way: `-n` keeps the
        // last N entries in time order, and `total` is what the file held
        // before trimming.
        let dpath = t.dir().join(task::DISCUSSION_FILE);
        let text = discussion::read_for_display(&dpath, &t.rel());
        let mut entries = discussion::sort_by_time(discussion::parse(&text));
        let total = entries.len();
        let decisions = crate::decisions::read_for_display(&t.dir(), &t.rel()).len();
        // Only the trimmed case changes the header, so the default output
        // stays byte-identical. Raw chunks count as entries.
        let trimmed = comments.is_some_and(|n| n < total);
        if trimmed {
            entries.drain(..total - comments.unwrap_or(0));
        }

        let attachments = t
            .meta
            .attachments
            .iter()
            .map(|at| AttachmentView {
                name: at.name.clone(),
                added: at.added,
                by: at.by.clone(),
                // The entry outlives the file if someone deletes it outside yman.
                missing: !t.attachment_path(at).is_some_and(|p| p.exists()),
            })
            .collect();

        Ok(View {
            row: Row {
                closed_at,
                ..Row::of_meta(t)
            },
            folder: ctx.display_path(&t.dir()),
            related_by,
            decisions,
            attachments,
            discussion: entries,
            discussion_total: total,
            trimmed,
        })
    }
}

pub fn run(ctx: &mut Context, a: ShowArgs) -> Result<()> {
    let mut objects: Vec<String> = Vec::new();
    // Several ids print as an array in `--json`; a repeated id counts once.
    let mut distinct: Vec<&str> = Vec::new();
    for id in &a.ids {
        if !distinct.contains(&id.as_str()) {
            distinct.push(id);
        }
    }
    let many = distinct.len() > 1;
    let mut failure = None;
    // Lookups first, so `closed_at` can resolve every task in one history walk.
    let mut found: Vec<Task> = Vec::new();
    for id in distinct {
        let t = match task::find(&ctx.ydir, id) {
            Ok(t) => t,
            Err(e) => {
                failure = Some(e);
                break;
            }
        };
        // Two spellings of one task print once.
        if found.iter().any(|f| f.id() == t.id()) {
            continue;
        }
        found.push(t);
    }
    let closed = closed::closed_at(ctx, &found.iter().collect::<Vec<_>>());
    for (n, (t, c)) in found.iter().zip(closed).enumerate() {
        let v = View::of(ctx, t, c, a.comments)?;
        if a.json {
            objects.push(json_object(&v));
        } else {
            if n > 0 {
                println!();
            }
            print_text(&v);
        }
    }
    if a.json && !objects.is_empty() {
        if many {
            println!("[{}]", objects.join(","));
        } else {
            println!("{}", objects[0]);
        }
    }
    failure.map_or(Ok(()), Err)
}

/// The ids of every task whose `related` carries `id`: the other end of the
/// one-way relation, which an epic's steps point at. This is the one read of
/// every `m.yml` that `show` makes; `find` deliberately does not. Broken
/// folders cannot relate to anything and are skipped, as `rm` skips them.
fn related_by(ydir: &std::path::Path, id: &str) -> Result<Vec<String>> {
    let tasks = plan::tasks(ydir)?;
    let mut ids: Vec<String> = plan::steps_of(&tasks, id)
        .iter()
        .map(|t| t.id().to_string())
        .collect();
    ids.sort_by(|x, y| task::cmp_id(x, y));
    Ok(ids)
}

pub(crate) fn print_text(v: &View) {
    let r = &v.row;
    println!("{}  {}", r.id, r.title);
    println!(
        "priority: {}   status: {}   type: {}   assignee: {}   tags: {}",
        r.priority,
        r.status,
        r.task_type,
        r.assignee.as_deref().unwrap_or("-"),
        if r.tags.is_empty() {
            "-".to_string()
        } else {
            r.tags.join(", ")
        }
    );
    match r.closed_at {
        Some(c) => println!(
            "created: {}   updated: {}   closed: {}",
            format_ts(&r.created),
            format_ts(&r.updated),
            format_ts(&c)
        ),
        None => println!(
            "created: {}   updated: {}",
            format_ts(&r.created),
            format_ts(&r.updated)
        ),
    }
    if !r.links.is_empty() {
        println!("links:    {}", r.links.join(", "));
    }
    if !r.related.is_empty() {
        println!("related:  {}", r.related.join(", "));
    }
    if !v.related_by.is_empty() {
        println!("related by: {}", v.related_by.join(", "));
    }
    if v.decisions > 0 {
        println!("decisions: {}", v.decisions);
    }
    println!("folder:   {}", v.folder);

    let body = r.body.trim_matches('\n');
    if !body.is_empty() {
        println!("\n{body}");
    }

    if !v.attachments.is_empty() {
        println!("\nattachments:");
        for at in &v.attachments {
            let missing = if at.missing { " (missing)" } else { "" };
            println!(
                "  {}   (added {} by {}){}",
                at.name,
                format_ts(&at.added),
                at.by,
                missing
            );
        }
    }

    if !v.discussion.is_empty() {
        if v.trimmed {
            println!(
                "\ndiscussion (last {} of {}):",
                v.discussion.len(),
                v.discussion_total
            );
        } else {
            println!("\ndiscussion:");
        }
        for e in &v.discussion {
            match e {
                discussion::Chunk::Comment { ts, author, text } => {
                    println!("  {ts} — {author}");
                    for line in text.lines() {
                        println!("    {line}");
                    }
                }
                discussion::Chunk::Raw(raw) => {
                    for line in raw.lines() {
                        println!("    {line}");
                    }
                }
            }
        }
    }
}

/// One object. Unlike the text form, empty sections are emitted as empty
/// arrays rather than omitted: a script should not have to branch on a
/// missing key.
pub(crate) fn json_object(v: &View) -> String {
    let attachments = json::array(v.attachments.iter().map(|at| {
        json::Object::new()
            .str("name", &at.name)
            .str("added", &format_ts(&at.added))
            .str("by", &at.by)
            .raw("missing", at.missing.to_string())
            .finish()
    }));
    let discussion = json::array(v.discussion.iter().map(|e| {
        match e {
            discussion::Chunk::Comment { ts, author, text } => json::Object::new()
                .str("ts", ts)
                .str("author", author)
                .str("text", text)
                .finish(),
            discussion::Chunk::Raw(raw) => json::Object::new().str("raw", raw).finish(),
        }
    }));

    let obj = super::task_json(&v.row)
        .raw("links", json::strings(&v.row.links))
        .raw("related", json::strings(&v.row.related))
        .raw("related_by", json::strings(&v.related_by))
        .str("created", &format_ts(&v.row.created))
        .str("updated", &format_ts(&v.row.updated))
        .opt(
            "closed_at",
            v.row.closed_at.as_ref().map(format_ts).as_deref(),
        )
        .str("dir", &v.row.dir)
        .str("body", v.row.body.trim_matches('\n'))
        .raw("attachments", attachments)
        .raw("discussion", discussion)
        .raw("discussion_total", v.discussion_total.to_string())
        .raw("decisions", v.decisions.to_string());
    super::cloud_keys(obj, &v.row).finish()
}
