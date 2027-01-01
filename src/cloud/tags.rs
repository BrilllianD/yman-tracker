//! `yman tags` in cloud mode (cloud §6.1).
//!
//! One `GET /api/projects/tags/list` answers the tags the server has already
//! folded and sorted; this module maps it to the git-mode count pairs
//! in that order and calls the git printer. `rename` and `rm` are one `POST`
//! each; the answer names the changed tasks, and each gets git mode's line, in
//! the server's order.

use crate::cli::{TagRenameArgs, TagRmArgs, TagsAction, TagsArgs};
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::commands;
use crate::commands::tags;
use crate::tags as values;
use anyhow::Result;

pub fn run(target: &Target, a: TagsArgs) -> Result<()> {
    let TagsArgs { action, json } = a;
    match action {
        Some(TagsAction::Rename(r)) => rename(target, r),
        Some(TagsAction::Rm(r)) => remove(target, r),
        None => list(target, json),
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
    let TagRenameArgs { old, new } = a;
    let old = values::normalize(&old)?;
    let new = values::normalize(&new)?;
    if old == new {
        println!("no changes");
        return Ok(());
    }
    let client = Client::new(target)?;
    let answer: wire::TagsRenamed = client.send(
        "/projects/tags/rename",
        &wire::InProject {
            project: &target.project,
            body: wire::TagRename {
                from: old.clone(),
                to: new.clone(),
            },
        },
    )?;
    if answer.tasks == 0 {
        println!("no changes");
    } else {
        for id in &answer.items {
            // A task that had `new` already only loses `old`.
            if answer.already_tagged.contains(id) {
                println!("{id}: tags -{old}");
            } else {
                println!("{id}: tags +{new} -{old}");
            }
        }
    }
    Ok(())
}

fn remove(target: &Target, a: TagRmArgs) -> Result<()> {
    let TagRmArgs { tag, force } = a;
    let tag = values::normalize(&tag)?;
    let client = Client::new(target)?;
    if !force {
        // Asked only once the count is known, as git mode does: confirming a
        // removal without knowing it touches forty tasks is not consent.
        let counts: wire::Items<wire::TagCount> = client.read(
            "/projects/tags/list",
            &[("project", target.project.clone())],
        )?;
        let n = counts
            .items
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
        "/projects/tags/remove",
        &wire::InProject {
            project: &target.project,
            body: wire::TagRemove { tag: tag.clone() },
        },
    )?;
    if answer.tasks == 0 {
        println!("no changes");
    } else {
        for id in &answer.items {
            println!("{id}: tags -{tag}");
        }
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
    fn the_prompt_counts_one_task_out() {
        assert_eq!(tasks(1), "1 task");
        assert_eq!(tasks(2), "2 tasks");
        assert_eq!(tasks(0), "0 tasks");
    }
}
