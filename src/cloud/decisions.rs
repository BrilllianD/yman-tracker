//! `yman decisions` in cloud mode: one `/api/tasks/decisions/list`, printed by
//! git mode's printer in the order the server sends. The records carry actor
//! uuids, so one `GET /api/actors/list?disabled=true` names them when a record
//! holds any.

use crate::cli::DecisionsArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::commands::decisions::print;
use crate::decisions::Decision;
use crate::errors::NotFound;
use crate::task::format_ts;
use anyhow::Result;
use std::collections::HashMap;

pub(super) fn run(target: &Target, a: DecisionsArgs) -> Result<()> {
    let DecisionsArgs { task, tail, json } = a;
    const PATH: &str = "/tasks/decisions/list";
    let tail = tail.map(|n| ("tail", n.to_string()));
    if let Some(id) = &task
        && id.is_empty()
    {
        return Err(NotFound::new(format!("task {id} not found")).into());
    }
    let client = Client::new(target)?;
    let list: wire::Items<wire::Decision> = match &task {
        Some(id) => client.read_task(PATH, id, tail.as_slice())?,
        None => {
            let mut query = vec![("project", target.project.clone())];
            query.extend(tail);
            client.read(PATH, &query)?
        }
    };

    let actors: HashMap<String, String> = if list.items.iter().any(|d| d.author_id.is_some()) {
        let actors: wire::Items<wire::ActorRef> =
            client.read("/actors/list", &[("disabled", "true".to_string())])?;
        actors
            .items
            .into_iter()
            .map(|actor| (actor.id, actor.handle))
            .collect()
    } else {
        HashMap::new()
    };

    if let (Some(given), Some(first)) = (&task, list.items.first())
        && let Some(note) =
            wire::moved_note(given, &target.project, &first.project_key, &first.local_id)
    {
        eprintln!("{note}");
    }

    let rows: Vec<(String, Decision)> = list
        .items
        .into_iter()
        .map(|d| {
            let id = wire::display_id(&target.project, &d.project_key, &d.local_id);
            let row = Decision {
                ts: format_ts(&d.created_at),
                author: wire::actor_name(&d.author_id, &d.author_raw, &actors)
                    .unwrap_or_else(|| "-".to_string()),
                phase: d.phase.unwrap_or_else(|| "-".to_string()),
                decision: d.decision,
                why: d.why,
                evidence_class: d.evidence_class,
                evidence: d.evidence,
                result: d.result,
            };
            (id, row)
        })
        .collect();
    print(&rows, json);
    Ok(())
}
