use crate::cli::DecideArgs;
use crate::decisions::{self, Fields};
use crate::repo::Context;
use crate::task;
use anyhow::{Result, bail};

fn one_line_flag(flag: &str, v: &str) -> Result<()> {
    if v.contains(task::is_unsafe_char) {
        bail!("invalid --{flag} value {v:?}; it must be one line with no control characters");
    }
    Ok(())
}

/// The values of one `decide`, checked and trimmed; no phase is `-`. Cloud
/// mode checks through it too.
pub(crate) fn checked(a: &DecideArgs) -> Result<Fields<'_>> {
    one_line_flag("message", &a.message)?;
    one_line_flag("why", &a.why)?;
    one_line_flag("evidence", &a.evidence)?;
    if let Some(p) = &a.phase {
        one_line_flag("phase", p)?;
    }

    let message = a.message.trim();
    let why = a.why.trim();
    let evidence = a.evidence.trim();
    if message.is_empty() {
        bail!("empty --message");
    }
    if why.is_empty() {
        bail!("empty --why");
    }
    if evidence.is_empty() {
        bail!("empty --evidence");
    }
    let Some((class, text)) = decisions::split_evidence(evidence) else {
        bail!(
            "invalid evidence {:?}; expected \"<class>: <text>\" with class measured, inferred or guess",
            a.evidence
        );
    };
    let phase = match a.phase.as_deref().map(str::trim) {
        Some(p) if !p.is_empty() => p,
        _ => "-",
    };

    Ok(Fields {
        phase,
        decision: message,
        why,
        evidence_class: class,
        evidence: text,
        result: a.result.as_str(),
    })
}

pub fn run(ctx: &mut Context, a: DecideArgs) -> Result<()> {
    let mut t = task::find(&ctx.ydir, &a.id)?;

    let fields = checked(&a)?;

    let backfilled = super::init::ensure_decisions_attribute(&ctx.ydir)?;
    let author = super::actor(ctx)?;
    decisions::append(
        &t.dir().join(task::DECISIONS_FILE),
        task::now(),
        &author,
        &fields,
    )?;

    t.touch();
    t.write_meta()?;
    ctx.wt.ok(&["add", "--", &t.rel()])?;
    if backfilled {
        ctx.wt.ok(&["add", "--", ".gitattributes"])?;
    }
    ctx.wt.commit(&format!("task({}): decide", t.id()))?;
    println!("decided on {}", t.id());
    Ok(())
}
