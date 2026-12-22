//! `yman cat`: an attachment's bytes, written to stdout unchanged.

use crate::cli::CatArgs;
use crate::commands::attach::find_attachment;
use crate::repo::Context;
use crate::task;
use anyhow::{Context as _, Result, bail};
use std::io::Write;

pub fn run(ctx: &mut Context, a: CatArgs) -> Result<()> {
    let t = task::find(&ctx.ydir, &a.id)?;
    let Some(i) = find_attachment(&t.meta.attachments, &a.name) else {
        bail!("no attachment \"{}\" on task {}", a.name, t.id());
    };
    // Everything below uses the stored spelling, not the typed one: that is
    // the file git tracks.
    let at = &t.meta.attachments[i];
    let Some(file) = t.attachment_path(at) else {
        bail!(
            "task {} has an attachment named \"{}\", which is not a plain file name; edit m.yml by hand",
            t.id(),
            at.name
        );
    };
    let bytes = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        // Reading first and matching the error avoids an `exists()` check
        // that could race the read.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            bail!("attachment \"{}\" on task {} has no file", at.name, t.id())
        }
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", file.display())),
    };
    let mut out = std::io::stdout().lock();
    out.write_all(&bytes)?;
    out.flush()?;
    Ok(())
}
