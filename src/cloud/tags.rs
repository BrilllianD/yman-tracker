//! `yman tags` in cloud mode (cloud §6.1).
//!
//! One `GET /api/projects/tags/list` answers the tags the server has already
//! folded and sorted; this module maps it to the git-mode count pairs
//! in that order and calls the git printer. `rename` and `rm` are one `POST`
//! each; the server answers only how many tasks it changed, so the command
//! prints one summary line instead of git mode's per-task lines until the
//! server reports the changed tasks (server yman #103).

use crate::cli::{TagRenameArgs, TagRmArgs, TagsAction, TagsArgs};
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::commands;
use crate::commands::tags;
use crate::tags as values;
use anyhow::Result;
use ureq::http::Method;

pub fn run(target: &Target, a: TagsArgs) -> Result<()> {
    match a.action {
        Some(TagsAction::Rename(r)) => rename(target, r),
        Some(TagsAction::Rm(r)) => remove(target, r),
        None => list(target, a.json),
    }
}

fn list(target: &Target, json: bool) -> Result<()> {
    let client = Client::new(target)?;
    let answer: wire::Items<wire::TagCount> = client.read(
        "/projects/tags/list",
        &[("project", target.project.clone())],
    )?;
    let counts: Vec<(String, usize)> = answer.items.into_iter().map(|t| (t.tag, t.tasks)).collect();
    if json {
        tags::print_json(&counts);
    } else {
        tags::print_table(&counts);
    }
    Ok(())
}

fn rename(target: &Target, a: TagRenameArgs) -> Result<()> {
    let old = values::normalize(&a.old)?;
    let new = values::normalize(&a.new)?;
    if old == new {
        println!("no changes");
        return Ok(());
    }
    let client = Client::new(target)?;
    let answer: wire::TagsEdited = client.send(
        Method::POST,
        &client.project("/tags/rename"),
        &wire::TagRename {
            from: old.clone(),
            to: new.clone(),
        },
    )?;
    if answer.tasks == 0 {
        println!("no changes");
    } else {
        println!("renamed tag {old} to {new} on {}", tasks(answer.tasks));
    }
    Ok(())
}

fn remove(target: &Target, a: TagRmArgs) -> Result<()> {
    let tag = values::normalize(&a.tag)?;
    let client = Client::new(target)?;
    if !a.force {
        // Asked only once the count is known, as git mode does: confirming a
        // removal without knowing it touches forty tasks is not consent.
        let counts: Vec<wire::TagCount> = client.get(&client.project("/tags"), &[])?;
        let n = counts
            .iter()
            .find(|count| count.tag == tag)
            .map_or(0, |count| count.tasks);
        if n == 0 {
            println!("no changes");
            return Ok(());
        }
        commands::confirm_remove(&format!("remove tag \"{tag}\" from {}?", tasks(n)))?;
    }
    let answer: wire::TagsEdited = client.send(
        Method::POST,
        &client.project("/tags/remove"),
        &wire::TagRemove { tag: tag.clone() },
    )?;
    if answer.tasks == 0 {
        println!("no changes");
    } else {
        println!("removed tag {tag} from {}", tasks(answer.tasks));
    }
    Ok(())
}

/// `7 tasks`, but `1 task`, worded as git mode words it.
fn tasks(n: usize) -> String {
    if n == 1 {
        "1 task".to_string()
    } else {
        format!("{n} tasks")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_counts_one_task_out() {
        assert_eq!(tasks(1), "1 task");
        assert_eq!(tasks(2), "2 tasks");
        assert_eq!(tasks(0), "0 tasks");
    }
}
