//! `yman decide` in cloud mode: git mode's checks, one
//! `/api/tasks/decisions/create`, then `decided on <id>`.

use crate::cli::DecideArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::commands::decide::checked;
use crate::errors::NotFound;
use anyhow::Result;
use serde::de::IgnoredAny;

pub(super) fn run(target: &Target, a: DecideArgs) -> Result<()> {
    // `checked` reads every field but the id.
    let DecideArgs {
        id,
        message: _,
        why: _,
        evidence: _,
        phase: _,
        result: _,
    } = &a;
    if id.is_empty() {
        return Err(NotFound::new(format!("task {} not found", id)).into());
    }
    let fields = checked(&a)?;
    let client = Client::new(target)?;
    let _: IgnoredAny = client.send(
        "/tasks/decisions/create",
        &wire::OnTask {
            task: id,
            project: &target.project,
            body: wire::NewDecision {
                decision: fields.decision,
                why: fields.why,
                evidence_class: fields.evidence_class,
                evidence: fields.evidence,
                phase: (fields.phase != "-").then_some(fields.phase),
                result: fields.result,
            },
        },
    )?;
    println!("decided on {}", id);
    Ok(())
}
