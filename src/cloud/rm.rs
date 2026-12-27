//! `yman rm` in cloud mode (cloud §6.2, api §8.7): one `/api/tasks/delete`,
//! then the server's notes and `removed <id>`, git mode's order.
//!
//! Without `-f` the task is read first, as git mode's `find` does: a missing
//! id is exit 4 before the terminal check, a task the server moved names its
//! new id on stderr, and the same confirmation runs. With `-f` only the
//! delete is sent. The id prints as given; the answer names none.

use crate::cli::RmArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::commands;
use crate::errors::NotFound;
use anyhow::Result;

pub(super) fn run(target: &Target, a: RmArgs) -> Result<()> {
    if a.id.is_empty() {
        return Err(NotFound::new(format!("task {} not found", a.id)).into());
    }
    let client = Client::new(target)?;
    if !a.force {
        let detail: wire::Detail = client.read_task("/tasks/get", &a.id, &[])?;
        let shown = wire::display_id(&target.project, &detail.project_key, &detail.local_id);
        if let Some(note) = wire::moved_note(
            &a.id,
            &target.project,
            &detail.project_key,
            &detail.local_id,
        ) {
            eprintln!("{note}");
        }
        commands::confirm_remove(&prompt(&shown, &detail.title))?;
    }
    let answer: wire::Removed = client.send(
        "/tasks/delete",
        &wire::OnTask {
            task: &a.id,
            project: &target.project,
            body: serde_json::Map::new(),
        },
    )?;
    wire::print_notes(&answer.notes);
    println!("removed {}", a.id);
    Ok(())
}

/// The confirmation question, worded as git mode words it: the display id
/// and the raw title.
fn prompt(id: &str, title: &str) -> String {
    format!("remove task {id} \"{title}\"?")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_carries_the_raw_title() {
        assert_eq!(
            prompt("14", "Fix \"login\""),
            "remove task 14 \"Fix \"login\"\"?"
        );
    }
}
