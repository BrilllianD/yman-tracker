//! `yman claim`: take a task, or fail and change nothing.
//!
//! `set` and `start` are last-write-wins, so two clones can both "take" a task
//! and learn about it at the next sync. Here the push decides: git moves
//! `refs/tasks/main` only when nobody else has since our fetch, so a claim that
//! was pushed was made on the newest history. A rejected push drops the claim
//! commit, and the check runs again on what origin has now.

use crate::cli::{ClaimArgs, SetArgs};
use crate::errors::Taken;
use crate::plan::BLOCKED;
use crate::repo::{Context, LOCAL, REMOTE};
use crate::task;
use crate::transport::{PUSH_ATTEMPTS, PushResult, push};
use anyhow::{Context as _, Result, bail};

use super::{set, sync};

pub fn run(ctx: &mut Context, a: ClaimArgs) -> Result<()> {
    // Checked before the network: neither depends on what origin has.
    let who = match a.assignee {
        Some(v) => super::assignee_arg(v)?,
        None => super::assignee_arg(super::actor(ctx)?)?,
    };
    let Some(who) = who else {
        bail!("claim needs an assignee; pass -a <who>");
    };
    if a.message.as_deref().is_some_and(|m| m.trim().is_empty()) {
        bail!("empty comment");
    }

    if ctx.origin_url()?.is_none() {
        // This clone is the whole tracker, and its lock is held.
        check_free(ctx, &a.id, &who)?;
        let lines = commit(ctx, &a.id, &who, a.message)?;
        set::print_changes(&a.id, &lines);
        return Ok(());
    }

    sync::snapshot_dirty(ctx)?;
    for _ in 0..PUSH_ATTEMPTS {
        let pulled = sync::pull(ctx, "nothing claimed: fetch failed")?;
        // The id now names somebody else's task; the one meant here moved.
        if let Some((old, new)) = pulled.renumbered.iter().find(|(old, _)| *old == a.id) {
            bail!("nothing claimed: task {old} is now {new}; run: yman claim {new}");
        }
        check_free(ctx, &a.id, &who)?;

        let Some(before) = ctx.resolve_ref(LOCAL)? else {
            bail!("nothing claimed: {LOCAL} does not exist");
        };
        let published = ctx.resolve_ref(REMOTE)?;
        let lines = commit(ctx, &a.id, &who, a.message.clone())?;
        match push(ctx) {
            Ok(PushResult::Ok(sha) | PushResult::UpToDate(sha)) => {
                set::print_changes(&a.id, &lines);
                let range = match published {
                    Some(r) => format!("{r}..{sha}"),
                    None => sha,
                };
                // The claim is published: a count that fails must not fail it.
                if let Ok(n) = ctx.main.count(&range) {
                    eprintln!("note: pushed {n} task commit(s)");
                }
                sync::poke_mirror(ctx);
                return Ok(());
            }
            Ok(PushResult::Rejected) => drop_claim(ctx, &before)?,
            Err(e) => {
                drop_claim(ctx, &before)?;
                return Err(e.context("nothing claimed"));
            }
        }
    }
    bail!(
        "nothing claimed: origin keeps moving; retry yman claim {}",
        a.id
    )
}

/// Fail with [`Taken`] unless the task waits for somebody to start it and
/// belongs to nobody else. A started task is refused for its own assignee too:
/// several sessions may share one name.
fn check_free(ctx: &Context, id: &str, who: &str) -> Result<()> {
    let t = task::find(&ctx.ydir, id)?;
    let cfg = ctx.config();
    let status = t.meta.status.as_str();
    let owner = t
        .meta
        .assignee
        .as_deref()
        .filter(|a| !task::is_unassigned(a));
    let started = status == cfg.start_status() || status == BLOCKED || cfg.is_terminal(status);
    if !started && owner.is_none_or(|o| o == who) {
        return Ok(());
    }
    let owner = match owner {
        Some(o) => format!("assigned to {}", task::one_line(o)),
        None => "unassigned".to_string(),
    };
    Err(Taken::new(format!("task {id} is taken: {status}, {owner}")).into())
}

/// The claim is an ordinary `set` commit, so `log` and older versions read it.
fn commit(ctx: &mut Context, id: &str, who: &str, message: Option<String>) -> Result<Vec<String>> {
    let status = ctx.config().start_status().to_string();
    let applied = set::commit(
        ctx,
        SetArgs {
            id: id.to_string(),
            status: Some(status),
            assignee: Some(who.to_string()),
            message,
            priority: None,
            body: None,
            body_file: None,
            title: None,
            kind: None,
            no_assignee: false,
            tag: vec![],
            untag: vec![],
            link: vec![],
            unlink: vec![],
            relate: vec![],
            unrelate: vec![],
            waits_on: vec![],
        },
    )?;
    Ok(applied.lines)
}

/// Take back the unpublished claim commit. `before` is the commit under it, the
/// clone lock is held, and `snapshot_dirty` left nothing uncommitted, so the
/// reset discards the claim and nothing else.
fn drop_claim(ctx: &Context, before: &str) -> Result<()> {
    ctx.wt
        .ok(&["reset", "-q", "--hard", before])
        .context("the claim was not published and could not be dropped; run: yman sync")?;
    Ok(())
}
