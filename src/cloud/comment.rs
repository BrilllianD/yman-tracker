//! `yman comment` in cloud mode (cloud §6.2, api §8.6): one `POST` to the
//! task's comments, then `commented on <id>`.
//!
//! The `-e` path reads the task first, so an unknown id exits 4 before the
//! editor opens, then writes the editor's text from a temp file into the
//! request. The `-m`/stdin text is read and checked before the client is
//! built, so a blank comment costs no request.

use crate::cli::CommentArgs;
use crate::cloud::Target;
use crate::cloud::client::{self, Client};
use crate::cloud::edit;
use crate::cloud::wire;
use crate::commands::comment::TempFile;
use crate::commands::editor;
use crate::errors::NotFound;
use anyhow::{Result, anyhow, bail};
use serde::de::IgnoredAny;
use std::io::{ErrorKind, IsTerminal, Read};
use ureq::http::Method;

pub(super) fn run(target: &Target, a: CommentArgs) -> Result<()> {
    if a.id.is_empty() {
        return Err(NotFound::new(format!("task {} not found", a.id)).into());
    }
    if a.edit {
        // Resolve first: a refused editor must cost no request and create no
        // file.
        editor::resolve_editor("-m")?;
        let client = Client::new(target)?;
        let detail = client.project(&format!("/tasks/{}", client::encode(&a.id)));
        let _: IgnoredAny = client.get_task(&a.id, &detail, &[])?;
        let (tmp, raw) = from_editor(&a.id)?;
        let body_md = text(Some(raw))?;
        let path = client.project(&format!("/tasks/{}/comments", client::encode(&a.id)));
        if let Err(e) =
            client.send::<_, IgnoredAny>(Method::POST, &path, &wire::NewComment { body_md })
        {
            return Err(edit::kept(tmp, e));
        }
        println!("commented on {}", a.id);
        drop(tmp);
        return Ok(());
    }
    let body_md = text(a.message)?;
    let client = Client::new(target)?;
    let path = client.project(&format!("/tasks/{}/comments", client::encode(&a.id)));
    let _: IgnoredAny = client.send(Method::POST, &path, &wire::NewComment { body_md })?;
    println!("commented on {}", a.id);
    Ok(())
}

/// A temp file for the comment, edited in place, then read back. The file is
/// returned live so a failed request can keep it; a failed editor drops it
/// (`comment not added`). A file the editor removed counts as empty text.
/// Unreadable text keeps the file through `keep`, naming the path itself, so
/// no `note:` line is printed.
fn from_editor(id: &str) -> Result<(TempFile, String)> {
    let tmp = TempFile::create(&format!("comment-{}", edit::safe_label(id)), "")?;
    editor::run_editor(tmp.path(), "comment not added", "-m")?;
    match std::fs::read_to_string(tmp.path()) {
        Ok(raw) => Ok((tmp, raw)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok((tmp, String::new())),
        Err(e) => {
            let path = tmp.keep();
            Err(anyhow!(
                "cannot read the comment from {}: {e}; the file is kept",
                path.display()
            ))
        }
    }
}

/// The comment text: `-m` as given, else stdin to the end when it is not a
/// terminal, else `empty comment`; trimmed, and blank is `empty comment`.
fn text(message: Option<String>) -> Result<String> {
    let raw = match message {
        Some(message) => message,
        None if !std::io::stdin().is_terminal() => {
            let mut buffer = String::new();
            std::io::stdin().read_to_string(&mut buffer)?;
            buffer
        }
        None => bail!("empty comment"),
    };
    let text = raw.trim();
    if text.is_empty() {
        bail!("empty comment");
    }
    Ok(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{exit, exit_code_for};

    #[test]
    fn a_blank_message_is_an_empty_comment() {
        let err = text(Some("  ".to_string())).unwrap_err();
        assert_eq!(err.to_string(), "empty comment");
        assert_eq!(exit_code_for(&err), exit::ERROR);
    }

    #[test]
    fn a_message_is_trimmed() {
        assert_eq!(text(Some(" x \n".to_string())).unwrap(), "x");
    }
}
