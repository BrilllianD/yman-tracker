//! `yman state` in cloud mode (cloud §6.2).
//!
//! One `GET /projects/<KEY>/state` answers `state_md`; this module prints it
//! as git mode prints `.yman/state.md`, adding the newline git mode's file
//! always carries, and says the same note when there is no state yet.
//! `state set` is a write, so it refuses here, before any request, until its
//! cloud arm lands.

use crate::cli::{StateAction, StateArgs};
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use anyhow::Result;

pub fn run(target: &Target, a: StateArgs) -> Result<()> {
    match a.action {
        Some(StateAction::Set(_)) => Err(super::refuse(target, "state set")),
        None => show(target),
    }
}

fn show(target: &Target) -> Result<()> {
    let client = Client::new(target)?;
    let state: wire::State = client.get(&client.project("/state"), &[])?;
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
