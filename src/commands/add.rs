use crate::cli::AddArgs;
use crate::ids;
use crate::plan::{self, BLOCKED};
use crate::repo::Context;
use crate::sections;
use crate::tags;
use crate::task::{self, FolderName, Meta, Task, TaskType};
use anyhow::{Result, anyhow, bail};
use std::path::Path;

use super::editor::run_editor;
use super::quote_title;

/// What every task created by one `add` shares: all of it but the title
/// and the body.
struct Spec {
    status: String,
    priority: u8,
    tags: Vec<String>,
    kind: Option<TaskType>,
    assignee: Option<String>,
    links: Vec<String>,
    related: Vec<String>,
    edit: bool,
}

pub fn run(ctx: &mut Context, a: AddArgs) -> Result<()> {
    let title = a.title.as_deref().map(task::clean_title).transpose()?;
    // Before the editor, before stdin, before an id is minted: a bad tag must
    // not cost the user a burned id or a half-written folder.
    let tags = tags::normalize_all(&a.tags)?;
    super::check_links(&a.links)?;
    let assignee = a.assignee.map(super::assignee_arg).transpose()?.flatten();
    if !a.waits_on.is_empty() {
        plan::require_blocked(ctx.config())?;
    }
    // Before an id is minted, so the warning cannot read as being about the
    // task we are creating.
    let related = super::related_args([a.related, a.waits_on.clone()].concat(), None)?;
    super::warn_unknown_related(ctx, &related, &[])?;
    if a.edit {
        // Refuse before the folder exists; see `editor::resolve_editor`.
        super::editor::resolve_editor("-m / --body-file")?;
    }
    // `--sections` is read and parsed whole before the first id is minted:
    // a bad file costs nothing.
    let items: Vec<(String, String)> = match (title, a.sections) {
        (Some(title), _) => {
            let body = match a.body_file {
                Some(src) => super::read_text_source(&src)?,
                None => a.message.unwrap_or_default(),
            };
            vec![(title, body)]
        }
        (None, Some(src)) => {
            // Every heading is checked before the first task is created, so
            // a bad one in the middle leaves none of the others behind.
            let mut items = sections::parse(&super::read_text_source(&src)?, &src)?;
            for (title, _) in &mut items {
                *title = task::clean_title(title)?;
            }
            items
        }
        (None, None) => unreachable!("clap requires a title or --sections"),
    };

    let status = match a.status {
        // `--waits-on` is `-s blocked` plus `--relate`; clap keeps it apart
        // from `-s`.
        None if !a.waits_on.is_empty() => BLOCKED.to_string(),
        Some(s) => {
            ctx.config().check_status(&s)?;
            s
        }
        None => ctx.config().statuses.default.clone(),
    };
    let priority = a.priority.unwrap_or(ctx.config().priorities.default);

    let spec = Spec {
        status,
        priority,
        tags,
        kind: a.kind.map(TaskType::from),
        assignee,
        links: super::dedupe(a.links),
        related,
        edit: a.edit,
    };
    // Every id is minted before the first task is written, so a relation
    // naming one of them refuses the whole run. One history walk for it all:
    // each minted id joins the set, so `--sections` with k headings does not
    // cost k walks.
    let mut taken = ids::taken_ids(ctx)?;
    let mut minted = Vec::with_capacity(items.len());
    for _ in &items {
        let id = ids::new_id(ctx, &taken)?;
        taken.insert(id.clone());
        minted.push(id);
    }
    for id in &minted {
        super::related_args(spec.related.clone(), Some(id))?;
    }
    // One commit per task, as the multi-id verbs do; the first failure stops
    // the run with the tasks before it already committed.
    for ((title, body), id) in items.into_iter().zip(minted) {
        create(ctx, &spec, id, title, body)?;
    }
    Ok(())
}

fn create(ctx: &mut Context, spec: &Spec, id: String, title: String, body: String) -> Result<()> {
    let folder = FolderName::for_title(spec.priority, &id, &title, ctx.config().slug.max_bytes)?;
    // A task added straight into a closed status is born in its archive
    // directory rather than being created and immediately moved.
    let status_dir = ctx.config().archive_dir(&spec.status).map(str::to_string);
    let mut meta = Meta::new(spec.status.clone(), spec.tags.clone());
    if ctx.config().is_terminal(&spec.status) {
        meta.closed = Some(meta.created);
    }
    // Not `set_type`: with `--type` given, `-t epic` stays a plain tag.
    meta.kind = spec.kind;
    meta.assignee = spec.assignee.clone();
    meta.links = spec.links.clone();
    meta.related = spec.related.clone();
    let mut t = Task {
        folder,
        status_dir,
        ydir: ctx.ydir.clone(),
        title,
        body,
        meta,
    };
    let dir = t.dir();
    if dir.exists() {
        bail!("folder already exists: {}", t.folder);
    }

    // The archive directory may not exist yet. Note the outermost directory
    // this call creates, so an abort can take back exactly what it made and
    // nothing that was already there.
    let mut created = dir.as_path();
    while let Some(up) = created.parent() {
        if up == ctx.ydir || up.exists() {
            break;
        }
        created = up;
    }
    let created = created.to_path_buf();
    let written = std::fs::create_dir_all(&dir)
        .map_err(anyhow::Error::from)
        .and_then(|()| t.write_md())
        .and_then(|()| t.write_meta());
    if let Err(e) = written {
        discard(&t, &created);
        return Err(e);
    }

    if spec.edit {
        let edited = run_editor(
            &t.dir().join(task::MD_FILE),
            "task not added",
            "-m / --body-file",
        )
        .and_then(|()| {
            task::load(&ctx.ydir, &t.dir())
                .and_then(|edited| task::clean_title(&edited.title).map(|_| edited))
                .map_err(|e| anyhow!("t.md invalid after edit: {e:#}; task not added"))
        });
        let edited = match edited {
            Ok(edited) => edited,
            Err(e) => {
                // Nothing is tracked or committed yet, so the folder is all
                // there is to undo. Left behind, `ls` would list it, the
                // lazy refresh would skip a dirty tree, and the next `sync`
                // would snapshot and publish the task the user abandoned.
                discard(&t, &created);
                return Err(e);
            }
        };
        t.title = edited.title;
        t.body = edited.body;
        // The title may have changed; the folder is not tracked yet, so this
        // is a plain rename rather than a `git mv`.
        let slug = task::slugify(&t.title, ctx.config().slug.max_bytes);
        if slug != t.folder.slug {
            let old_rel = t.rel();
            let old_slug = std::mem::replace(&mut t.folder.slug, slug);
            if let Err(e) = t.relocate(None, &old_rel) {
                // The folder is still where it was, so `dir()` must name it.
                t.folder.slug = old_slug;
                discard(&t, &created);
                return Err(e);
            }
        }
    }

    let committed = ctx.wt.ok(&["add", "--", &t.rel()]).and_then(|_| {
        ctx.wt
            .commit(&format!("task({id}): add \"{}\"", quote_title(&t.title)))
    });
    if let Err(e) = committed {
        // Without this a dirty `.yman` keeps the folder (the generic cleanup
        // only unstages there), and a retried `add` would duplicate the task.
        discard(&t, &created);
        return Err(e);
    }
    println!("added {id}  {}", t.rel());
    Ok(())
}

/// Take back a task folder `add` made but did not commit, and the archive
/// directories made for it.
fn discard(t: &Task, created: &Path) {
    let dir = t.dir();
    // A failed `create_dir_all` may have made nothing.
    if let Err(rm) = std::fs::remove_dir_all(&dir)
        && rm.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("warning: cannot remove {}: {rm}", t.rel());
    }
    // An archive directory made for this task goes too. Git ignores an empty
    // directory, so `.yman` would read clean while it stayed on disk.
    // `remove_dir` refuses a non-empty one, which leaves anything another
    // process put there.
    let mut up = dir.parent();
    while let Some(d) = up {
        if !d.starts_with(created) || std::fs::remove_dir(d).is_err() {
            break;
        }
        up = d.parent();
    }
}
