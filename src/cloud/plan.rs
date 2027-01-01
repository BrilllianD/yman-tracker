//! `yman plan` in cloud mode (cloud §9.3).
//!
//! One `GET /api/tasks/plan`: the head task, the per-status
//! counts and the open steps, already filtered, sorted and limited by the
//! server. `total` is the sum of the counts, which the server counts before
//! hiding closed steps, as git mode does. The head task may come back from
//! another project; it prints as `<KEY>-<local id>` and the id given on the
//! command line gets the stderr note.

use crate::cli::PlanArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::commands::plan;
use anyhow::Result;

pub fn run(target: &Target, a: PlanArgs) -> Result<()> {
    let PlanArgs {
        id,
        all,
        limit,
        long,
        json,
    } = a;
    let query = wire::common_query(all, limit, long);

    let client = Client::new(target)?;
    let answer: wire::Plan = client.read_task("/tasks/plan", &id, &query)?;

    if let Some(note) = wire::moved_note(
        &id,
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
            row: step.row.view(&target.project, &target.url),
            waits_on: step.waits_on,
        })
        .collect();
    let head = answer.task.view(&target.project, &target.url);

    if json {
        plan::print_json(&head, &counts, &steps, long);
    } else {
        plan::print_text(&head, &counts, total, &steps, long);
    }
    Ok(())
}
