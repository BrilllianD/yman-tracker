//! `yman plan` in cloud mode (cloud §9.3).
//!
//! One `GET /projects/<KEY>/tasks/<id>/plan`: the head task, the per-status
//! counts and the open steps, already filtered, sorted and limited by the
//! server. `total` is the sum of the counts, which the server counts before
//! hiding closed steps, as git mode does. The head task may come back from
//! another project; it prints as `<KEY>-<local id>` and the id given on the
//! command line gets the stderr note.

use crate::cli::PlanArgs;
use crate::cloud::Target;
use crate::cloud::client::{self, Client};
use crate::cloud::wire;
use crate::commands::plan;
use anyhow::Result;

pub fn run(target: &Target, a: PlanArgs) -> Result<()> {
    let mut query: Vec<(&'static str, String)> = Vec::new();
    if a.all {
        query.push(("all", "true".to_string()));
    }
    if let Some(n) = a.limit {
        query.push(("limit", n.to_string()));
    }
    if a.long {
        query.push(("long", "true".to_string()));
    }

    let client = Client::new(target)?;
    let path = client.project(&format!("/tasks/{}/plan", client::encode(&a.id)));
    let answer: wire::Plan = client.get_task(&a.id, &path, &query)?;

    if let Some(note) = wire::moved_note(
        &a.id,
        &target.project,
        &answer.task.project_key,
        &answer.task.local_id,
    ) {
        eprintln!("{note}");
    }

    let counts: Vec<(String, usize)> = answer
        .counts
        .into_iter()
        .map(|count| (count.status, count.tasks))
        .collect();
    let total: usize = counts.iter().map(|(_, n)| n).sum();
    let steps: Vec<plan::Step> = answer
        .steps
        .into_iter()
        .map(|step| plan::Step {
            row: step.row.view(&target.project),
            waits_on: step.waits_on,
        })
        .collect();
    let head = answer.task.view(&target.project);

    if a.json {
        plan::print_json(&head, &counts, &steps, a.long);
    } else {
        plan::print_text(&head, &counts, total, &steps, a.long);
    }
    Ok(())
}
