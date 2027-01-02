use crate::cli::CommentArgs;
use crate::discussion;
use crate::repo::Context;
use crate::task;
use anyhow::{Result, bail};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::editor::{resolve_editor, run_editor};

/// The file `comment -e` and the cloud editor paths hand the editor, removed
/// when dropped so that success, a failed editor and an empty comment all
/// clean up alike. Callers keep it with `keep` where the text may exist
/// nowhere else: a failed read, and through [`TempFile::kept`] every failure
/// after a good editor exit.
pub(crate) struct TempFile(Option<PathBuf>);

impl TempFile {
    /// A new file in the temp dir, holding `initial`, under a name no other
    /// run picks. `create_new` refuses any existing path, a symlink included,
    /// so a link planted in a shared `/tmp` is never followed and nothing is
    /// truncated.
    pub(crate) fn create(label: &str, initial: &str) -> Result<TempFile> {
        let dir = std::env::temp_dir();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let mut last = None;
        for attempt in 0..8u32 {
            let name = format!("yman-{label}-{}-{nanos}-{attempt}.md", std::process::id());
            let path = dir.join(name);
            match open_new(&path) {
                Ok(mut file) => {
                    if let Err(e) = file.write_all(initial.as_bytes()) {
                        let _ = std::fs::remove_file(&path);
                        bail!("cannot write {}: {e}", path.display());
                    }
                    return Ok(TempFile(Some(path)));
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => last = Some(e),
                Err(e) => bail!("cannot create {}: {e}", path.display()),
            }
        }
        let e = last.expect("the loop ran");
        bail!("cannot create a temp file in {}: {e}", dir.display())
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.as_deref().expect("the path is taken only by keep")
    }

    /// Stop `Drop` from removing the file and hand back its path.
    pub(crate) fn keep(mut self) -> PathBuf {
        self.0.take().expect("the path is taken only by keep")
    }

    /// Keep the file, name it on stderr when it still exists, and return the
    /// error untouched: `main` prints it, and its exit code survives.
    pub(crate) fn kept(self, err: anyhow::Error) -> anyhow::Error {
        let path = self.keep();
        if path.exists() {
            eprintln!("note: your text is kept in {}", path.display());
        }
        err
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn open_new(path: &Path) -> std::io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

/// The comment, from the editor or from stdin, before the lock is taken.
pub fn read(a: &CommentArgs) -> Result<(String, Option<TempFile>)> {
    let (text, file) = if a.edit {
        // Resolve first: a refused editor must not leave a file behind.
        resolve_editor("-m")?;
        let (file, text) = from_editor(&a.id)?;
        (text, Some(file))
    } else if !std::io::stdin().is_terminal() {
        let mut buf = String::new();
        std::io::stdin().read_to_string(&mut buf)?;
        (buf, None)
    } else {
        bail!("empty comment")
    };
    if text.trim().is_empty() {
        bail!("empty comment");
    }
    Ok((text, file))
}

/// A temp file for the comment, edited in place, then read back. The file is
/// returned live so a later failure can keep it; a failed editor drops it
/// (`comment not added`). A file the editor removed counts as empty text.
/// Unreadable text keeps the file through `keep`, naming the path itself, so
/// no `note:` line is printed.
pub(crate) fn from_editor(label: &str) -> Result<(TempFile, String)> {
    let tmp = TempFile::create(&format!("comment-{label}"), "")?;
    run_editor(tmp.path(), "comment not added", "-m")?;
    match std::fs::read_to_string(tmp.path()) {
        Ok(text) => Ok((tmp, text)),
        // The editor removed the file: nothing was written.
        Err(e) if e.kind() == ErrorKind::NotFound => Ok((tmp, String::new())),
        Err(e) => {
            let p = tmp.keep();
            bail!(
                "cannot read the comment from {}: {e}; the file is kept",
                p.display()
            )
        }
    }
}

pub fn run(ctx: &mut Context, a: CommentArgs) -> Result<()> {
    let mut t = task::find(&ctx.ydir, &a.id)?;
    // `read` put the text here when `-m` did not.
    let text = a.message.unwrap_or_default();
    if text.trim().is_empty() {
        bail!("empty comment");
    }

    let author = super::actor(ctx)?;
    discussion::append_entry(
        &t.dir().join(task::DISCUSSION_FILE),
        task::now(),
        &author,
        text.trim(),
    )?;

    t.touch();
    t.write_meta()?;
    ctx.wt.ok(&["add", "--", &t.rel()])?;
    ctx.wt.commit(&format!("task({}): comment", t.id()))?;
    println!("commented on {}", t.id());
    Ok(())
}
