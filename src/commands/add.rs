use crate::cli::AddArgs;
use crate::ids;
use crate::plan::{self, BLOCKED};
use crate::repo::Context;
use crate::sections;
use crate::tags;
use crate::task::{self, FolderName, Meta, Task, TaskType};
use anyhow::{Result, anyhow, bail};
use std::path::Path;

use super::comment::TempFile;
use super::editor::{resolve_editor, run_editor};
use super::quote_title;

/// What every task created by one `add` shares: all of it but the title
/// and the body.
pub(super) struct Spec {
    status: String,
    priority: u8,
    tags: Vec<String>,
    kind: Option<TaskType>,
    assignee: Option<String>,
    links: Vec<String>,
    related: Vec<String>,
}

/// Everything `add` can refuse before it reads the body or mints an id.
pub(super) fn checked(ctx: &Context, a: &AddArgs) -> Result<Spec> {
    a.title.as_deref().map(task::clean_title).transpose()?;
    let tags = tags::normalize_all(&a.tags)?;
    super::check_links(&a.links)?;
    let assignee = a
        .assignee
        .clone()
        .map(super::assignee_arg)
        .transpose()?
        .flatten();
    if !a.waits_on.is_empty() {
        plan::require_blocked(ctx.config())?;
    }
    let related = super::related_args([a.related.clone(), a.waits_on.clone()].concat(), None)?;
    let status = match &a.status {
        // `--waits-on` is `-s blocked` plus `--relate`; clap keeps it apart
        // from `-s`.
        None if !a.waits_on.is_empty() => BLOCKED.to_string(),
        Some(s) => {
            ctx.config().check_status(s)?;
            s.clone()
        }
        None => ctx.config().statuses.default.clone(),
    };
    Ok(Spec {
        status,
        priority: a.priority.unwrap_or(ctx.config().priorities.default),
        tags,
        kind: a.kind.map(TaskType::from),
        assignee,
        links: super::dedupe(a.links.clone()),
        related,
    })
}

type Items = Vec<(String, String)>;

/// The title and body of every task, and the editor's file for `-e`. Reads
/// stdin, a file or the editor, never `.yman`.
pub(super) fn read(a: &AddArgs) -> Result<(Items, Option<TempFile>)> {
    if let Some(src) = &a.sections {
        let mut items = sections::parse(&super::read_text_source(src)?, src)?;
        for (title, _) in &mut items {
            *title = task::clean_title(title)?;
        }
        return Ok((items, None));
    }
    let title = task::clean_title(a.title.as_deref().unwrap_or_default())?;
    if a.edit {
        resolve_editor("-m / --body-file")?;
        let (file, title, body) = edit_in_editor(&title, a.message.as_deref())?;
        return Ok((vec![(title, body.unwrap_or_default())], Some(file)));
    }
    let body = match &a.body_file {
        Some(src) => super::read_text_source(src)?,
        None => a.message.clone().unwrap_or_default(),
    };
    Ok((vec![(title, body)], None))
}

/// Write the `t.md` git mode would write into a temp file, run the editor and
/// return the live file with the parsed title and body. Unparsable text keeps
/// the file, through [`TempFile::kept`]; a failed editor drops it. The caller
/// applies the same `kept` to anything that fails later.
pub(crate) fn edit_in_editor(
    title: &str,
    body: Option<&str>,
) -> Result<(TempFile, String, Option<String>)> {
    let tmp = TempFile::create("add", &task::render_md(title, body.unwrap_or("")))?;
    run_editor(tmp.path(), "task not added", "-m / --body-file")?;
    let text = match std::fs::read_to_string(tmp.path()) {
        Ok(text) => text,
        Err(e) => {
            return Err(tmp.kept(anyhow!(
                "t.md invalid after edit: cannot read t.md: {e}; task not added"
            )));
        }
    };
    let parsed = task::extract_title(&text)
        .and_then(|(title, body)| task::clean_title(&title).map(|title| (title, body)));
    let (title, body) = match parsed {
        Ok(parsed) => parsed,
        Err(e) => {
            return Err(tmp.kept(anyhow!("t.md invalid after edit: {e:#}; task not added")));
        }
    };
    let body = task::body_edges(&body);
    let body = (!body.is_empty()).then(|| body.to_string());
    Ok((tmp, title, body))
}

pub fn run(ctx: &mut Context, a: AddArgs, items: Option<Items>) -> Result<()> {
    let spec = checked(ctx, &a)?;
    super::warn_unknown_related(ctx, &spec.related, &[])?;
    let items = match items {
        Some(items) => items,
        // Nothing to wait for: the text is in the arguments.
        None => read(&a)?.0,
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
