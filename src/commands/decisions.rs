use crate::cli::DecisionsArgs;
use crate::decisions::{self, Decision};
use crate::json;
use crate::repo::Context;
use crate::task;
use anyhow::Result;

pub fn run(ctx: &mut Context, a: DecisionsArgs) -> Result<()> {
    let mut rows: Vec<(String, Decision)> = Vec::new();
    let mut gather = |id: &str, dir: &std::path::Path, rel: &str| {
        for d in decisions::read_for_display(dir, rel) {
            rows.push((id.to_string(), d));
        }
    };
    match &a.task {
        Some(id) => {
            let t = task::find(&ctx.ydir, id)?;
            gather(t.id(), &t.dir(), &t.rel());
        }
        None => {
            for (sd, name, folder) in task::task_dirs(&ctx.ydir)? {
                let rel = task::rel_of(sd.as_deref(), &name);
                gather(&folder.id, &ctx.ydir.join(&rel), &rel);
            }
        }
    }
    decisions::sort_by_time(&mut rows, |r| r.1.ts.as_str());
    if let Some(n) = a.tail {
        rows.drain(..rows.len().saturating_sub(n));
    }
    print(&rows, a.json);
    Ok(())
}

/// The text blocks, or the JSON array, of rows already in order. Cloud mode
/// prints through it too.
pub(crate) fn print(rows: &[(String, Decision)], json: bool) {
    if json {
        println!(
            "{}",
            json::array(rows.iter().map(|(id, d)| {
                json::Object::new()
                    .str("id", id)
                    .str("ts", &d.ts)
                    .str("author", &d.author)
                    .opt("phase", (d.phase != "-").then_some(d.phase.as_str()))
                    .str("decision", &d.decision)
                    .str("why", &d.why)
                    .str("evidence_class", &d.evidence_class)
                    .str("evidence", &d.evidence)
                    .str("result", &d.result)
                    .finish()
            }))
        );
    } else {
        for (n, (id, d)) in rows.iter().enumerate() {
            if n > 0 {
                println!();
            }
            println!("{}  {id}  {}  {}  {}", d.ts, d.author, d.result, d.phase);
            println!("  decision: {}", d.decision);
            println!("  why: {}", d.why);
            println!("  evidence: {}: {}", d.evidence_class, d.evidence);
        }
    }
}
