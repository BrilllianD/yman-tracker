use crate::cli::ShowArgs;
use crate::closed;
use crate::discussion;
use crate::json;
use crate::plan;
use crate::repo::Context;
use crate::task::{self, Task, format_ts};
use anyhow::Result;
use chrono::{DateTime, Utc};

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
        let trimmed = a.comments.is_some_and(|n| n < total);
        if trimmed {
            entries.drain(..total - a.comments.unwrap_or(0));
        }

        if a.json {
            objects.push(json_object(t, &related_by, &entries, total, decisions, c));
        } else {
            if n > 0 {
                println!();
            }
            print_text(ctx, t, &related_by, &entries, total, decisions, trimmed, c);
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

#[allow(clippy::too_many_arguments)]
fn print_text(
    ctx: &Context,
    t: &Task,
    related_by: &[String],
    entries: &[discussion::Chunk],
    total: usize,
    decisions: usize,
    trimmed: bool,
    closed: Option<DateTime<Utc>>,
) {
    println!("{}  {}", t.id(), t.title);
    println!(
        "priority: {}   status: {}   type: {}   assignee: {}   tags: {}",
        t.priority(),
        t.meta.status,
        t.meta.task_type().as_str(),
        t.meta.assignee.as_deref().unwrap_or("-"),
        if t.meta.tags.is_empty() {
            "-".to_string()
        } else {
            t.meta.tags.join(", ")
        }
    );
    match closed {
        Some(c) => println!(
            "created: {}   updated: {}   closed: {}",
            format_ts(&t.meta.created),
            format_ts(&t.meta.updated),
            format_ts(&c)
        ),
        None => println!(
            "created: {}   updated: {}",
            format_ts(&t.meta.created),
            format_ts(&t.meta.updated)
        ),
    }
    if !t.meta.links.is_empty() {
        println!("links:    {}", t.meta.links.join(", "));
    }
    if !t.meta.related.is_empty() {
        println!("related:  {}", t.meta.related.join(", "));
    }
    if !related_by.is_empty() {
        println!("related by: {}", related_by.join(", "));
    }
    if decisions > 0 {
        println!("decisions: {decisions}");
    }
    println!("folder:   {}", ctx.display_path(&t.dir()));

    let body = t.body.trim_matches('\n');
    if !body.is_empty() {
        println!("\n{body}");
    }

    if !t.meta.attachments.is_empty() {
        println!("\nattachments:");
        for at in &t.meta.attachments {
            // The entry outlives the file if someone deletes it outside yman.
            let missing = if t.attachment_path(at).is_some_and(|p| p.exists()) {
                ""
            } else {
                " (missing)"
            };
            println!(
                "  {}   (added {} by {}){}",
                at.name,
                format_ts(&at.added),
                at.by,
                missing
            );
        }
    }

    if !entries.is_empty() {
        if trimmed {
            println!("\ndiscussion (last {} of {total}):", entries.len());
        } else {
            println!("\ndiscussion:");
        }
        for e in entries {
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
fn json_object(
    t: &Task,
    related_by: &[String],
    entries: &[discussion::Chunk],
    total: usize,
    decisions: usize,
    closed: Option<DateTime<Utc>>,
) -> String {
    let attachments = json::array(t.meta.attachments.iter().map(|at| {
        json::Object::new()
            .str("name", &at.name)
            .str("added", &format_ts(&at.added))
            .str("by", &at.by)
            .raw(
                "missing",
                (!t.attachment_path(at).is_some_and(|p| p.exists())).to_string(),
            )
            .finish()
    }));
    let discussion = json::array(entries.iter().map(|e| {
        match e {
            discussion::Chunk::Comment { ts, author, text } => json::Object::new()
                .str("ts", ts)
                .str("author", author)
                .str("text", text)
                .finish(),
            discussion::Chunk::Raw(raw) => json::Object::new().str("raw", raw).finish(),
        }
    }));

    super::task_json(&super::ls::Row::of_meta(t))
        .raw("links", json::strings(&t.meta.links))
        .raw("related", json::strings(&t.meta.related))
        .raw("related_by", json::strings(related_by))
        .str("created", &format_ts(&t.meta.created))
        .str("updated", &format_ts(&t.meta.updated))
        .opt("closed_at", closed.as_ref().map(format_ts).as_deref())
        .str("dir", &t.rel())
        .str("body", t.body.trim_matches('\n'))
        .raw("attachments", attachments)
        .raw("discussion", discussion)
        .raw("discussion_total", total.to_string())
        .raw("decisions", decisions.to_string())
        .finish()
}
