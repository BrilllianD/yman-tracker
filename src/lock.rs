//! One advisory lock per clone, so two yman processes never write the task
//! history at once.
//!
//! - Writers take it (`Cmd::takes_lock`) in `main`, after discovery and
//!   before preflight, and hold it until the process exits, autosync
//!   included.
//! - A reader takes it only to fast-forward, and only when it is free:
//!   `try_acquire` never waits and never prints. A busy lock skips the
//!   refresh; a filesystem that cannot lock lets the reader go on.
//! - The kernel drops the lock when the process ends, crash included, so
//!   there is no stale-lock handling and no PID bookkeeping. The file is
//!   never removed.
//! - A command holding the lock must never spawn a `yman` that takes it.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::PathBuf;

use anyhow::{Result, bail};

use crate::repo::Context;

pub const LOCK_FILE: &str = "yman.lock";

/// Held for the life of the process; dropping it (or the process dying)
/// releases the lock.
pub struct Lock {
    _file: File,
}

/// `ENOLCK`: Linux reports it for a filesystem that cannot lock (NFS without
/// lockd) instead of `Unsupported`. std has no `ErrorKind` for it and the
/// crate takes no libc, so the number is spelled out.
#[cfg(target_os = "linux")]
const ENOLCK: i32 = 37;

/// Does this error mean the filesystem cannot lock at all, as opposed to a
/// real failure?
fn cannot_lock_here(e: &std::io::Error) -> bool {
    #[cfg(target_os = "linux")]
    if e.raw_os_error() == Some(ENOLCK) {
        return true;
    }
    e.kind() == ErrorKind::Unsupported
}

/// What `try_acquire` found when it asked for the lock.
pub enum TryLock {
    /// Ours until the guard is dropped.
    Taken(Lock),
    /// Another yman holds it.
    Busy,
    /// No lock can be had here (the filesystem cannot lock, or there is no
    /// private git dir); the caller goes on unserialised.
    Unavailable,
}

/// Open the lock file. `Ok(None)` when there is no private git dir or it is
/// gone (preflight reports the real problem).
fn open(ctx: &Context) -> Result<Option<(File, PathBuf)>> {
    let Some(dir) = ctx.wt_gitdir.as_deref() else {
        return Ok(None);
    };
    let path = dir.join(LOCK_FILE);
    let file = match OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => bail!("cannot lock {}: {e}", path.display()),
    };
    Ok(Some((file, path)))
}

/// Sort a `try_lock` answer. Only the two "cannot lock here" cases let a
/// caller go on; every other error is a real failure.
fn outcome(file: File, got: Result<(), TryLockError>) -> std::io::Result<TryLock> {
    match got {
        Ok(()) => Ok(TryLock::Taken(Lock { _file: file })),
        Err(TryLockError::WouldBlock) => Ok(TryLock::Busy),
        Err(TryLockError::Error(e)) if cannot_lock_here(&e) => Ok(TryLock::Unavailable),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Take the lock if it is free. Never waits and never prints.
pub fn try_acquire(ctx: &Context) -> Result<TryLock> {
    let Some((file, path)) = open(ctx)? else {
        return Ok(TryLock::Unavailable);
    };
    let got = file.try_lock();
    match outcome(file, got) {
        Ok(found) => Ok(found),
        Err(e) => bail!("cannot lock {}: {e}", path.display()),
    }
}

/// Take the lock, waiting for another yman to finish when it is held.
///
/// `Ok(None)` when `.yman` is not our worktree (preflight then reports the
/// real problem) or when the filesystem cannot lock (after a warning).
pub fn acquire(ctx: &Context) -> Result<Option<Lock>> {
    let Some((file, path)) = open(ctx)? else {
        return Ok(None);
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(Lock { _file: file })),
        Err(TryLockError::WouldBlock) => {
            eprintln!("note: waiting for another yman command in this clone to finish");
            match file.lock() {
                Ok(()) => Ok(Some(Lock { _file: file })),
                Err(e) => bail!("cannot lock {}: {e}", path.display()),
            }
        }
        Err(TryLockError::Error(e)) if cannot_lock_here(&e) => {
            eprintln!(
                "warning: cannot lock {}: {e}; not serialising with other yman commands",
                path.display()
            );
            Ok(None)
        }
        Err(TryLockError::Error(e)) => bail!("cannot lock {}: {e}", path.display()),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn enolck_and_unsupported_mean_the_filesystem_cannot_lock() {
        assert!(cannot_lock_here(&std::io::Error::from_raw_os_error(ENOLCK)));
        assert!(cannot_lock_here(&ErrorKind::Unsupported.into()));
        assert!(!cannot_lock_here(&ErrorKind::PermissionDenied.into()));
    }

    #[test]
    fn a_try_lock_sorts_its_answers() {
        let file = || File::open("/dev/null").unwrap();
        assert!(matches!(outcome(file(), Ok(())), Ok(TryLock::Taken(_))));
        assert!(matches!(
            outcome(file(), Err(TryLockError::WouldBlock)),
            Ok(TryLock::Busy)
        ));
        assert!(matches!(
            outcome(
                file(),
                Err(TryLockError::Error(std::io::Error::from_raw_os_error(
                    ENOLCK
                )))
            ),
            Ok(TryLock::Unavailable)
        ));
        assert!(matches!(
            outcome(
                file(),
                Err(TryLockError::Error(ErrorKind::Unsupported.into()))
            ),
            Ok(TryLock::Unavailable)
        ));
        assert!(
            outcome(
                file(),
                Err(TryLockError::Error(ErrorKind::PermissionDenied.into()))
            )
            .is_err()
        );
    }
}
