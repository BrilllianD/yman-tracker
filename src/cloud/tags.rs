//! `yman tags` in cloud mode (cloud §6.1).
//!
//! One `GET /projects/<KEY>/tags` answers the bare array the server has
//! already folded and sorted; this module maps it to the git-mode count pairs
//! in that order and calls the git printer. `rename` and `rm` are writes, so
//! they refuse here, before any request, until their cloud arms land.

use crate::cli::{TagsAction, TagsArgs};
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::commands::tags;
use anyhow::Result;

pub fn run(target: &Target, a: TagsArgs) -> Result<()> {
    match a.action {
        Some(TagsAction::Rename(_)) => Err(super::refuse(target, "tags rename")),
        Some(TagsAction::Rm(_)) => Err(super::refuse(target, "tags rm")),
        None => list(target, a.json),
    }
}

fn list(target: &Target, json: bool) -> Result<()> {
    let client = Client::new(target)?;
    let answer: Vec<wire::TagCount> = client.get(&client.project("/tags"), &[])?;
    let counts: Vec<(String, usize)> = answer.into_iter().map(|t| (t.tag, t.tasks)).collect();
    if json {
        tags::print_json(&counts);
    } else {
        tags::print_table(&counts);
    }
    Ok(())
}
