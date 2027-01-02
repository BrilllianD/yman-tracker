use crate::cli::SyncArgs;
use crate::config::{Config, Scheme};
use crate::errors::MergePending;
use crate::ids;
use crate::repo::{Context, LOCAL, REMOTE, REMOTE_REF};
use crate::task;
use crate::transport::{self, PUSH_ATTEMPTS, PushResult, push};
use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn run(ctx: &mut Context, a: SyncArgs) -> Result<()> {
    if a.abort {
        return abort(ctx);
    }
    // Checked up front: git's own "'origin' does not appear to be a git
    // repository" would only surface as "fetch failed".
    if ctx.origin_url()?.is_none() {
        bail!("no \"origin\" remote; tasks are local only. Connect one: yman init --remote <url>");
    }
    if a.cont {
        return resume(ctx, a.no_push);
    }
    normal(ctx, a.no_push)
}

fn abort(ctx: &Context) -> Result<()> {
    if !ctx.merge_in_progress() {
        bail!("no merge in progress");
    }
    ctx.wt.ok(&["merge", "--abort"])?;
    forget_marked(ctx);
    println!("merge aborted");
    Ok(())
}

/// Finish a merge the user has resolved by hand.
fn resume(ctx: &mut Context, no_push: bool) -> Result<()> {
    if !ctx.merge_in_progress() {
        bail!("no merge in progress");
    }
    // A file counts as unresolved while it still carries markers. Staging is
    // ours to do — the message we printed told the user to edit and rerun,
    // not to run `git add`. The exception is a conflict git never marked up
    // (binary, modify/delete, a failed merge driver): with no markers to
    // remove, the file on disk is just ours, and taking it would drop theirs
    // without a word. That one stays unmerged until the user stages a side.
    let marked = read_marked(ctx);
    let mut still: Vec<String> = Vec::new();
    let mut unmarked: Vec<String> = Vec::new();
    for (f, stages) in unmerged_paths(ctx)? {
        if unresolved(ctx, &f)? {
            still.push(f);
        } else if needs_a_side(stages) && !marked.contains(&f) {
            unmarked.push(f.clone());
            still.push(f);
        }
    }
    if !still.is_empty() {
        let mut msg = format!("still unmerged: {}", still.join(", "));
        if !unmarked.is_empty() {
            msg.push_str(&format!(
                "; no markers to remove in {}, stage the version to keep: \
                 yman git checkout --ours|--theirs -- <file> && yman git add <file>",
                unmarked.join(", ")
            ));
        }
        return Err(MergePending::new(msg).into());
    }
    // `preflight` let us through with whatever config.toml the merge left;
    // a hand-resolution that does not load must not be committed and pushed.
    ctx.config = Some(Config::load(&ctx.ydir).map_err(|e| MergePending::new(format!("{e:#}")))?);
    // Staged into the merge commit itself, and before the checks, which
    // would otherwise read the left-behind folder as a duplicate id, or a
    // removed task's remnant as an unloadable task.
    let base = ctx
        .wt
        .merge_base("HEAD", "MERGE_HEAD")
        .map_err(still_pending)?;
    repair_merge(ctx, base.as_deref()).map_err(still_pending)?;
    check_resolved_tasks(ctx).map_err(still_pending)?;

    // What the merge brings in, counted before the commit makes it ours.
    let pulled = ctx.wt.count("HEAD..MERGE_HEAD").map_err(still_pending)?;
    let mut totals = Totals {
        pulled,
        ..Totals::default()
    };
    ctx.wt
        .ok(&["add", "-A"])
        .map(|_| ())
        .and_then(|()| ctx.wt.commit_merge())
        .map_err(still_pending)?;
    forget_marked(ctx);

    if !no_push {
        push_with_count(ctx, &mut totals)?;
    }
    summary(ctx, &totals, no_push)
}

/// Rejoin split folders, then drop removed tasks' remnants, staged into
/// the merge in progress. Both read their work off the disk and the
/// trees, so a rerun after a failure part-way finishes what is left.
fn repair_merge(ctx: &Context, base: Option<&str>) -> Result<()> {
    rejoin_split_folders(ctx, base)?;
    if let Some(base) = base {
        drop_deleted_remnants(ctx, base, "HEAD", "MERGE_HEAD")?;
    }
    Ok(())
}

/// A clean merge is left uncommitted so the repairs go into the merge
/// commit and the duplicate-id gate sees the final tree. Anything that
/// fails here leaves MERGE_HEAD in place: exit 3, and `--continue`
/// reruns every step.
fn finish_clean_merge(ctx: &mut Context, base: &str) -> Result<()> {
    // The merged config is what the next attempt's renumber and every later
    // command use, and one that does not load must not be committed and
    // pushed (the same rule as `resume`).
    Config::load(&ctx.ydir)
        .map(|cfg| ctx.config = Some(cfg))
        .and_then(|()| repair_merge(ctx, Some(base)))
        .and_then(|()| duplicate_ids_gate(ctx))
        .and_then(|()| ctx.wt.commit_merge())
        .map_err(still_pending)
}

/// Exit 3 for any failure while a merge is in progress: a plain error
/// would exit 1 and leave the user mid-merge with no hint how to leave.
fn still_pending(e: anyhow::Error) -> anyhow::Error {
    if e.downcast_ref::<MergePending>().is_some() {
        return e;
    }
    MergePending::new(format!(
        "{e:#}; the merge is still in progress; fix that, then: yman sync --continue  (or: yman sync --abort)"
    ))
    .into()
}

/// Every task folder the merge touched must load, and must not still carry
/// conflict markers.
fn check_resolved_tasks(ctx: &Context) -> Result<()> {
    // `-z` here and below: git quotes a path holding `"`, `\` or a control
    // character, and a quoted path names no folder.
    let changed = ctx
        .wt
        .out(&["diff", "--name-only", "-z", "HEAD", "MERGE_HEAD"])?;
    // A rename/rename conflict lists paths that exist in neither side's final
    // tree, so the unmerged list names folders the HEAD..MERGE_HEAD diff does
    // not.
    let unmerged = ctx
        .wt
        .out(&["diff", "--name-only", "-z", "--diff-filter=U"])?;
    let mut dirs: Vec<String> = Vec::new();
    for line in changed.split('\0').chain(unmerged.split('\0')) {
        if let Some((rel, _)) = task::task_path_of(line)
            && !dirs.contains(&rel)
        {
            dirs.push(rel);
        }
    }
    // Only what `scan` lists has to load: a person's directory may hold a
    // folder that is named like a task and is none.
    let tasks: HashSet<String> = task::task_dirs(&ctx.ydir)?
        .into_iter()
        .map(|(parent, name, _)| task::rel_of(parent.as_deref(), &name))
        .collect();
    for dir in dirs {
        let path = ctx.ydir.join(&dir);
        if !path.exists() {
            // Resolved by deleting the task; nothing left to validate.
            continue;
        }
        if let Some(file) = has_conflict_markers(&path)? {
            return Err(MergePending::new(format!(
                "conflict markers or invalid task in {dir}: {file} still has merge markers"
            ))
            .into());
        }
        if !tasks.contains(&dir) {
            continue;
        }
        if let Err(e) = task::load(&ctx.ydir, &path) {
            return Err(MergePending::new(format!(
                "conflict markers or invalid task in {dir}: {e:#}"
            ))
            .into());
        }
    }
    duplicate_ids_gate(ctx)
}

/// Closing one task to two different statuses on two clones is a rename/rename
/// conflict, and git resolves it by keeping *both* folders. Both load, so the
/// load check passes, and the merge would be committed and pushed with two
/// folders for one id — after which no command can touch that task again.
/// This is the only thing that catches it. (A split made through yman also
/// leaves markers in the kept `m.yml`, which the marker scan stops on first;
/// a hand `git mv` leaves none.)
fn duplicate_ids_gate(ctx: &Context) -> Result<()> {
    let mut seen: HashMap<String, String> = HashMap::new();
    for (parent, name, f) in task::task_dirs(&ctx.ydir)? {
        let rel = task::rel_of(parent.as_deref(), &name);
        if let Some(first) = seen.insert(f.id.clone(), rel.clone()) {
            return Err(MergePending::new(format!(
                "duplicate task id {}: {first}, {rel}; delete one folder, then: \
                 yman sync --continue",
                f.id
            ))
            .into());
        }
    }
    Ok(())
}

/// In the `.yman` worktree's private git dir: the unmerged files that carried
/// conflict markers when the merge stopped. A file on this list whose markers
/// are gone was resolved by hand; an unmerged file that is not on it never had
/// markers to remove.
const MARKED_FILE: &str = "YMAN_MARKED";

fn read_marked(ctx: &Context) -> HashSet<String> {
    std::fs::read_to_string(ctx.wt_gitdir().join(MARKED_FILE))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

fn forget_marked(ctx: &Context) {
    let _ = std::fs::remove_file(ctx.wt_gitdir().join(MARKED_FILE));
}

/// Unmerged paths, in index order, with which of stages 1 (base), 2 (ours)
/// and 3 (theirs) each one holds.
fn unmerged_paths(ctx: &Context) -> Result<Vec<(String, [bool; 3])>> {
    let out = ctx.wt.out(&["ls-files", "-u", "-z"])?;
    let mut paths: Vec<(String, [bool; 3])> = Vec::new();
    // `<mode> <hash> <stage>\t<path>`, NUL-terminated.
    for entry in out.split('\0').filter(|e| !e.is_empty()) {
        let Some((head, path)) = entry.split_once('\t') else {
            continue;
        };
        let stage = match head.rsplit(' ').next() {
            Some("1") => 0,
            Some("2") => 1,
            Some("3") => 2,
            _ => continue,
        };
        match paths.last_mut() {
            Some((p, stages)) if p == path => stages[stage] = true,
            _ => {
                let mut stages = [false; 3];
                stages[stage] = true;
                paths.push((path.to_string(), stages));
            }
        }
    }
    Ok(paths)
}

/// Both sides changed the content (stages 2 and 3), or one side changed what
/// the other deleted (base plus exactly one side). Either way the file on
/// disk is one side's version and the other is lost unless someone picks.
/// A rename conflict's paths hold one side and no base, and are settled by
/// the folder checks instead.
fn needs_a_side([base, ours, theirs]: [bool; 3]) -> bool {
    (ours && theirs) || (base && ours != theirs)
}

fn file_has_markers(path: &std::path::Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false; // binary attachment, or gone because the user deleted it
    };
    text.lines().any(is_marker)
}

/// Markers left in an unmerged file, or a separator its sides never had.
/// The three stage reads happen only when the file has a bare `=======`.
fn unresolved(ctx: &Context, f: &str) -> Result<bool> {
    let Ok(text) = std::fs::read_to_string(ctx.ydir.join(f)) else {
        return Ok(false); // binary, or deleted by the user
    };
    if text.lines().any(is_marker) {
        return Ok(true);
    }
    if separator_lines(&text) == 0 {
        return Ok(false);
    }
    // Bare separators in stages 1 (base), 2 (ours) and 3 (theirs); a stage a
    // side deleted counts as none.
    let mut stages = [0; 3];
    for (n, count) in stages.iter_mut().enumerate() {
        let out = ctx
            .wt
            .run(&["cat-file", "blob", &format!(":{}:{f}", n + 1)])?;
        if out.ok() {
            *count = separator_lines(&out.stdout);
        }
    }
    Ok(leftover_separator(&text, stages))
}

fn separator_lines(text: &str) -> usize {
    text.lines().filter(|l| *l == "=======").count()
}

/// An unmerged file whose markers were removed by hand still has a
/// forgotten separator when it holds more bare `=======` lines than a merge
/// of the sides' own could: those of ours plus theirs, minus the ones both
/// inherited from the base (counted twice otherwise), and never fewer than
/// either side alone. Every other one is content.
fn leftover_separator(text: &str, [base, ours, theirs]: [usize; 3]) -> bool {
    let allowed = (ours + theirs).saturating_sub(base).max(ours).max(theirs);
    separator_lines(text) > allowed
}

/// A line only a conflict writes. A bare `=======` is not one: a setext
/// heading or a pasted separator is ordinary content; see
/// `leftover_separator`. `|||||||` opens the base section
/// `merge.conflictStyle=diff3` and `zdiff3` write.
fn is_marker(l: &str) -> bool {
    l.starts_with("<<<<<<< ")
        || l.starts_with(">>>>>>> ")
        || l == "|||||||"
        || l.starts_with("||||||| ")
}

fn has_conflict_markers(dir: &std::path::Path) -> Result<Option<String>> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        // `file_type` does not follow symlinks, and a symlink is skipped:
        // git stores its target, not a file to scan, and `is_dir` would
        // follow a committed `f/loop -> ..` forever.
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if let Some(found) = has_conflict_markers(&path)? {
                return Ok(Some(found));
            }
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue; // binary attachment
        };
        if text.lines().any(is_marker) {
            return Ok(Some(
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ));
        }
    }
    Ok(None)
}

#[derive(Default)]
struct Totals {
    pulled: usize,
    pushed: usize,
    renumbered: usize,
}

fn normal(ctx: &mut Context, no_push: bool) -> Result<()> {
    if ctx.merge_in_progress() {
        return Err(MergePending::new(
            "merge in progress; resolve then: yman sync --continue  (or --abort)",
        )
        .into());
    }

    snapshot_dirty(ctx)?;

    let mut totals = Totals::default();
    let mut attempt = 0;
    loop {
        attempt += 1;
        let pulled = pull(ctx, "fetch failed")?;
        totals.pulled += pulled.commits;
        totals.renumbered += pulled.renumbered.len();

        if no_push {
            break;
        }
        let before_push = ctx.main.rev_parse(REMOTE)?;
        match push(ctx)? {
            PushResult::Ok(after) | PushResult::UpToDate(after) => {
                totals.pushed += match before_push {
                    Some(before) => ctx.main.count(&format!("{before}..{after}"))?,
                    None => ctx.main.count(&after)?,
                };
                break;
            }
            PushResult::Rejected => {
                if attempt >= PUSH_ATTEMPTS {
                    bail!("origin keeps moving; retry yman sync");
                }
            }
        }
    }

    summary(ctx, &totals, no_push)
}

/// What one [`pull`] brought in.
#[derive(Default)]
pub(super) struct Pulled {
    commits: usize,
    /// Local tasks that moved to a new id, as `(old, new)`.
    pub renumbered: Vec<(String, String)>,
}

/// Fetch, then fast-forward or merge what origin has. The caller has checked
/// that no merge is in progress and called [`snapshot_dirty`]. A conflict
/// leaves the merge in progress and returns `MergePending`.
pub(super) fn pull(ctx: &mut Context, failure_msg: &str) -> Result<Pulled> {
    let mut pulled = Pulled::default();
    transport::fetch(ctx, failure_msg)?;

    // Read once: every later step names this sha, never `REMOTE`, so a
    // `git fetch` running alongside (the refspec `init` appends) cannot
    // bring in ids the renumber never saw.
    let Some(remote) = ctx.main.rev_parse(REMOTE)? else {
        return Ok(pulled);
    };
    let local = ctx.main.rev_parse(LOCAL)?.unwrap_or_default();
    let Some(base) = ctx.main.merge_base(LOCAL, &remote)? else {
        bail!(
            "task history unrelated to origin {REMOTE_REF}; re-init from remote:  rm -rf .yman && git update-ref -d {LOCAL} && yman init"
        );
    };
    if base != remote {
        pulled.commits = ctx.main.count(&format!("{base}..{remote}"))?;
        if base == local {
            ctx.wt.ok(&["merge", "-q", "--ff-only", &remote])?;
            ctx.reload_config()?;
        } else {
            pulled.renumbered = renumber_collisions(ctx, &base, &remote)?;
            merge_remote(ctx, &remote)?;
            finish_clean_merge(ctx, &base)?;
        }
    }
    Ok(pulled)
}

/// Uncommitted edits (hand-edited files, a half-finished `yman edit`) are
/// committed as they are rather than silently merged over.
pub(super) fn snapshot_dirty(ctx: &Context) -> Result<()> {
    let n = ctx.wt.dirty_count()?;
    if n == 0 {
        return Ok(());
    }
    ctx.wt.ok(&["add", "-A"])?;
    ctx.wt.commit("yman: snapshot local changes")?;
    println!("snapshotted {n} local change(s)");
    Ok(())
}

/// Merge `remote` (a pinned sha) without committing: on success the merge is
/// staged and `MERGE_HEAD` exists, so the repairs go into the merge commit.
fn merge_remote(ctx: &Context, remote: &str) -> Result<()> {
    // A retitle or a close moves a task's whole folder. A file the other side
    // added under the old folder — a first comment's `d.md`, an attachment —
    // belongs in the new one, and git's default for that is to stop and ask.
    let out = ctx.wt.run(&[
        "-c",
        "merge.directoryRenames=true",
        "merge",
        "--no-commit",
        "--no-ff",
        "--no-edit",
        "--no-verify",
        "-m",
        &format!("yman: merge origin {REMOTE_REF}"),
        remote,
    ])?;
    if out.ok() {
        return Ok(());
    }
    if ctx.merge_in_progress() {
        // A merge driver that could not run says why only here (`sh: ...:
        // not found`), and nothing else would tell the user.
        eprint!("{}", out.stderr);
        // The merge is stopped; whatever fails now must still exit 3, or the
        // user is left mid-merge with no hint how to leave it.
        let n = report_stopped_merge(ctx).map_err(|e| {
            MergePending::new(format!(
                "merge stopped with conflicts, but yman could not list them: {e:#}; resolve then: yman sync --continue  (or: yman sync --abort)"
            ))
        })?;
        return Err(MergePending::new(format!(
            "conflicts in {n} file(s); edit them, remove markers, then: yman sync --continue  (or: yman sync --abort)"
        ))
        .into());
    }
    eprint!("{}", out.stderr);
    bail!("merge failed")
}

/// List the unmerged files, remember which ones git marked up, and name split
/// closes. Returns the number of unmerged files.
fn report_stopped_merge(ctx: &Context) -> Result<usize> {
    let files = unmerged_paths(ctx)?;
    eprintln!("note: unmerged files:");
    let mut marked = String::new();
    for (f, stages) in &files {
        if file_has_markers(&ctx.ydir.join(f)) {
            marked.push_str(f);
            marked.push('\n');
            eprintln!("  {f}");
        } else if needs_a_side(*stages) {
            eprintln!(
                "  {f}  (no conflict markers: binary, modify/delete, or the merge driver failed)"
            );
        } else {
            eprintln!("  {f}");
        }
    }
    let path = ctx.wt_gitdir().join(MARKED_FILE);
    std::fs::write(&path, marked).with_context(|| format!("cannot write {}", path.display()))?;
    report_split_closes(ctx)?;
    Ok(files.len())
}

/// Name the two folders when a task was closed to a different status on each
/// side. The unmerged list alone is baffling here: it includes the task's old
/// path, which no longer exists on disk, and says nothing about the two folders
/// that now do.
///
/// Only folders that carry the task (`m.yml`) under two different closed
/// statuses count. A stopped merge can also leave a file the other side added
/// under a folder this side retitled or closed; that remnant has no `m.yml`,
/// `rejoin_split_folders` moves it once the merge goes through, and calling it
/// a split close would point at a fix that does not apply.
fn report_split_closes(ctx: &Context) -> Result<()> {
    let cfg = ctx.config();
    let mut seen: HashMap<String, (String, String)> = HashMap::new();
    for (parent, name, folder) in task::task_dirs(&ctx.ydir)? {
        let Some(status) = parent.filter(|s| cfg.is_terminal(s)) else {
            continue;
        };
        let rel = task::rel_of(Some(&status), &name);
        if !ctx.ydir.join(&rel).join(task::META_FILE).exists() {
            continue;
        }
        match seen.get(&folder.id) {
            Some((first_status, first)) if *first_status != status => eprintln!(
                "note: task {} was closed to two different statuses; keep one of {first}, {rel}",
                folder.id
            ),
            Some(_) => {}
            None => {
                seen.insert(folder.id, (status, rel));
            }
        }
    }
    Ok(())
}

/// Where `scan` put a folder a merge repair works on.
#[derive(Clone, Copy, PartialEq)]
enum Found {
    Task,
    Shadowed,
    Bare,
}

/// The folders the two merge repairs work on, as path, id and kind: the
/// tasks and, when there is a merge base to prove anything against, the
/// shadowed folders and those bare ones whose `m.yml` the base had. Asks git
/// only when a bare folder exists.
fn repair_dirs(ctx: &Context, base: Option<&str>) -> Result<Vec<(String, String, Found)>> {
    let folder = |(parent, name, folder): task::TaskDir, found| {
        (task::rel_of(parent.as_deref(), &name), folder.id, found)
    };
    let scan = task::scan(&ctx.ydir)?;
    let mut dirs: Vec<_> = scan
        .tasks
        .into_iter()
        .map(|dir| folder(dir, Found::Task))
        .collect();
    let Some(base) = base else {
        return Ok(dirs);
    };
    dirs.extend(
        scan.shadowed
            .into_iter()
            .map(|(dir, _)| folder(dir, Found::Shadowed)),
    );
    for dir in scan.bare {
        let dir = folder(dir, Found::Bare);
        if base_meta(ctx, base, &dir.0)?.is_some() {
            dirs.push(dir);
        }
    }
    Ok(dirs)
}

/// The text of a blob, or `None` when `spec` names none.
fn blob(ctx: &Context, spec: &str) -> Result<Option<String>> {
    let out = ctx.wt.run(&["cat-file", "blob", spec])?;
    Ok(out.ok().then_some(out.stdout))
}

/// The `m.yml` that `base` had in the folder `rel`.
fn base_meta(ctx: &Context, base: &str, rel: &str) -> Result<Option<String>> {
    blob(ctx, &format!("{base}:{rel}/{}", task::META_FILE))
}

/// When the task an `m.yml` describes was created. With the id it tells one
/// task from another: 0.16.0 handed an id out twice, and `created` is a
/// required field that a merge keeps. `None` for a file that does not parse.
fn created(yml: &str) -> Option<DateTime<Utc>> {
    crate::yml::parse(yml).ok().map(|meta| meta.created)
}

/// Did the task in `old` move to `live`, a folder of the same id? The base had
/// its `m.yml` in `old` and none in `live`, and both describe one task.
fn moved_to(ctx: &Context, base: Option<&str>, old: &str, live: &str) -> Result<bool> {
    let Some(base) = base else {
        return Ok(false);
    };
    let Some(was) = base_meta(ctx, base, old)? else {
        return Ok(false);
    };
    if base_meta(ctx, base, live)?.is_some() {
        return Ok(false);
    }
    let now = std::fs::read_to_string(ctx.ydir.join(live).join(task::META_FILE))?;
    Ok(created(&was).is_some_and(|c| created(&now) == Some(c)))
}

/// Git carries a file the other side added under a folder this side moved —
/// a retitle, a close — only when something was also added directly in that
/// folder. An attachment on its own is `f/<name>`, one level down, and stays
/// behind under the old name, in a folder with no `m.yml`: the task is split
/// in two and the merge reports success. Move whatever was left behind into
/// the folder that carries the task, staged into the merge in progress. A
/// file the live folder already has is not moved over it; once every other
/// file has moved, that collision stops the merge (exit 3), because the old
/// folder would otherwise be published beside the live one.
///
/// An id does not identify a task, so a shadowed or bare folder is joined
/// only when [`moved_to`] proves the two are one task. A shadowed folder
/// takes the files only when no other folder of the id has an `m.yml`.
fn rejoin_split_folders(ctx: &Context, base: Option<&str>) -> Result<()> {
    let mut by_id: HashMap<String, Vec<(String, Found)>> = HashMap::new();
    for (rel, id, found) in repair_dirs(ctx, base)? {
        by_id.entry(id).or_default().push((rel, found));
    }
    let mut ids: Vec<&String> = by_id.keys().collect();
    ids.sort_by(|a, b| task::cmp_id(a, b));
    // (id, old, live), one per folder that kept a file back.
    let mut blocked: Vec<(&String, &String, &String)> = Vec::new();
    for id in ids {
        let (mut live, left): (Vec<&(String, Found)>, Vec<_>) = by_id[id]
            .iter()
            .partition(|(rel, _)| ctx.ydir.join(rel).join(task::META_FILE).exists());
        if live.iter().any(|(_, found)| *found != Found::Shadowed) {
            live.retain(|(_, found)| *found != Found::Shadowed);
        }
        for (old, old_found) in left {
            let mut to: Vec<&String> = Vec::new();
            for (rel, found) in &live {
                let ordinary = *old_found == Found::Task && *found == Found::Task;
                if ordinary || moved_to(ctx, base, old, rel)? {
                    to.push(rel);
                }
            }
            // Two folders that both carry a task are a real conflict, and
            // `duplicate_ids_gate` is what speaks up about it.
            let [live] = to[..] else {
                continue;
            };
            let files = ctx.wt.out(&["ls-files", "-z", "--", old])?;
            let mut n = 0;
            let mut kept_back = false;
            for file in files.split('\0').filter(|l| !l.is_empty()) {
                let Some(sub) = file.strip_prefix(old.as_str()) else {
                    continue;
                };
                // Under `--continue` the user may have deleted it by hand;
                // `add -A` stages that.
                if ctx.ydir.join(file).symlink_metadata().is_err() {
                    continue;
                }
                let dest = format!("{live}{sub}");
                if ctx.ydir.join(&dest).exists() {
                    eprintln!("warning: {file} not moved; {dest} already exists");
                    kept_back = true;
                    continue;
                }
                if let Some(dir) = ctx.ydir.join(&dest).parent() {
                    std::fs::create_dir_all(dir)?;
                }
                ctx.wt.ok(&["mv", "--", file, &dest])?;
                n += 1;
            }
            // `git mv` leaves the emptied directories behind.
            for dir in [ctx.ydir.join(old).join(task::FILES_DIR), ctx.ydir.join(old)] {
                let _ = std::fs::remove_dir(dir);
            }
            if n > 0 {
                eprintln!("note: moved {n} file(s) left under {old} into {live}");
            }
            if kept_back {
                blocked.push((id, old, live));
            }
        }
    }
    blocked.sort_by(|a, b| a.1.cmp(b.1));
    if let Some((id, old, live)) = blocked.first() {
        return Err(MergePending::new(format!(
            "task {id} is split: {old} holds file(s) {live} already has; keep one copy of each in {live}, delete {old}, then: yman sync --continue  (or: yman sync --abort)"
        ))
        .into());
    }
    Ok(())
}

/// A task removed on one side while the other added a file to it — a first
/// comment's `d.md`, an attachment — merges cleanly: git sees a delete and an
/// unrelated add. What is left is a folder with neither `t.md` nor `m.yml`,
/// which no command can load. The removal wins, as it does inside `m.yml`
/// ("removed on one side goes"), and ids are never reused, so the files go
/// too, each with a note. Only a folder whose task the base had and one side
/// dropped qualifies; a folder broken by hand is left alone. Staged, not
/// committed. Costs no git process unless such a folder exists.
///
/// The folder's task is the one whose `m.yml` the base had in it. Where the
/// base had none, it is any task of that id, and all of them must be gone.
fn drop_deleted_remnants(ctx: &Context, base: &str, ours: &str, theirs: &str) -> Result<usize> {
    let mut remnants: Vec<(String, String)> = Vec::new();
    for (rel, id, _) in repair_dirs(ctx, Some(base))? {
        let dir = ctx.ydir.join(&rel);
        if !dir.join(task::MD_FILE).exists() && !dir.join(task::META_FILE).exists() {
            remnants.push((rel, id));
        }
    }
    if remnants.is_empty() {
        return Ok(0);
    }
    let base_tasks = tree_tasks(ctx, base)?;
    let our_tasks = tree_tasks(ctx, ours)?;
    let their_tasks = tree_tasks(ctx, theirs)?;
    let mut dropped = 0;
    'remnants: for (rel, id) in remnants {
        // `None` stands for a task the base held without an `m.yml`.
        let mut wanted: Vec<Option<DateTime<Utc>>> = Vec::new();
        if let Some(yml) = base_meta(ctx, base, &rel)? {
            let Some(c) = created(&yml) else {
                continue;
            };
            wanted.push(Some(c));
        } else {
            for t in base_tasks.iter().filter(|t| t.id == id) {
                let Some(oid) = &t.meta else {
                    wanted.push(None);
                    continue;
                };
                // Not known to be gone, so nothing is deleted.
                let Some(c) = blob(ctx, oid)?.and_then(|yml| created(&yml)) else {
                    continue 'remnants;
                };
                wanted.push(Some(c));
            }
        }
        if wanted.is_empty() {
            continue;
        }
        for task_created in wanted {
            if still_has(ctx, &our_tasks, &id, task_created)?
                && still_has(ctx, &their_tasks, &id, task_created)?
            {
                continue 'remnants;
            }
        }
        let files = ctx.wt.out(&["ls-files", "-s", "-z", "--", &rel])?;
        let n = files.split('\0').filter(|l| !l.is_empty()).count();
        if n > 0 && !only_merged_in(ctx, &rel, &files, [base, ours, theirs])? {
            return Err(MergePending::new(format!(
                "{rel} holds file(s) that are in no commit or that you staged by hand; \
                 delete {rel} to let the removal of task {id} win, then: \
                 yman sync --continue  (or: yman sync --abort)"
            ))
            .into());
        }
        // `yman rm` leaves ignored and untracked files behind (`*.swp`, a note
        // dropped in by hand), so the folder can outlive the task with nothing
        // tracked in it. `git rm` would fail on that pathspec, and there is
        // nothing for it to do, nor anything the other side lost to report.
        if n > 0 {
            // `-f`: the merge staged the other side's new files, and plain
            // `git rm` refuses a file whose index entry differs from HEAD.
            ctx.wt.ok(&["rm", "-r", "-q", "-f", "--", &rel])?;
        }
        // `git rm` leaves the emptied directories; anything untracked stays.
        let dir = ctx.ydir.join(&rel);
        for d in [dir.join(task::FILES_DIR), dir] {
            let _ = std::fs::remove_dir(d);
        }
        if n == 0 {
            continue;
        }
        eprintln!(
            "note: dropped {rel}: task {id} was removed on one side; {n} file(s) added on the other are gone"
        );
        dropped += 1;
    }
    Ok(dropped)
}

/// Is everything tracked under `rel` something the merge itself staged, so
/// that `git rm -f` loses nothing? That is a file the base never had (not a
/// modify/delete conflict the user settled by keeping it), whose index entry
/// is exactly one side's blob (not hand-resolved content) and whose worktree
/// copy matches the index (no edit in no commit). `staged` is the
/// `ls-files -s` listing of `rel`.
fn only_merged_in(ctx: &Context, rel: &str, staged: &str, revs: [&str; 3]) -> Result<bool> {
    let [base, ours, theirs] = revs;
    if !ctx.wt.run(&["diff", "--quiet", "--", rel])?.ok() {
        return Ok(false);
    }
    for line in staged.split('\0').filter(|l| !l.is_empty()) {
        let Some((meta, path)) = line.split_once('\t') else {
            return Ok(false);
        };
        let mut f = meta.split_whitespace();
        let (_mode, oid, stage) = (f.next(), f.next().unwrap_or(""), f.next());
        if stage != Some("0") || ctx.wt.rev_parse(&format!("{base}:{path}"))?.is_some() {
            return Ok(false);
        }
        let ours_oid = ctx.wt.rev_parse(&format!("{ours}:{path}"))?;
        let theirs_oid = ctx.wt.rev_parse(&format!("{theirs}:{path}"))?;
        if ours_oid.as_deref() != Some(oid) && theirs_oid.as_deref() != Some(oid) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A task folder of a commit.
struct TreeTask {
    id: String,
    /// The blob of its `m.yml`.
    meta: Option<String>,
    /// Does it hold a `t.md`?
    md: bool,
}

/// Every task folder in `rev`'s tree, by the rules of [`task::scan`]. Reads a
/// file only for a folder under a dot directory.
fn tree_tasks(ctx: &Context, rev: &str) -> Result<Vec<TreeTask>> {
    let tree = ctx.wt.out(&["ls-tree", "-r", "-z", rev])?;
    let mut folders: BTreeMap<String, TreeTask> = BTreeMap::new();
    // `<mode> <type> <oid>\t<path>`, NUL-terminated.
    for entry in tree.split('\0') {
        let Some((head, path)) = entry.split_once('\t') else {
            continue;
        };
        let Some((rel, f)) = task::task_path_of(path) else {
            continue;
        };
        let file = path[rel.len()..].trim_start_matches('/');
        let folder = folders.entry(rel.clone()).or_insert(TreeTask {
            id: f.id,
            meta: None,
            md: false,
        });
        if file == task::META_FILE {
            folder.meta = head.rsplit(' ').next().map(str::to_string);
        } else if file == task::MD_FILE {
            folder.md = true;
        }
    }
    let mut tasks = Vec::new();
    for (rel, folder) in folders {
        let dir = rel.rsplit_once('/').map(|(up, _)| up);
        let read = || blob(ctx, folder.meta.as_deref()?).ok().flatten();
        if task::counts_as_task(dir, folder.meta.is_some(), read) {
            tasks.push(folder);
        }
    }
    Ok(tasks)
}

/// Does a side still have the task `id` created at `wanted`, in any folder?
/// An `m.yml` that does not parse, and a folder with a `t.md` and no `m.yml`,
/// count as the task: nothing is deleted on a guess. With no `wanted` the id
/// is all there is to go by.
fn still_has(
    ctx: &Context,
    side: &[TreeTask],
    id: &str,
    wanted: Option<DateTime<Utc>>,
) -> Result<bool> {
    for t in side.iter().filter(|t| t.id == id) {
        let Some(wanted) = wanted else {
            return Ok(true);
        };
        let has = match &t.meta {
            Some(oid) => blob(ctx, oid)?
                .and_then(|yml| created(&yml))
                .is_none_or(|c| c == wanted),
            None => t.md,
        };
        if has {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Every task id in `rev`'s tree.
fn tree_ids(ctx: &Context, rev: &str) -> Result<HashSet<String>> {
    Ok(tree_tasks(ctx, rev)?.into_iter().map(|t| t.id).collect())
}

/// Two people offline with the same id scheme will mint the same id. Ours
/// moves, because theirs is already published. Returns the `(old, new)` moves.
fn renumber_collisions(
    ctx: &mut Context,
    base: &str,
    remote: &str,
) -> Result<Vec<(String, String)>> {
    // A candidate is a task *created* here since the base: an id that the
    // local side has and the base did not. Reading that off the trees is the
    // whole point. The earlier version asked `git diff --diff-filter=A -M`
    // which `t.md` files had appeared, and that answer depends on git's
    // rename scoring: a retitle is a `git mv` plus a rewritten first line of a
    // short file, which scores well under the default 50% threshold, so the
    // pair read as a delete plus an add and the task looked new. Its own id
    // was then "taken on origin" — by itself — and sync renumbered it. The id
    // is in the folder name at both ends, so comparing id sets settles it
    // without consulting the rename detector at all.
    let base_ids = tree_ids(ctx, base)?;
    let remote_ids = tree_ids(ctx, remote)?;

    // A tree also holds folders `find` does not see, such as a shadowed one;
    // those are nobody's task to move.
    let here = ids::fs_ids(&ctx.ydir)?;
    let mut colliding: Vec<String> = tree_ids(ctx, LOCAL)?
        .into_iter()
        .filter(|id| !base_ids.contains(id) && remote_ids.contains(id) && here.contains(id))
        .collect();
    if colliding.is_empty() {
        return Ok(Vec::new());
    }
    colliding.sort_by(|a, b| task::cmp_id(a, b));

    let mut taken: HashSet<String> = here;
    taken.extend(remote_ids.iter().cloned());
    taken.extend(ids::assigned_in(ctx, &[LOCAL, remote])?);

    // Plan first: every lookup that can fail (a task that does not load, an
    // exhausted id space) fails here, before the first `git mv`.
    let scheme = ctx.config().ids.scheme;
    let mut plan: Vec<(task::Task, String)> = Vec::new();
    for old in &colliding {
        let t = task::find(&ctx.ydir, old)?;
        let prefix = match scheme {
            Scheme::Author => ids::prefix_of(old).map(|p| p.to_string()),
            _ => None,
        };
        let new = ids::next_free(scheme, ctx.config(), prefix.as_deref(), &taken)?;
        taken.insert(new.clone());
        plan.push((t, new));
    }

    // Then apply. `snapshot_dirty` committed every user file before this, so
    // HEAD is a complete restore point: a failure part-way (a write refused,
    // a `git mv` that fails) resets to it instead of leaving half a renumber
    // for the next snapshot to commit.
    let moves = match apply_renumber(ctx, plan) {
        Ok(moves) => moves,
        Err(e) => {
            let reset = ctx.wt.run(&["reset", "-q", "--hard", "HEAD"])?;
            // `git mv` leaves the new folder behind once the index forgets
            // it; without `-x`, so ignored files survive.
            let clean = ctx.wt.run(&["clean", "-q", "-f", "-d"])?;
            if !reset.ok() || !clean.ok() {
                return Err(e.context(
                    "renumber aborted; restoring .yman failed too, see: yman git status",
                ));
            }
            return Err(e.context("renumber aborted; .yman restored"));
        }
    };
    for (old, new) in &moves {
        println!("renumbered {old} -> {new}  (id taken on origin)");
    }
    Ok(moves)
}

/// The writing half of `renumber_collisions`: move each folder, rewrite its
/// `m.yml` and every `related` that named it, and commit the batch.
fn apply_renumber(ctx: &Context, plan: Vec<(task::Task, String)>) -> Result<Vec<(String, String)>> {
    let mut moves: Vec<(String, String)> = Vec::new();
    for (mut t, new) in plan {
        let old = t.id().to_string();
        let old_rel = t.rel();
        t.folder.id = new.clone();
        t.relocate(Some(&ctx.wt), &old_rel)?;
        let new_rel = t.rel();
        t.touch();
        t.write_meta()
            .map_err(|e| e.context(format!("cannot write {new_rel}/{}", task::META_FILE)))?;
        ctx.wt.ok(&["add", "--", &new_rel])?;
        moves.push((old, new));
    }

    let rewritten = rewrite_related(ctx, &moves)?;
    ctx.wt.commit(&ids::renumber_subject(&moves))?;
    if rewritten > 0 {
        eprintln!("note: rewrote {rewritten} reference(s) to renumbered ids");
    }
    Ok(moves)
}

/// Point every `related:` entry that named a renumbered id at its new one.
/// Staged but not committed: the caller commits it together with the `git mv`
/// batch, so a failure in between cannot leave half a renumber on the ref.
fn rewrite_related(ctx: &Context, moves: &[(String, String)]) -> Result<usize> {
    let mut rewritten = 0;
    for entry in task::list(&ctx.ydir)? {
        // A folder that does not load is left alone; rewriting it would mean
        // parsing what we already failed to parse.
        let task::Entry::Task(mut t) = entry else {
            continue;
        };
        let mut related: Vec<String> = Vec::with_capacity(t.meta.related.len());
        let mut hits = 0;
        for id in &t.meta.related {
            let mapped = match moves.iter().find(|(old, _)| old == id) {
                Some((_, new)) => {
                    hits += 1;
                    new.clone()
                }
                None => id.clone(),
            };
            // A task related to both ids of a collision pair keeps one entry.
            if !related.contains(&mapped) {
                related.push(mapped);
            }
        }
        if hits == 0 {
            continue;
        }
        t.meta.related = related;
        t.touch();
        t.write_meta()?;
        let rel = t.rel();
        ctx.wt.ok(&["add", "--", &rel])?;
        rewritten += hits;
    }
    Ok(rewritten)
}

fn push_with_count(ctx: &Context, totals: &mut Totals) -> Result<()> {
    let before = ctx.main.rev_parse(REMOTE)?;
    match push(ctx)? {
        PushResult::Rejected => {
            bail!("origin moved while finishing the merge; run: yman sync")
        }
        PushResult::Ok(after) | PushResult::UpToDate(after) => {
            totals.pushed = match before {
                Some(before) => ctx.main.count(&format!("{before}..{after}"))?,
                None => ctx.main.count(&after)?,
            };
            Ok(())
        }
    }
}

fn summary(ctx: &Context, totals: &Totals, no_push: bool) -> Result<()> {
    let head = ctx
        .main
        .out(&["rev-parse", "--short", LOCAL])
        .unwrap_or_default();
    let pushed = if no_push { 0 } else { totals.pushed };
    println!(
        "synced  pulled {}, pushed {}, renumbered {}   {LOCAL} @ {head}",
        totals.pulled, pushed, totals.renumbered
    );
    if !no_push && totals.pushed > 0 {
        poke_mirror(ctx);
    }
    Ok(())
}

/// Tell the mirroring server to fetch early, after a sync that pushed. The
/// `()` return type is on purpose: a poke failure must never change `sync`'s
/// exit code, which git-mode scripts depend on (git-mirror §5).
pub(super) fn poke_mirror(ctx: &Context) {
    let Some(url) = ctx
        .config
        .as_ref()
        .and_then(|c| c.mirror_poke_url.as_deref())
    else {
        return;
    };
    #[cfg(feature = "cloud")]
    {
        if let Err(e) = crate::cloud::poke(url) {
            eprintln!("warning: cannot poke {url}: {e:#}");
        }
    }
    // No HTTP client in this build: the key is read and ignored (git-mirror §5).
    #[cfg(not(feature = "cloud"))]
    let _ = url;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_separator_is_not_a_marker() {
        assert!(!is_marker("======="));
        assert!(is_marker("<<<<<<< HEAD"));
        assert!(leftover_separator("a\n=======\nb\n", [0, 0, 0]));
        assert!(!leftover_separator("Summary\n=======\n", [0, 1, 0]));
        assert!(leftover_separator("x\n=======\ny\n=======\n", [0, 1, 0]));
        // A heading both sides inherited is one separator, not two.
        let shared = "Summary\n=======\nx\n=======\ny\n";
        assert!(leftover_separator(shared, [1, 1, 1]));
        assert!(!leftover_separator("Summary\n=======\nx\n", [1, 1, 1]));
        // A side's own new heading is allowed on top of the shared one.
        assert!(!leftover_separator(shared, [1, 2, 1]));
    }

    #[test]
    fn is_marker_knows_the_diff3_base_line() {
        assert!(is_marker("||||||| 66a9ddb"));
        assert!(is_marker("|||||||"));
        assert!(!is_marker("|| x"));
    }
}
