//! `yman state` in cloud mode (cloud §6.2).
//!
//! One `GET /api/projects/state/get` answers `state_md`; this module prints it
//! as git mode prints `.yman/state.md`, adding the newline git mode's file
//! always carries, and says the same note when there is no state yet.
//! `state set` is one `/api/projects/state/update` with the trimmed text and
//! prints `state updated`; the server adds nothing back, so no newline is sent.

use crate::cli::{StateAction, StateArgs, StateSetArgs};
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::commands;
use anyhow::{Result, bail};
use serde::de::IgnoredAny;

pub fn run(target: &Target, a: StateArgs) -> Result<()> {
    let StateArgs { action } = a;
    match action {
        Some(StateAction::Set(s)) => set(target, s),
        None => show(target),
    }
}

fn show(target: &Target) -> Result<()> {
    let client = Client::new(target)?;
    let state: wire::State = client.read(
        "/projects/state/get",
        &[("project", target.project.clone())],
    )?;
    if state.state_md.trim().is_empty() {
        eprintln!("note: no project state yet; write one with yman state set -m <text>");
        return Ok(());
    }
    print!("{}", state.state_md);
    if !state.state_md.ends_with('\n') {
        println!();
    }
    Ok(())
}

fn set(target: &Target, a: StateSetArgs) -> Result<()> {
    let StateSetArgs { message, body_file } = a;
    let text = match (message, body_file) {
        (Some(m), _) => m,
        (None, Some(path)) => commands::read_text_source(&path)?,
        (None, None) => bail!("empty state"),
    };
    let text = text.trim();
    if text.is_empty() {
        bail!("empty state");
    }
    let client = Client::new(target)?;
    let _: IgnoredAny = client.send(
        "/projects/state/update",
        &wire::InProject {
            project: &target.project,
            body: wire::NewState {
                state_md: text.to_string(),
            },
        },
    )?;
    println!("state updated");
    Ok(())
}
