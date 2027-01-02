//! Picking up task commits that are already in the object store — after a
//! plain `git fetch`/`git pull`, or a hook firing one.
//!
//! Refresh never talks to the network and never rewrites local work: it only
//! fast-forwards, and only when that is trivially safe.
//!
//! Nearly every command runs this first, so the order of the checks is chosen
//! to keep the cheap ones in front: the two refs are read off disk, and each
//! question that costs a `git` process is asked only once the answers before
//! it say it still matters.
//!
//! A fast-forward moves `refs/yman/local` and the files of `.yman`, so it
//! takes the clone lock when this process does not hold it already. The lock
//! is tried without waiting: a busy lock skips the refresh and leaves the
//! worktree alone; after taking it, the refs and the dirty state are read
//! again because a writer may have finished in between.

use crate::cli::RefreshPolicy;
use crate::lock::{self, TryLock};
use crate::repo::{Context, LOCAL, REMOTE};
use anyhow::Result;

const LOCK_BUSY: &str = "another yman command in this clone is running, refresh skipped";

pub struct RefreshReport {
    pub applied: usize,
    pub skipped: Option<&'static str>,
}

impl RefreshReport {
    fn nothing() -> RefreshReport {
        RefreshReport {
            applied: 0,
            skipped: None,
        }
    }

    fn skip(why: &'static str) -> RefreshReport {
        RefreshReport {
            applied: 0,
            skipped: Some(why),
        }
    }
}

/// What the state of the two refs asks for.
enum Step {
    /// Nothing to pick up.
    Nothing,
    /// There is something, but taking it is not ours to decide.
    Skip(&'static str),
    /// `REMOTE` is strictly ahead; `LOCAL` can be fast-forwarded onto it.
    Behind,
}

/// Is the lazy policy in effect? Unset counts as lazy.
fn policy_is_lazy(ctx: &Context, again: bool) -> Result<bool> {
    let p = ctx.refresh_policy()?;
    if !again {
        p.warn();
    }
    Ok(p.value == RefreshPolicy::Lazy)
}

fn triage(ctx: &Context) -> Result<Step> {
    // Both come off disk, so a repository with nothing to do answers here for
    // free.
    let (Some(local), Some(remote)) = (ctx.resolve_ref(LOCAL)?, ctx.resolve_ref(REMOTE)?) else {
        return Ok(Step::Nothing); // nothing fetched yet
    };
    if local == remote {
        return Ok(Step::Nothing);
    }
    if !ctx.main.is_ancestor(LOCAL, REMOTE)? {
        // Diverged or ahead: only `sync` may decide what happens next.
        return Ok(Step::Skip("local has unpushed commits; run: yman sync"));
    }
    Ok(Step::Behind)
}

/// The refresh that runs before a command, subject to `yman.refresh`.
///
/// The policy is read last on purpose: it is a `git config` call, and it only
/// changes the outcome for a repository that is genuinely behind. A repository
/// that is up to date, or one holding unpushed work, never pays for it.
pub fn lazy(ctx: &Context, again: bool) -> Result<RefreshReport> {
    match triage(ctx)? {
        Step::Nothing => Ok(RefreshReport::nothing()),
        Step::Skip(why) => Ok(RefreshReport::skip(why)),
        Step::Behind if policy_is_lazy(ctx, again)? => fast_forward(ctx, true),
        Step::Behind => Ok(RefreshReport::nothing()),
    }
}

/// The refresh `yman refresh` asks for, which the policy does not gate.
pub fn refresh(ctx: &Context, quiet: bool) -> Result<RefreshReport> {
    match triage(ctx)? {
        Step::Nothing => Ok(RefreshReport::nothing()),
        Step::Skip(why) => Ok(RefreshReport::skip(why)),
        Step::Behind => fast_forward(ctx, quiet),
    }
}

/// Only reached with `REMOTE` known to be strictly ahead of `LOCAL`.
fn fast_forward(ctx: &Context, quiet: bool) -> Result<RefreshReport> {
    // Alive until the merge is done. A command that already holds the lock
    // must not open the file again: its own lock would read as busy.
    let _guard = if ctx.lock.is_some() {
        None
    } else {
        match lock::try_acquire(ctx)? {
            TryLock::Busy => return Ok(RefreshReport::skip(LOCK_BUSY)),
            TryLock::Unavailable => None,
            TryLock::Taken(guard) => {
                // A writer may have finished since the refs were read.
                match triage(ctx)? {
                    Step::Nothing => return Ok(RefreshReport::nothing()),
                    Step::Skip(why) => return Ok(RefreshReport::skip(why)),
                    Step::Behind => Some(guard),
                }
            }
        }
    };

    // The caller prints the reason, once; `quiet` callers print nothing.
    if ctx.wt.is_dirty()? {
        return Ok(RefreshReport::skip(
            ".yman has uncommitted changes, refresh skipped",
        ));
    }

    let n = ctx.main.count(&format!("{LOCAL}..{REMOTE}"))?;
    ctx.wt.ok(&["merge", "-q", "--ff-only", REMOTE])?;
    if !quiet {
        eprintln!("note: refreshed {n} new commit(s)");
    }
    Ok(RefreshReport {
        applied: n,
        skipped: None,
    })
}
