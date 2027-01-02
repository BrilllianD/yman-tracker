use crate::cli::SetArgs;
use crate::discussion;
use crate::plan::{self, BLOCKED};
use crate::repo::Context;
use crate::tags;
use crate::task::{self, TaskType};
use anyhow::{Result, bail};

use super::{actor, quote_title};

/// What one `set` did: the lines to print, and the task's id when the change
/// closed it.
pub(super) struct Applied {
    pub lines: Vec<String>,
    closed: Option<String>,
}

/// One applied change: how it reads in the commit subject, and how it reads
/// on the user's terminal.
struct Change {
    token: String,
    line: String,
}

pub fn run(ctx: &mut Context, a: SetArgs) -> Result<()> {
    let closed = apply(ctx, a)?;
    plan::report_closed(ctx, closed.as_slice());
    Ok(())
}

/// What `commit` refuses, asked before `--body-file` is read.
pub(super) fn check(ctx: &Context, a: &SetArgs) -> Result<()> {
    let t = task::find(&ctx.ydir, &a.id)?;
    if !a.waits_on.is_empty() {
        plan::require_blocked(ctx.config())?;
    }
    if let Some(status) = &a.status {
        ctx.config().check_status(status)?;
    }
    if let Some(title) = &a.title {
        task::clean_title(title)?;
    }
    if let Some(who) = &a.assignee {
        super::assignee_arg(who.clone())?;
    }
    tags::normalize_all(&a.tag)?;
    tags::normalize_all(&a.untag)?;
    super::check_links(&a.link)?;
    super::related_args(
        [a.relate.clone(), a.waits_on.clone()].concat(),
        Some(t.id()),
    )?;
    if a.message.as_deref().is_some_and(|m| m.trim().is_empty()) {
        bail!("empty comment");
    }
    Ok(())
}

/// One `set`: validate, write, commit, print. Returns the id when this change
/// closed the task — moved it from an open status into a terminal one — so
/// the caller can report what that freed.
fn apply(ctx: &mut Context, a: SetArgs) -> Result<Option<String>> {
    let id = a.id.clone();
    let applied = commit(ctx, a)?;
    print_changes(&id, &applied.lines);
    Ok(applied.closed)
}

/// `apply` without the printing, for `claim`, which may yet drop the commit.
pub(super) fn commit(ctx: &mut Context, a: SetArgs) -> Result<Applied> {
    let mut t = task::find(&ctx.ydir, &a.id)?;
    let mut changes: Vec<Change> = Vec::new();
    let mut title_changed = false;
    let old_rel = t.rel();
    let was_open = !ctx.config().is_terminal(&t.meta.status);
    let old_status = t.meta.status.clone();

    // `--waits-on` is `--status blocked` plus `--relate`; clap keeps it apart
    // from `--status`.
    let status = if a.waits_on.is_empty() {
        a.status
    } else {
        plan::require_blocked(ctx.config())?;
        Some(BLOCKED.to_string())
    };
    if let Some(status) = status {
        ctx.config().check_status(&status)?;
        if status != t.meta.status {
            changes.push(Change {
                token: format!("status={}->{}", t.meta.status, status),
                line: format!("status {} -> {}", t.meta.status, status),
            });
            t.meta.status = status;
        }
    }

    if let Some(k) = a.kind.map(TaskType::from)
        && k != t.meta.task_type()
    {
        let old = t.meta.task_type().as_str();
        changes.push(Change {
            token: format!("type={old}->{}", k.as_str()),
            line: format!("type {old} -> {}", k.as_str()),
        });
        t.meta.set_type(k);
    }

    if let Some(p) = a.priority
        && p != t.priority()
    {
        changes.push(Change {
            token: format!("priority={}->{}", t.priority(), p),
            line: format!("priority {} -> {}", t.priority(), p),
        });
        t.folder.set_priority(p)?;
    }

    if let Some(title) = a.title {
        let title = task::clean_title(&title)?;
        if title != t.title {
            changes.push(Change {
                token: "title".to_string(),
                line: format!("title {} -> {}", t.title, title),
            });
            t.title = title;
            title_changed = true;
        }
    }

    // `-a ""` is `--no-assignee` spelled the way `add` accepts it.
    let assignee = a.assignee.map(super::assignee_arg).transpose()?;
    if a.no_assignee || matches!(assignee, Some(None)) {
        if let Some(old) = t.meta.assignee.take() {
            changes.push(Change {
                token: format!("assignee={old}->-"),
                line: format!("assignee {old} -> -"),
            });
        }
    } else if let Some(Some(who)) = assignee
        && t.meta.assignee.as_deref() != Some(who.as_str())
    {
        let old = t.meta.assignee.clone().unwrap_or_else(|| "-".into());
        changes.push(Change {
            token: format!("assignee={old}->{who}"),
            line: format!("assignee {old} -> {who}"),
        });
        t.meta.assignee = Some(who);
    }

    // `--untag` is validated too: no tag yman wrote can look otherwise, so a
    // rejected value is a typo, not a value waiting to be removed.
    let add_tags = tags::normalize_all(&a.tag)?;
    let del_tags = tags::normalize_all(&a.untag)?;
    apply_set(&mut t.meta.tags, &add_tags, &del_tags, "tags", &mut changes);
    super::check_links(&a.link)?;
    apply_set(&mut t.meta.links, &a.link, &a.unlink, "links", &mut changes);
    let relate = super::related_args([a.relate, a.waits_on].concat(), Some(t.id()))?;
    super::warn_unknown_related(ctx, &relate, &t.meta.related)?;
    apply_set(
        &mut t.meta.related,
        &relate,
        &a.unrelate,
        "related",
        &mut changes,
    );

    // `input::read` put a `--body-file` text into `body`.
    let mut body_changed = false;
    if let Some(body) = a.body
        && task::body_edges(&body) != task::body_edges(&t.body)
    {
        changes.push(Change {
            token: "body".to_string(),
            line: "body updated".to_string(),
        });
        t.body = body;
        body_changed = true;
    }

    // A comment is a change in its own right: `set 3 -m note` is `comment 3
    // -m note` through the one mutation path, so `done 3 -m note` is one
    // commit rather than two.
    let comment = match a.message {
        Some(m) => {
            if m.trim().is_empty() {
                bail!("empty comment");
            }
            changes.push(Change {
                token: "comment".to_string(),
                line: "commented".to_string(),
            });
            Some(m)
        }
        None => None,
    };

    if title_changed {
        t.folder.slug = task::slugify(&t.title, ctx.config().slug.max_bytes);
    }
    // Where the task belongs now. Computed before the "nothing changed" exit,
    // so a task sitting in the wrong place — a hand edit, a resolved merge, a
    // config that grew a terminal status — is put right by `yman move <id>
    // <its own status>` rather than needing a separate repair command.
    let old_status_dir = t.status_dir.clone();
    t.status_dir = ctx.config().archive_dir(&t.meta.status).map(str::to_string);
    let new_rel = t.rel();
    let relocating = new_rel != old_rel;

    if changes.is_empty() && !relocating {
        return Ok(Applied {
            lines: Vec::new(),
            closed: None,
        });
    }
    if changes.is_empty() {
        changes.push(Change {
            token: "folder".to_string(),
            line: format!("folder {old_rel} -> {new_rel}"),
        });
    }

    if relocating {
        t.relocate(Some(&ctx.wt), &old_rel)?;
        if old_status_dir != t.status_dir {
            // stdout is data. Someone who had cd'd into the folder needs to
            // hear that it moved, but `yman path` must stay pipeable.
            eprintln!("note: task folder is now {new_rel}");
        }
    }

    if let Some(text) = comment {
        discussion::append_entry(
            &t.dir().join(task::DISCUSSION_FILE),
            task::now(),
            &actor(ctx)?,
            text.trim(),
        )?;
    }
    t.touch();
    // Every move into a terminal status stamps the close time, whatever the
    // status before; a move to an open one clears it; a set that leaves the
    // status alone keeps it, except that a stale value on an open task goes.
    let terminal = ctx.config().is_terminal(&t.meta.status);
    if t.meta.status != old_status {
        t.meta.closed = terminal.then_some(t.meta.updated);
    } else if !terminal {
        t.meta.closed = None;
    }
    t.write_meta()?;
    // The body lives in t.md next to the title, but only the title names
    // the folder, so a body change never renames.
    if title_changed || body_changed {
        t.write_md()?;
    }
    ctx.wt.ok(&["add", "--", &new_rel])?;
    let tokens: Vec<&str> = changes.iter().map(|c| c.token.as_str()).collect();
    ctx.wt.commit(&format!(
        "task({}): set {}",
        t.id(),
        quote_title(&tokens.join(" "))
    ))?;

    let closed = was_open && ctx.config().is_terminal(&t.meta.status);
    Ok(Applied {
        lines: changes.into_iter().map(|c| c.line).collect(),
        closed: closed.then(|| t.id().to_string()),
    })
}

/// The change lines `set` and its verbs print, or `no changes` when the task
/// was left as it was. Split out so a cloud caller prints the same lines.
pub(crate) fn print_changes(id: &str, lines: &[String]) {
    if lines.is_empty() {
        println!("no changes");
        return;
    }
    for line in lines {
        println!("{id}: {line}");
    }
}

/// Add/remove on a list field, order preserved, removing an absent value is
/// not an error.
fn apply_set(
    field: &mut Vec<String>,
    add: &[String],
    remove: &[String],
    name: &str,
    changes: &mut Vec<Change>,
) {
    let mut added: Vec<String> = Vec::new();
    let mut removed: Vec<String> = Vec::new();
    for v in add {
        if !field.contains(v) {
            field.push(v.clone());
            added.push(v.clone());
        }
    }
    for v in remove {
        if let Some(i) = field.iter().position(|x| x == v) {
            field.remove(i);
            removed.push(v.clone());
        }
    }
    if added.is_empty() && removed.is_empty() {
        return;
    }
    let mut parts: Vec<String> = Vec::new();
    parts.extend(added.iter().map(|v| format!("+{v}")));
    parts.extend(removed.iter().map(|v| format!("-{v}")));
    changes.push(Change {
        token: format!("{name}={}", parts.join(",")),
        line: format!("{name} {}", parts.join(" ")),
    });
}

/// One `set` per id, one commit each, in the order given. The first failure
/// stops the loop; tasks before it are already committed, which is the
/// honest outcome — each is a complete change on its own. What the closes
/// freed is reported once, after the last id — or after the last id that
/// completed, when one fails: those closes are committed, so their report is
/// owed, and the failure is returned unchanged so its exit code survives.
fn each(
    ctx: &mut Context,
    ids: &[String],
    status: Option<String>,
    priority: Option<u8>,
    message: Option<String>,
) -> Result<()> {
    let mut closed: Vec<String> = Vec::new();
    for id in ids {
        let done = match apply(
            ctx,
            SetArgs {
                id: id.clone(),
                status: status.clone(),
                priority,
                message: message.clone(),
                body: None,
                body_file: None,
                title: None,
                kind: None,
                assignee: None,
                no_assignee: false,
                tag: vec![],
                untag: vec![],
                link: vec![],
                unlink: vec![],
                relate: vec![],
                unrelate: vec![],
                waits_on: vec![],
            },
        ) {
            Ok(done) => done,
            Err(e) => {
                // The report is owed for the closes already committed, and it
                // can no longer fail, so the error returned is the one the
                // user needs.
                plan::report_closed(ctx, &closed);
                return Err(e);
            }
        };
        closed.extend(done);
    }
    plan::report_closed(ctx, &closed);
    Ok(())
}

pub fn run_start(ctx: &mut Context, ids: &[String], message: Option<String>) -> Result<()> {
    let status = ctx.config().start_status().to_string();
    each(ctx, ids, Some(status), None, message)
}

pub fn run_done(ctx: &mut Context, ids: &[String], message: Option<String>) -> Result<()> {
    let status = ctx.config().done_status().to_string();
    each(ctx, ids, Some(status), None, message)
}

/// `move` is a positional spelling of `set --status`; an unknown status is
/// rejected by `run` with the wording every other command uses.
pub fn run_move(
    ctx: &mut Context,
    ids: &[String],
    status: String,
    message: Option<String>,
) -> Result<()> {
    each(ctx, ids, Some(status), None, message)
}

pub fn run_cancel(ctx: &mut Context, ids: &[String], message: Option<String>) -> Result<()> {
    // No fallback: guessing which of several closed statuses means "gave up"
    // is exactly the positional cleverness the roles exist to remove.
    let Some(status) = ctx.config().cancel_status().map(str::to_string) else {
        if ctx.config().version < 2 {
            bail!(
                "no cancel status configured; version 1 has none: raise version to 2 and set statuses.cancel (see \"Opting in to version 2\" in docs/storage.md)"
            );
        }
        bail!("no cancel status configured; set statuses.cancel in .yman/config.toml");
    };
    each(ctx, ids, Some(status), None, message)
}

pub fn run_reopen(ctx: &mut Context, ids: &[String], message: Option<String>) -> Result<()> {
    let status = ctx.config().statuses.default.clone();
    for id in ids {
        let t = task::find(&ctx.ydir, id)?;
        if !ctx.config().is_terminal(&t.meta.status) {
            bail!(
                "task {id} is not closed (status \"{}\"); closed statuses: {}",
                t.meta.status,
                ctx.config().terminal_joined()
            );
        }
        each(
            ctx,
            std::slice::from_ref(id),
            Some(status.clone()),
            None,
            message.clone(),
        )?;
    }
    Ok(())
}

pub fn run_prio(
    ctx: &mut Context,
    ids: &[String],
    priority: u8,
    message: Option<String>,
) -> Result<()> {
    each(ctx, ids, None, Some(priority), message)
}
