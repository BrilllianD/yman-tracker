//! `yman comment` in cloud mode (cloud §6.2, api §8.6): one `POST` to the
//! task's comments, then `commented on <id>`.
//!
//! `-e` is refused until Slice 23. The text is read and checked before the
//! client is built, so a blank comment costs no request.

use crate::cli::CommentArgs;
use crate::cloud::Target;
use crate::cloud::client::{self, Client};
use crate::cloud::wire;
use crate::errors::NotFound;
use anyhow::{Result, bail};
use serde::de::IgnoredAny;
use std::io::{IsTerminal, Read};
use ureq::http::Method;

pub(super) fn run(target: &Target, a: CommentArgs) -> Result<()> {
    if a.edit {
        return Err(super::refuse(target, "comment -e"));
    }
    if a.id.is_empty() {
        return Err(NotFound::new(format!("task {} not found", a.id)).into());
    }
    let body_md = text(a.message)?;
    let client = Client::new(target)?;
    let path = client.project(&format!("/tasks/{}/comments", client::encode(&a.id)));
    let _: IgnoredAny = client.send(Method::POST, &path, &wire::NewComment { body_md })?;
    println!("commented on {}", a.id);
    Ok(())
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
