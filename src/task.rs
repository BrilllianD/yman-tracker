//! Task folders: the on-disk representation and everything that reads or
//! rewrites it. The folder *name* is the source of truth for priority and id;
//! `m.yml` never repeats them.

use anyhow::{Result, bail};
use chrono::{DateTime, Timelike, Utc};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const MD_FILE: &str = "t.md";
pub const META_FILE: &str = "m.yml";
pub const DISCUSSION_FILE: &str = "d.md";
pub const DECISIONS_FILE: &str = "decisions.md";
pub const FILES_DIR: &str = "f";

/// Timestamps are RFC 3339, UTC, second precision.
pub fn now() -> DateTime<Utc> {
    Utc::now()
        .with_nanosecond(0)
        .expect("0 is always a valid nanosecond")
}

pub fn format_ts(ts: &DateTime<Utc>) -> String {
    ts.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub status: String,
    pub tags: Vec<String>,
    pub assignee: Option<String>,
    pub created: DateTime<Utc>,
    pub updated: DateTime<Utc>,
    /// When the task last entered a terminal status; stamped by `set::apply`
    /// and `add`. Only meaningful while the status is terminal: a stored value
    /// on an open task is ignored and dropped by the next `set`. See the
    /// `closed_at` contract (rules 3, 4, 7).
    pub closed: Option<DateTime<Utc>>,
    pub attachments: Vec<Attachment>,
    pub links: Vec<String>,
    pub related: Vec<String>,
    /// The `type` key; `None` when the file has none. Read it through
    /// [`Meta::task_type`], which also knows the legacy `epic` tag.
    pub kind: Option<TaskType>,
    /// Top-level keys the reader does not know, in the order they were read.
    pub unknown: Vec<Unknown>,
}

/// A top-level `m.yml` key this yman does not know, kept verbatim so that a
/// rewrite by an older binary — or by a person — does not destroy it.
///
/// Invariant, upheld by `yml::parse`, the only producer: `text` starts with
/// the column-zero `key: …` line, every later line is blank or indented or a
/// sequence item, the last line is not blank, and every line ends with `\n`.
/// That is exactly what the reader hands back on the next parse, which is what
/// makes `parse(render(m)) == m` hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Unknown {
    /// Unquoted; used only to collapse a repeated key.
    pub key: String,
    pub text: String,
}

/// How attachment names compare: ignoring case, because `a.png` and `A.png` are one
/// file on macOS and Windows. `attach`, `detach` and the `m.yml` merge driver all use it.
pub fn fold_name(name: &str) -> String {
    name.to_lowercase()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    /// Relative to the task folder, always `f/<name>`: the reader derives it
    /// from `name`, so `name` is the identity.
    pub path: String,
    pub name: String,
    pub added: DateTime<Utc>,
    pub by: String,
}

impl Meta {
    pub fn new(status: impl Into<String>, tags: Vec<String>) -> Meta {
        let ts = now();
        Meta {
            status: status.into(),
            tags,
            assignee: None,
            created: ts,
            updated: ts,
            closed: None,
            attachments: Vec::new(),
            links: Vec::new(),
            related: Vec::new(),
            kind: None,
            unknown: Vec::new(),
        }
    }

    /// The one read rule: the key if present; else `epic` when a tag folds to
    /// `epic` (legacy); else `feature`. With the key present the tag `epic`
    /// is an ordinary tag.
    pub fn task_type(&self) -> TaskType {
        match self.kind {
            Some(k) => k,
            None if self.tags.iter().any(|t| crate::tags::fold(t) == "epic") => TaskType::Epic,
            None => TaskType::Feature,
        }
    }

    /// Set the type. A task without the key also loses its `epic` tags: the
    /// marker moves into the field.
    pub fn set_type(&mut self, t: TaskType) {
        if self.kind.is_none() {
            self.tags.retain(|tag| crate::tags::fold(tag) != "epic");
        }
        self.kind = Some(t);
    }

    /// Migration on write: give a task without the key the value the read
    /// rule gives, dropping the legacy tag when that is where it came from.
    pub fn settle_type(&mut self) {
        if self.kind.is_none() {
            self.set_type(self.task_type());
        }
    }
}

/// What kind of work a task is. Stored as `type` in `m.yml`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TaskType {
    Bug,
    Feature,
    Chore,
    Epic,
}

impl TaskType {
    pub const ALL: [TaskType; 4] = [
        TaskType::Bug,
        TaskType::Feature,
        TaskType::Chore,
        TaskType::Epic,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskType::Bug => "bug",
            TaskType::Feature => "feature",
            TaskType::Chore => "chore",
            TaskType::Epic => "epic",
        }
    }

    /// Trimmed and case-folded, like every other value `m.yml` is read from.
    pub fn parse(s: &str) -> Option<TaskType> {
        let s = s.trim().to_lowercase();
        TaskType::ALL.into_iter().find(|t| t.as_str() == s)
    }
}

/// `{priority}.{id}.{slug}`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderName {
    priority: u8,
    pub id: String,
    pub slug: String,
}

impl FolderName {
    /// Anchored `^([0-9])\.([^./\\]+)\.(.+)$`, by hand.
    pub fn parse(name: &str) -> Option<FolderName> {
        let mut chars = name.chars();
        let priority = chars.next()?.to_digit(10)? as u8;
        if chars.next()? != '.' {
            return None;
        }
        let rest = &name[2..];
        let dot = rest.find('.')?;
        let id = &rest[..dot];
        let slug = &rest[dot + 1..];
        if id.is_empty() || slug.is_empty() {
            return None;
        }
        if id.contains(['/', '\\']) {
            return None;
        }
        Some(FolderName {
            priority,
            id: id.to_string(),
            slug: slug.to_string(),
        })
    }
}

impl FolderName {
    /// `{priority}.{id}.{slugify(title, max_bytes)}`
    pub fn for_title(priority: u8, id: &str, title: &str, max_bytes: usize) -> Result<FolderName> {
        check_priority(priority)?;
        Ok(FolderName {
            priority,
            id: id.to_string(),
            slug: slugify(title, max_bytes),
        })
    }

    pub fn priority(&self) -> u8 {
        self.priority
    }

    /// The name has one priority digit, so 10 and up would not parse back.
    pub fn set_priority(&mut self, priority: u8) -> Result<()> {
        check_priority(priority)?;
        self.priority = priority;
        Ok(())
    }
}

fn check_priority(priority: u8) -> Result<()> {
    if priority > 9 {
        bail!("priority {priority} is not in 0..=9");
    }
    Ok(())
}

impl std::fmt::Display for FolderName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.priority, self.id, self.slug)
    }
}

/// "Nobody": blank, or the `-` that `ls --assignee -` and `show` use for
/// unassigned. A hand edit or an older `set -a -` must not read as a person.
pub fn is_unassigned(value: &str) -> bool {
    matches!(value.trim(), "" | "-")
}

/// What a user-typed value must not carry: control characters, the Unicode
/// line and paragraph separators, the bidi embedding, override and isolate
/// controls, which make `ls` output lie about what it shows, and the invisible
/// marks that hide text from a reader (ALM, zero width space, word joiner and
/// the invisible operators, BOM). ZWNJ and ZWJ stay allowed: scripts and emoji
/// sequences need them. Titles, tags, attachment names, assignees, links and
/// related ids all use this one rule; the actor is made one line with it.
pub fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{61c}'
                | '\u{200b}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        )
}

/// `s` as one line: every run of unsafe characters is a separator, the pieces
/// are trimmed, empty ones dropped, and the rest joined with one space.
pub fn one_line(s: &str) -> String {
    s.split(is_unsafe_char)
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The title of a markdown H1 line: after any leading whitespace, `#` alone or
/// `#` followed by whitespace. The text is trimmed and may be empty. `t.md`
/// and `add --sections` both open a heading by this rule.
pub fn h1_text(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix('#')?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

/// A body without the line breaks (`\n` or `\r\n`) at either end.
pub fn body_edges(body: &str) -> &str {
    body.trim_matches(['\r', '\n'])
}

/// A title as `add`, `set --title`, `add --sections`, `add -e` and `edit`
/// accept it: trimmed, not empty, and free of `is_unsafe_char` characters. A
/// newline would split it into a title plus a body line in `t.md` and turn
/// the commit subject into several lines; a tab, an escape sequence or a bidi
/// override has no business in a one-line heading either. The refusal shows
/// the title through `{:?}` so the offending character is visible and the
/// terminal is not fed the raw sequence.
pub fn clean_title(raw: &str) -> Result<String> {
    let title = raw.trim();
    if title.is_empty() {
        bail!("title must not be empty");
    }
    if title.contains(is_unsafe_char) {
        bail!(
            "invalid title {title:?}; titles must not contain line breaks or other control characters"
        );
    }
    Ok(title.to_string())
}

/// Lowercase, keep alphanumerics, everything else becomes `-`, collapse and
/// trim runs, truncate at a char boundary, never return an empty string.
pub fn slugify(title: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    let mut pending_dash = false;
    for ch in title.to_lowercase().chars() {
        // A combining mark stays attached to the character before it; any
        // other, or one with nothing to attach to, separates like punctuation.
        let attached = is_combining_mark(ch) && !pending_dash && !out.is_empty();
        if ch.is_alphanumeric() || attached {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(ch);
        } else {
            pending_dash = true;
        }
    }
    if out.len() > max_bytes {
        let mut cut = max_bytes;
        while cut > 0 && !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        while out.ends_with('-') {
            out.pop();
        }
    }
    if out.is_empty() {
        out.push_str("task");
    }
    out
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        c,
        '\u{300}'..='\u{36f}'
            | '\u{1ab0}'..='\u{1aff}'
            | '\u{1dc0}'..='\u{1dff}'
            | '\u{20d0}'..='\u{20ff}'
            | '\u{fe20}'..='\u{fe2f}'
    )
}

/// Split `t.md` into its H1 title and the body below it.
pub fn extract_title(md: &str) -> Result<(String, String)> {
    // A BOM is an editor's signature, not part of the heading.
    let mut rest = md.strip_prefix('\u{feff}').unwrap_or(md);
    let mut title: Option<String> = None;
    loop {
        let (line, tail) = match rest.find('\n') {
            Some(i) => (&rest[..i], &rest[i + 1..]),
            None => (rest, ""),
        };
        if line.trim().is_empty() {
            if tail.is_empty() && rest.trim().is_empty() {
                break;
            }
            rest = tail;
            continue;
        }
        if let Some(t) = h1_text(line).filter(|t| !t.is_empty()) {
            title = Some(t.to_string());
            rest = tail;
            break;
        }
        bail!("t.md must start with \"# Title\"");
    }
    let Some(title) = title else {
        bail!("t.md must start with \"# Title\"");
    };
    // One blank line directly under the title is separator, not body, in
    // either line ending.
    let body = rest
        .strip_prefix("\r\n")
        .or_else(|| rest.strip_prefix('\n'))
        .unwrap_or(rest);
    Ok((title, body.to_string()))
}

pub fn render_md(title: &str, body: &str) -> String {
    let body = body_edges(body);
    if body.is_empty() {
        format!("# {title}\n")
    } else {
        format!("# {title}\n\n{body}\n")
    }
}

#[derive(Clone, Debug)]
pub struct Task {
    pub folder: FolderName,
    /// Status directory this folder sits in, `None` at the top level of
    /// `.yman`. See `docs/storage.md` §5.
    pub status_dir: Option<String>,
    /// The `.yman` directory this task was loaded from. The folder's own path
    /// is derived from it, `status_dir` and `folder` by `dir()`, never stored.
    pub ydir: PathBuf,
    pub title: String,
    pub body: String,
    pub meta: Meta,
}

// A loaded task is much bigger than a path plus an error string, and that is
// fine: `list()` returns owned entries once, and every caller matches on them
// immediately.
#[allow(clippy::large_enum_variant)]
pub enum Entry {
    Task(Task),
    Broken {
        dir: PathBuf,
        status_dir: Option<String>,
        /// The id parsed from the folder name.
        id: String,
        error: String,
    },
}

impl Entry {
    /// Leaf folder name of this entry, parsed or not.
    pub fn dir_name(&self) -> String {
        match self {
            Entry::Task(t) => t.folder.to_string(),
            Entry::Broken { dir, .. } => dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        }
    }

    /// Path relative to `.yman`, status directory included. What error
    /// messages and `ls` print, since a bare folder name cannot tell two
    /// copies of one id apart.
    pub fn rel(&self) -> String {
        let status_dir = match self {
            Entry::Task(t) => &t.status_dir,
            Entry::Broken { status_dir, .. } => status_dir,
        };
        rel_of(status_dir.as_deref(), &self.dir_name())
    }
}

/// Load the task folder at `dir`. `ydir` is needed to tell a top-level folder
/// from one archived under a status directory.
pub fn load(ydir: &Path, dir: &Path) -> Result<Task> {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some(folder) = FolderName::parse(&name) else {
        bail!("folder name does not look like {{priority}}.{{id}}.{{slug}}");
    };
    let status_dir = status_dir_of(ydir, dir)?;
    let md = std::fs::read_to_string(dir.join(MD_FILE))
        .map_err(|e| anyhow::anyhow!("cannot read {MD_FILE}: {e}"))?;
    let (title, body) = extract_title(&md)?;
    let yml = std::fs::read_to_string(dir.join(META_FILE))
        .map_err(|e| anyhow::anyhow!("cannot read {META_FILE}: {e}"))?;
    let meta: Meta =
        crate::yml::parse(&yml).map_err(|e| anyhow::anyhow!("invalid {META_FILE}: {e:#}"))?;
    Ok(Task {
        folder,
        status_dir,
        ydir: ydir.to_path_buf(),
        title,
        body,
        meta,
    })
}

/// `None` for `.yman/<task>`, else the directories between `.yman` and the
/// task, joined with `/`. Nothing inside a task folder, or inside `.git`, is a
/// task folder.
fn status_dir_of(ydir: &Path, dir: &Path) -> Result<Option<String>> {
    let not_a_task = || anyhow::anyhow!("task folder is not in a directory of .yman");
    let up = dir.parent().ok_or_else(not_a_task)?;
    let parts: Vec<String> = up
        .strip_prefix(ydir)
        .map_err(|_| not_a_task())?
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts
        .iter()
        .any(|p| p == ".git" || FolderName::parse(p).is_some())
    {
        return Err(not_a_task());
    }
    Ok((!parts.is_empty()).then(|| parts.join("/")))
}

/// The task folder a git path belongs to, as a path relative to `.yman`, with
/// its parsed name: the first segment that is a task name, when something is
/// under it. Rejects root files such as `config.toml`.
///
/// Every place that reads paths out of git — the id history, the collision
/// renumber, the merge check — goes through this, so a task keeps its identity
/// when it moves between directories. It sees paths only, so it also accepts
/// folders `scan` leaves out.
pub fn task_path_of(path: &str) -> Option<(String, FolderName)> {
    let segs: Vec<&str> = path.split('/').collect();
    let above = &segs[..segs.len().saturating_sub(1)];
    above
        .iter()
        .enumerate()
        .find_map(|(i, seg)| FolderName::parse(seg).map(|folder| (segs[..=i].join("/"), folder)))
}

/// Every task in `ydir`, loaded, in relative-path order.
pub fn list(ydir: &Path) -> Result<Vec<Entry>> {
    Ok(entries(ydir, task_dirs(ydir)?))
}

/// Load the folders `scan` found.
pub fn entries(ydir: &Path, dirs: Vec<TaskDir>) -> Vec<Entry> {
    dirs.into_iter()
        .map(|(status_dir, name, folder)| {
            let dir = dir_of(ydir, status_dir.as_deref(), &name);
            match load(ydir, &dir) {
                Ok(t) => Entry::Task(t),
                Err(e) => Entry::Broken {
                    dir,
                    status_dir,
                    id: folder.id,
                    error: format!("{e:#}"),
                },
            }
        })
        .collect()
}

/// (directory relative to `.yman`, leaf name, parsed name)
pub type TaskDir = (Option<String>, String, FolderName);

/// What `scan` finds. Each list is in relative-path order, top level first.
pub struct Scan {
    pub tasks: Vec<TaskDir>,
    /// Hidden folder and the relative path of the visible one with its id.
    pub shadowed: Vec<(TaskDir, String)>,
    /// Task-named folders without `m.yml` in an outside directory.
    pub bare: Vec<TaskDir>,
}

/// Every task folder in `ydir`, by name: at the top level, in a *usual*
/// directory (one whose name is a legal status name) and in any other,
/// *outside* one. A task folder is never entered, nor is `.git` or a symlink.
///
/// Usual directories are found by grammar, not by consulting the configured
/// terminal set: a task archived under a status that was later removed from
/// `statuses.list` must still be found.
///
/// Outside directories are where yman 0.16.0 archived a task closed under a
/// status such as `a/b`. A person's directories are outside ones too, so a
/// folder there counts only with an `m.yml`, which under a dot directory must
/// name that directory as its status; and it gives way to a task of the same
/// id elsewhere.
pub fn scan(ydir: &Path) -> Result<Scan> {
    let mut tasks: Vec<TaskDir> = Vec::new();
    let mut outside: Vec<TaskDir> = Vec::new();
    let mut bare: Vec<TaskDir> = Vec::new();
    for entry in std::fs::read_dir(ydir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(folder) = FolderName::parse(&name) {
            tasks.push((None, name, folder));
        } else if crate::config::is_status_dir_name(&name) {
            for nested in std::fs::read_dir(entry.path())? {
                let nested = nested?;
                if !nested.file_type()?.is_dir() {
                    continue;
                }
                let leaf = nested.file_name().to_string_lossy().into_owned();
                if let Some(folder) = FolderName::parse(&leaf) {
                    tasks.push((Some(name.clone()), leaf, folder));
                } else if leaf != ".git" {
                    let rel = rel_of(Some(&name), &leaf);
                    scan_outside(&nested.path(), &rel, &mut outside, &mut bare);
                }
            }
        } else if name != ".git" {
            scan_outside(&entry.path(), &name, &mut outside, &mut bare);
        }
    }
    let order = |a: &TaskDir, b: &TaskDir| (&a.0, &a.1).cmp(&(&b.0, &b.1));
    tasks.sort_by(order);
    outside.sort_by(order);
    bare.sort_by(order);

    let mut visible: HashMap<String, String> = HashMap::new();
    for (status_dir, name, folder) in &tasks {
        visible
            .entry(folder.id.clone())
            .or_insert_with(|| rel_of(status_dir.as_deref(), name));
    }
    let mut shadowed = Vec::new();
    for dir in outside {
        match visible.get(&dir.2.id) {
            Some(other) => shadowed.push((dir, other.clone())),
            None => tasks.push(dir),
        }
    }
    tasks.sort_by(order);
    Ok(Scan {
        tasks,
        shadowed,
        bare,
    })
}

/// The walk of the outside directory `dir`, whose path under `.yman` is `rel`.
/// What cannot be read is skipped: it is not yman's to fail on.
fn scan_outside(dir: &Path, rel: &str, found: &mut Vec<TaskDir>, bare: &mut Vec<TaskDir>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if let Some(folder) = FolderName::parse(&name) {
            let task = (Some(rel.to_string()), name, folder);
            let has_meta = path.join(META_FILE).exists();
            if counts_as_task(Some(rel), has_meta, || read_meta(&path)) {
                found.push(task);
            } else if !has_meta {
                bare.push(task);
            }
        } else if name != ".git" {
            scan_outside(&path, &format!("{rel}/{name}"), found, bare);
        }
    }
}

/// Is a task-named folder in the directory `dir` a task? The rule of `scan`,
/// for a folder on disk or in a commit: at the top level and in a usual
/// directory the name is enough; in an outside one it takes an `m.yml`, which
/// under a dot directory must name that directory as its status. `meta` reads
/// the file, and is called only for that last test. `scan` also lets a task
/// of the same id elsewhere hide an outside folder.
pub fn counts_as_task(
    dir: Option<&str>,
    has_meta: bool,
    meta: impl FnOnce() -> Option<String>,
) -> bool {
    match dir {
        None => true,
        Some(dir) if crate::config::is_status_dir_name(dir) => true,
        Some(dir) => {
            has_meta
                && (!dir.split('/').any(|p| p.starts_with('.'))
                    || meta().is_some_and(|yml| meta_names_dir(&yml, dir)))
        }
    }
}

fn read_meta(folder: &Path) -> Option<String> {
    std::fs::read_to_string(folder.join(META_FILE)).ok()
}

/// Does this `m.yml` hold a status that archives into `status_dir`? Empty and
/// `.` parts do not survive the way from a status to a path.
fn meta_names_dir(yml: &str, status_dir: &str) -> bool {
    crate::yml::parse(yml).is_ok_and(|meta| {
        meta.status
            .split('/')
            .filter(|p| !matches!(*p, "" | "."))
            .eq(status_dir.split('/'))
    })
}

/// Is the folder's status the directory it is in, as for a task yman archived?
pub fn status_names_dir(ydir: &Path, task: &TaskDir) -> bool {
    let (status_dir, name, _) = task;
    status_dir.as_deref().is_some_and(|d| {
        read_meta(&dir_of(ydir, Some(d), name)).is_some_and(|yml| meta_names_dir(&yml, d))
    })
}

/// Name, on stderr, each task that a task of the same id hides.
pub fn warn_shadowed(shadowed: &[(TaskDir, String)]) {
    for ((status_dir, name, folder), other) in shadowed {
        eprintln!(
            "warning: {} is hidden: id {} is also used by {other}; rename the folder to a free id",
            rel_of(status_dir.as_deref(), name),
            folder.id
        );
    }
}

/// Every task folder in `ydir`, in relative-path order — the names only.
/// `list` loads all of these; `find` and `fs_ids` never do.
pub fn task_dirs(ydir: &Path) -> Result<Vec<TaskDir>> {
    Ok(scan(ydir)?.tasks)
}

fn dir_of(ydir: &Path, status_dir: Option<&str>, name: &str) -> PathBuf {
    match status_dir {
        Some(p) => ydir.join(p).join(name),
        None => ydir.join(name),
    }
}

/// Look a task up by id. Broken folders with the right id still error out.
///
/// The id is in the folder name, so the match is decided from directory names
/// alone and only the winning folder is read. `list` would read `t.md` and
/// `m.yml` for every task on disk, which every `set`, `comment` and `attach`
/// would then pay for. `show` pays it once anyway, for `related by`.
pub fn find(ydir: &Path, id: &str) -> Result<Task> {
    let mut hits: Vec<(Option<String>, String)> = task_dirs(ydir)?
        .into_iter()
        .filter(|(_, _, folder)| folder.id == id)
        .map(|(status_dir, name, _)| (status_dir, name))
        .collect();
    match hits.len() {
        0 => Err(crate::errors::NotFound::new(format!("task {id} not found")).into()),
        1 => {
            let (status_dir, name) = hits.pop().expect("length checked");
            let rel = rel_of(status_dir.as_deref(), &name);
            load(ydir, &dir_of(ydir, status_dir.as_deref(), &name))
                .map_err(|e| anyhow::anyhow!("task {id} is broken: {rel}: {e:#}"))
        }
        _ => {
            // Relative paths, not folder names: after a bad merge both copies
            // can share a leaf name and differ only in their status directory.
            let names: Vec<String> = hits
                .iter()
                .map(|(status_dir, name)| rel_of(status_dir.as_deref(), name))
                .collect();
            bail!("duplicate task id {id}: {}", names.join(", "))
        }
    }
}

/// `<status_dir>/<name>`, or `<name>` at the top level: a path relative to `.yman`.
pub fn rel_of(status_dir: Option<&str>, name: &str) -> String {
    match status_dir {
        Some(p) => format!("{p}/{name}"),
        None => name.to_string(),
    }
}

/// `f/<name>`: an attachment's path relative to its task folder.
pub fn attachment_rel(name: &str) -> String {
    format!("{FILES_DIR}/{name}")
}

impl Task {
    /// Absolute path of the task folder, derived from `ydir`, `status_dir` and
    /// `folder` so a mutation of either can never leave it stale.
    pub fn dir(&self) -> PathBuf {
        dir_of(
            &self.ydir,
            self.status_dir.as_deref(),
            &self.folder.to_string(),
        )
    }

    /// The task's attachment directory.
    pub fn files_dir(&self) -> PathBuf {
        self.dir().join(FILES_DIR)
    }

    /// An attachment's path relative to `.yman`.
    pub fn attachment_rel(&self, name: &str) -> String {
        format!("{}/{}", self.rel(), attachment_rel(name))
    }

    /// Move the folder from `from_rel` (relative to `.yman`) to `self.rel()`.
    /// `wt` is the `.yman` runner for a tracked folder (`git mv`), `None` for a
    /// folder not yet tracked (plain rename). Creates the target status
    /// directory first (`git mv a b/a` fails when `b` is missing); after the
    /// move, when the status directory changed, removes the old one and then
    /// its parents, non-recursively, stopping at the first that will not go
    /// (other tasks may still be in it).
    /// Returns `Ok(false)` and does nothing when `from_rel == self.rel()`.
    pub fn relocate(&self, wt: Option<&crate::git::Git>, from_rel: &str) -> Result<bool> {
        let to_rel = self.rel();
        if from_rel == to_rel {
            return Ok(false);
        }
        if let Some(p) = &self.status_dir {
            std::fs::create_dir_all(self.ydir.join(p))?;
        }
        match wt {
            Some(wt) => {
                wt.ok(&["mv", "--", from_rel, &to_rel])?;
            }
            None => std::fs::rename(self.ydir.join(from_rel), self.ydir.join(&to_rel))?,
        }
        let mut left = from_rel.rsplit_once('/').map(|(p, _)| p);
        if left != self.status_dir.as_deref() {
            // Git does not track directories, so the ones we left behind are
            // untracked leftovers. Non-recursive: it fails harmlessly while
            // anything is still in there.
            while let Some(p) = left {
                if std::fs::remove_dir(self.ydir.join(p)).is_err() {
                    break;
                }
                left = p.rsplit_once('/').map(|(up, _)| up);
            }
        }
        Ok(true)
    }

    pub fn write_md(&self) -> Result<()> {
        std::fs::write(self.dir().join(MD_FILE), render_md(&self.title, &self.body))?;
        Ok(())
    }

    /// Settles the type first (see [`Meta::settle_type`]), so every task yman
    /// writes carries `type:`.
    pub fn write_meta(&mut self) -> Result<()> {
        self.meta.settle_type();
        let yml = crate::yml::render(&self.meta);
        std::fs::write(self.dir().join(META_FILE), yml)?;
        Ok(())
    }

    pub fn touch(&mut self) {
        self.meta.updated = now();
    }

    /// Path relative to `.yman` — what every git call and `ls --json` use.
    pub fn rel(&self) -> String {
        rel_of(self.status_dir.as_deref(), &self.folder.to_string())
    }

    pub fn id(&self) -> &str {
        &self.folder.id
    }

    pub fn priority(&self) -> u8 {
        self.folder.priority()
    }

    pub fn comment_count(&self) -> usize {
        let path = self.dir().join(DISCUSSION_FILE);
        let text = crate::discussion::read_for_display(&path, &self.rel());
        // Raw chunks are kept for `show`, but they are not comments.
        crate::discussion::parse(&text)
            .iter()
            .filter(|e| matches!(e, crate::discussion::Chunk::Comment { .. }))
            .count()
    }

    pub fn attachment_count(&self) -> usize {
        self.meta.attachments.len()
    }

    /// The file behind an entry in `m.yml`. It can be absent: nothing stops a
    /// user deleting it, and the entry outlives it until `detach` runs.
    ///
    /// `None` when `name` is not a single plain file name (empty, `.`, `..`,
    /// or containing `/` or `\`): a hand edit can put anything there, and
    /// joining it would reach outside the task's `f/`.
    pub fn attachment_path(&self, at: &Attachment) -> Option<PathBuf> {
        let n = at.name.as_str();
        let plain = !matches!(n, "" | "." | "..") && !n.contains(['/', '\\']);
        plain.then(|| self.files_dir().join(n))
    }
}

/// Sort ids the way a human reads them: plain numbers first, numerically;
/// then `prefix-N` ids by prefix and numeric tail; then random ids by their
/// hex; then everything else, lexically (see `ids::IdShape`). Ties within a
/// class (`07` against `7`) fall back to the bytes.
///
/// This has to be a total order: `sort_by` may panic on one that is not, and
/// mixing rules pairwise ("numbers numerically, same prefix by tail, else
/// lexically") is not one — `9 < 10`, `10 < 5-a` and `5-a < 9` all held.
pub fn cmp_id(a: &str, b: &str) -> Ordering {
    crate::ids::IdShape::of(a)
        .cmp(&crate::ids::IdShape::of(b))
        .then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta_with(tags: &[&str], kind: Option<TaskType>) -> Meta {
        let mut m = Meta::new("todo", tags.iter().map(|s| s.to_string()).collect());
        m.kind = kind;
        m
    }

    #[test]
    fn task_type_key_wins_over_the_legacy_tag() {
        let m = meta_with(&["epic"], Some(TaskType::Feature));
        assert_eq!(m.task_type(), TaskType::Feature);
        assert_eq!(
            meta_with(&[], Some(TaskType::Bug)).task_type(),
            TaskType::Bug
        );
    }

    #[test]
    fn task_type_reads_a_folded_epic_tag_when_the_key_is_absent() {
        assert_eq!(meta_with(&["Epic"], None).task_type(), TaskType::Epic);
        assert_eq!(meta_with(&["epics"], None).task_type(), TaskType::Feature);
        assert_eq!(meta_with(&[], None).task_type(), TaskType::Feature);
    }

    #[test]
    fn task_type_names_parse_trimmed_and_case_folded() {
        assert_eq!(TaskType::parse(" Epic "), Some(TaskType::Epic));
        assert_eq!(TaskType::parse("story"), None);
        let names: Vec<&str> = TaskType::ALL.iter().map(|t| t.as_str()).collect();
        assert_eq!(names, ["bug", "feature", "chore", "epic"]);
    }

    #[test]
    fn set_type_drops_epic_tags_only_when_the_key_was_absent() {
        let mut m = meta_with(&["Epic", "api"], None);
        m.set_type(TaskType::Bug);
        assert_eq!(m.kind, Some(TaskType::Bug));
        assert_eq!(m.tags, ["api"]);
        let mut m = meta_with(&["epic"], Some(TaskType::Feature));
        m.set_type(TaskType::Bug);
        assert_eq!(m.kind, Some(TaskType::Bug));
        assert_eq!(m.tags, ["epic"]);
    }

    #[test]
    fn settle_type_migrates_a_legacy_epic_and_leaves_a_plain_task_alone() {
        let mut m = meta_with(&["epic", "api"], None);
        m.settle_type();
        assert_eq!(m.kind, Some(TaskType::Epic));
        assert_eq!(m.tags, ["api"]);
        let mut m = meta_with(&["api"], None);
        m.settle_type();
        assert_eq!(m.kind, Some(TaskType::Feature));
        assert_eq!(m.tags, ["api"]);
        let mut m = meta_with(&["epic"], Some(TaskType::Chore));
        m.settle_type();
        assert_eq!(m.kind, Some(TaskType::Chore));
        assert_eq!(m.tags, ["epic"]);
    }

    #[test]
    fn folder_priority_is_one_digit() {
        assert!(FolderName::for_title(9, "1", "t", 200).is_ok());
        let err = FolderName::for_title(10, "1", "t", 200).unwrap_err();
        assert_eq!(err.to_string(), "priority 10 is not in 0..=9");
        let mut f = FolderName::parse("2.14.fix").unwrap();
        assert!(f.set_priority(10).is_err());
        assert_eq!(f.priority(), 2);
        f.set_priority(9).unwrap();
        assert_eq!(f.to_string(), "9.14.fix");
    }

    #[test]
    fn folder_name_round_trip() {
        for name in ["2.14.fix-login", "0.t-7f3a.a", "9.ab-12.чинить-вход"] {
            let f = FolderName::parse(name).expect(name);
            assert_eq!(f.to_string(), name);
        }
        let f = FolderName::parse("2.14.fix-login").unwrap();
        assert_eq!(f.priority(), 2);
        assert_eq!(f.id, "14");
        assert_eq!(f.slug, "fix-login");
    }

    #[test]
    fn folder_name_rejects_junk() {
        for name in [
            "config.toml",
            "state.md",
            ".git",
            "14.fix-login",
            "2..slug",
            "2.14.",
            "2.14",
            "",
            "x.14.slug",
            "2.1/4.slug",
        ] {
            assert!(FolderName::parse(name).is_none(), "accepted {name}");
        }
    }

    /// A dotted id is mis-read, not refused — the id field ends at the first
    /// dot. This is why `ids::author_prefix` validates its prefix: nothing
    /// downstream would complain about the folder it produces.
    #[test]
    fn folder_name_splits_at_the_first_dot() {
        let f = FolderName::parse("5.v.i-1.fix-login").expect("parses");
        assert_eq!(f.id, "v");
        assert_eq!(f.slug, "i-1.fix-login");
    }

    #[test]
    fn slug_keeps_only_alphanumerics() {
        assert_eq!(slugify("Fix login!", 200), "fix-login");
        assert_eq!(slugify("  Fix   LOGIN  ", 200), "fix-login");
        assert_eq!(slugify("a/b\\c", 200), "a-b-c");
        assert_eq!(slugify("2 + 2 = 4", 200), "2-2-4");
    }

    #[test]
    fn slug_keeps_unicode() {
        assert_eq!(slugify("Первая задача", 200), "первая-задача");
        assert_eq!(slugify("日本語 タスク", 200), "日本語-タスク");
    }

    #[test]
    fn slug_truncates_on_char_boundary() {
        let title = "я".repeat(300); // 2 bytes per char
        let s = slugify(&title, 200);
        assert!(s.len() <= 200, "{} bytes", s.len());
        assert!(s.chars().all(|c| c == 'я'));
        assert_eq!(s.len(), 200);

        let odd = slugify(&"я".repeat(300), 199);
        assert_eq!(odd.len(), 198, "must stop at a char boundary");
    }

    #[test]
    fn slug_never_ends_with_dash_after_truncation() {
        let s = slugify("aaaa bbbb cccc", 5);
        assert_eq!(s, "aaaa");
    }

    #[test]
    fn slug_empty_falls_back() {
        assert_eq!(slugify("", 200), "task");
        assert_eq!(slugify("!!! ???", 200), "task");
        assert_eq!(slugify("...", 3), "task");
    }

    #[test]
    fn title_from_plain_file() {
        let (t, b) = extract_title("# Fix login\n\nFree body.\n").unwrap();
        assert_eq!(t, "Fix login");
        assert_eq!(b, "Free body.\n");
    }

    #[test]
    fn title_skips_leading_blanks() {
        let (t, b) = extract_title("\n\n   \n# Fix login\n").unwrap();
        assert_eq!(t, "Fix login");
        assert_eq!(b, "");
    }

    #[test]
    fn title_body_keeps_markdown() {
        let md = "# T\n\n---\n\n## sub\n\ntext\n";
        let (t, b) = extract_title(md).unwrap();
        assert_eq!(t, "T");
        assert_eq!(b, "---\n\n## sub\n\ntext\n");
        assert_eq!(render_md(&t, &b), md);
    }

    #[test]
    fn title_missing_h1_errors() {
        for md in [
            "no heading\n# late\n",
            "## sub only\n",
            "#nospace\n",
            "",
            "   \n",
        ] {
            let err = extract_title(md).unwrap_err().to_string();
            assert_eq!(err, "t.md must start with \"# Title\"", "for {md:?}");
        }
    }

    #[test]
    fn clean_title_trims_then_refuses_control_characters() {
        assert_eq!(clean_title("\t Fix login \n").unwrap(), "Fix login");
        assert_eq!(clean_title("Починить вход").unwrap(), "Починить вход");
        assert_eq!(
            clean_title(" \n ").unwrap_err().to_string(),
            "title must not be empty"
        );
        // C0, DEL and C1 (NEL here) alike.
        for (raw, shown) in [
            ("a\nb", r#""a\nb""#),
            ("a\tb", r#""a\tb""#),
            ("a\u{7f}b", r#""a\u{7f}b""#),
            ("a\u{85}b", r#""a\u{85}b""#),
            ("a\u{2028}b", r#""a\u{2028}b""#),
            ("a\u{202e}b", r#""a\u{202e}b""#),
        ] {
            assert_eq!(
                clean_title(raw).unwrap_err().to_string(),
                format!(
                    "invalid title {shown}; titles must not contain line breaks or other \
                     control characters"
                ),
                "for {raw:?}"
            );
        }
    }

    #[test]
    fn render_md_shapes() {
        assert_eq!(render_md("T", ""), "# T\n");
        assert_eq!(render_md("T", "body"), "# T\n\nbody\n");
        assert_eq!(render_md("T", "\n\nbody\n\n"), "# T\n\nbody\n");
    }

    #[test]
    fn render_md_drops_crlf_edges() {
        assert_eq!(render_md("T", "\r\nbody\r\n"), "# T\n\nbody\n");
        assert_eq!(render_md("T", "\r\n\r\n"), "# T\n");
        assert_eq!(render_md("T", "a\r\nb\r\n"), "# T\n\na\r\nb\n");
    }

    #[test]
    fn unsafe_chars_cover_bidi_and_invisible_but_not_joiners() {
        for c in [
            '\u{200e}', '\u{200f}', '\u{61c}', '\u{200b}', '\u{2060}', '\u{2064}', '\u{feff}',
            '\u{2028}', '\u{202a}', '\u{2069}', '\n', '\u{85}',
        ] {
            assert!(is_unsafe_char(c), "{c:?}");
        }
        for c in ['\u{200c}', '\u{200d}', 'a', ' ', '\u{2065}', 'я'] {
            assert!(!is_unsafe_char(c), "{c:?}");
        }
    }

    #[test]
    fn one_line_turns_breaks_into_single_spaces() {
        assert_eq!(one_line("Ivan"), "Ivan");
        assert_eq!(
            one_line("Ivan\n## 2026-01-01T00:00:00Z — Mallory"),
            "Ivan ## 2026-01-01T00:00:00Z — Mallory"
        );
        assert_eq!(one_line(" a \r\n\u{202e} b\t"), "a b");
        assert_eq!(one_line("\n"), "");
    }

    #[test]
    fn h1_text_is_the_shared_heading_rule() {
        assert_eq!(h1_text("# T"), Some("T"));
        assert_eq!(h1_text("   # T  "), Some("T"));
        assert_eq!(h1_text("#\tT"), Some("T"));
        assert_eq!(h1_text("#"), Some(""));
        assert_eq!(h1_text("##"), None);
        assert_eq!(h1_text("#T"), None);
        assert_eq!(h1_text("text"), None);
    }

    #[test]
    fn slug_keeps_combining_marks_attached() {
        assert_eq!(slugify("Cafe\u{301} au lait", 200), "cafe\u{301}-au-lait");
        assert_eq!(slugify("\u{301}abc", 200), "abc");
        assert_eq!(slugify("a \u{301}b", 200), "a-b");
    }

    #[test]
    fn id_order() {
        let mut ids = vec!["10", "2", "1", "t-b", "t-a", "ab-10", "ab-2"];
        ids.sort_by(|a, b| cmp_id(a, b));
        assert_eq!(ids, ["1", "2", "10", "ab-2", "ab-10", "t-a", "t-b"]);
    }

    #[test]
    fn random_ids_sort_between_author_and_other_ids() {
        let mut ids = vec![
            "t-7f3a", "x-y", "t-0042", "t-1234", "t-02", "ab-3", "9", "t-12ab",
        ];
        ids.sort_by(|a, b| cmp_id(a, b));
        assert_eq!(
            ids,
            [
                "9", "ab-3", "t-1234", "t-0042", "t-02", "t-12ab", "t-7f3a", "x-y"
            ]
        );
    }

    #[test]
    fn id_order_is_total() {
        // Under the old pairwise rules these three formed a cycle.
        for start in [["9", "10", "5-a"], ["5-a", "10", "9"], ["10", "5-a", "9"]] {
            let mut ids = start.to_vec();
            ids.sort_by(|a, b| cmp_id(a, b));
            assert_eq!(ids, ["9", "10", "5-a"]);
        }
        let mut ids = vec![
            "t-ab",
            "t-0042",
            "a-10",
            "7",
            "07",
            "z-1",
            "5-a",
            "a-2",
            "10",
            "9",
            "a-b-1",
            "99999999999999999999",
        ];
        ids.sort_by(|a, b| cmp_id(a, b));
        assert_eq!(
            ids,
            [
                "07",
                "7",
                "9",
                "10",
                "a-2",
                "a-10",
                "a-b-1",
                "z-1",
                "t-0042",
                "t-ab",
                "5-a",
                "99999999999999999999",
            ]
        );
        for a in &ids {
            for b in &ids {
                assert_eq!(cmp_id(a, b), cmp_id(b, a).reverse(), "{a} {b}");
            }
        }
    }

    #[test]
    fn rel_includes_the_status_directory() {
        let folder = FolderName::parse("5.1.fix-login").unwrap();
        let mut t = Task {
            folder,
            status_dir: None,
            ydir: PathBuf::from("/tmp/.yman"),
            title: "Fix login".to_string(),
            body: String::new(),
            meta: Meta::new("todo".to_string(), Vec::new()),
        };
        assert_eq!(t.rel(), "5.1.fix-login");
        t.status_dir = Some("done".to_string());
        assert_eq!(t.rel(), "done/5.1.fix-login");
    }

    #[test]
    fn dir_follows_folder_and_parent() {
        let mut t = Task {
            folder: FolderName::parse("5.1.fix-login").unwrap(),
            status_dir: None,
            ydir: PathBuf::from("/tmp/.yman"),
            title: "Fix login".to_string(),
            body: String::new(),
            meta: Meta::new("todo".to_string(), Vec::new()),
        };
        assert_eq!(t.dir(), PathBuf::from("/tmp/.yman/5.1.fix-login"));
        t.status_dir = Some("done".to_string());
        t.folder.slug = "x".to_string();
        assert_eq!(t.dir(), PathBuf::from("/tmp/.yman/done/5.1.x"));
        assert_eq!(t.files_dir(), PathBuf::from("/tmp/.yman/done/5.1.x/f"));
        assert_eq!(attachment_rel("a.png"), "f/a.png");
        assert_eq!(t.attachment_rel("a.png"), "done/5.1.x/f/a.png");
        assert_eq!(rel_of(Some("done"), "5.1.x"), "done/5.1.x");
        assert_eq!(rel_of(None, "5.1.x"), "5.1.x");
        assert_eq!(
            FolderName::for_title(2, "14", "Fix login!", 200)
                .unwrap()
                .to_string(),
            "2.14.fix-login"
        );
    }

    #[test]
    fn attachment_path_stays_inside_f() {
        let t = Task {
            folder: FolderName::parse("5.1.fix-login").unwrap(),
            status_dir: None,
            ydir: PathBuf::from("/tmp/.yman"),
            title: "Fix login".to_string(),
            body: String::new(),
            meta: Meta::new("todo".to_string(), Vec::new()),
        };
        let at = |name: &str| Attachment {
            path: format!("f/{name}"),
            name: name.to_string(),
            added: now(),
            by: String::new(),
        };
        for bad in ["", ".", "..", "../t.md", "a/b.png", "a\\b.png"] {
            assert_eq!(t.attachment_path(&at(bad)), None, "{bad}");
        }
        assert_eq!(
            t.attachment_path(&at("a.png")),
            Some(PathBuf::from("/tmp/.yman/5.1.fix-login/f/a.png"))
        );
    }

    #[test]
    fn parent_is_derived_from_the_path() {
        let ydir = Path::new("/repo/.yman");
        assert_eq!(status_dir_of(ydir, &ydir.join("5.1.x")).unwrap(), None);
        assert_eq!(
            status_dir_of(ydir, &ydir.join("done").join("5.1.x")).unwrap(),
            Some("done".to_string())
        );
        assert_eq!(
            status_dir_of(ydir, &ydir.join("a").join("b").join("5.1.x")).unwrap(),
            Some("a/b".to_string())
        );
        // Nothing inside a task folder is a task.
        assert!(status_dir_of(ydir, &ydir.join("5.9.other").join("5.1.x")).is_err());
    }

    #[test]
    fn scan_finds_tasks_in_directories_with_unusable_names() {
        let tmp = tempfile::tempdir().unwrap();
        let ydir = tmp.path();
        let put = |rel: &str, yml: Option<&str>| {
            std::fs::create_dir_all(ydir.join(rel)).unwrap();
            if let Some(yml) = yml {
                std::fs::write(ydir.join(rel).join(META_FILE), yml).unwrap();
            }
        };
        let meta = |status: &str| crate::yml::render(&Meta::new(status.to_string(), Vec::new()));
        let found = |scan: &Scan| -> Vec<String> {
            scan.tasks
                .iter()
                .map(|(dir, name, _)| rel_of(dir.as_deref(), name))
                .collect()
        };
        put("5.1.top", None);
        put("done/5.2.usual", None);
        let only_usual = scan(ydir).unwrap();
        assert_eq!(found(&only_usual), ["5.1.top", "done/5.2.usual"]);
        assert!(only_usual.bare.is_empty() && only_usual.shadowed.is_empty());

        let long = "\u{44f}".repeat(33);
        for (n, dir) in [
            "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}",
            "won't fix",
            long.as_str(),
            "-x",
        ]
        .iter()
        .enumerate()
        {
            put(&format!("{dir}/5.{}.x", n + 10), Some(&meta(dir)));
        }
        put("a/b/5.20.nested", Some(&meta("a/b")));
        put(".hid/5.21.dot", Some(&meta(".hid")));
        put(".trash/5.22.gone", Some(&meta("done")));
        put(".git/5.23.x", Some(&meta(".git")));
        put("\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}/5.24.bare", None);
        put(
            "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}/5.25.bad",
            Some("nonsense"),
        );
        put("5.1.top/deeper/5.26.x", Some(&meta("x")));
        put(
            "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}/5.1.reused",
            Some(&meta("x")),
        );
        #[cfg(unix)]
        std::os::unix::fs::symlink(ydir.join("won't fix"), ydir.join("link to")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            put("no entry/5.27.x", Some(&meta("no entry")));
            std::fs::set_permissions(
                ydir.join("no entry"),
                std::fs::Permissions::from_mode(0o000),
            )
            .unwrap();
        }

        // A root user reads the directory whatever its mode.
        let readable = std::fs::read_dir(ydir.join("no entry")).is_ok();
        let got = scan(ydir);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                ydir.join("no entry"),
                std::fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        let got = got.unwrap();
        let mut want = vec![
            "5.1.top".to_string(),
            "-x/5.13.x".to_string(),
            ".hid/5.21.dot".to_string(),
            "a/b/5.20.nested".to_string(),
            "done/5.2.usual".to_string(),
            "won't fix/5.11.x".to_string(),
            "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}/5.10.x".to_string(),
            "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}/5.25.bad".to_string(),
            format!("{long}/5.12.x"),
        ];
        let mut rels = found(&got);
        want.sort();
        rels.sort();
        if readable {
            rels.retain(|r| !r.starts_with("no entry/"));
        }
        assert_eq!(rels, want);
        let bare: Vec<&str> = got.bare.iter().map(|(_, n, _)| n.as_str()).collect();
        assert_eq!(bare, ["5.24.bare"]);
        let [(hidden, visible)] = &got.shadowed[..] else {
            panic!("one shadowed folder");
        };
        assert_eq!(
            (hidden.1.as_str(), visible.as_str()),
            ("5.1.reused", "5.1.top")
        );
        assert!(!status_names_dir(ydir, hidden));
    }

    #[test]
    fn crlf_and_bom_titles() {
        let (title, body) = extract_title("# Fix login\r\n\r\nbody\r\n").unwrap();
        assert_eq!(title, "Fix login");
        assert_eq!(body, "body\r\n");
        let (title, body) = extract_title("\u{feff}# Fix login\n\nbody\n").unwrap();
        assert_eq!(title, "Fix login");
        assert_eq!(body, "body\n");
    }
}
