//! Error types and the process exit-code mapping.
//!
//! Everything in the crate returns `anyhow::Result`. Four failures carry a
//! code of their own so scripts can branch without parsing stderr: a command
//! that cannot finish because a sync merge is unresolved returns a
//! [`MergePending`] (exit 3), a task id that matches nothing returns a
//! [`NotFound`] (exit 4), a cloud server that cannot be reached or
//! answers `5xx` returns an [`Unreachable`] (exit 5, cloud mode only), and a
//! `claim` on a task that is not free returns a [`Taken`] (exit 6). `main`
//! recognises them by downcasting; returning the same text as a plain
//! `anyhow` error silently degrades it to 1.

use std::fmt;

/// Failure exit codes. Success is 0 and usage errors (2) come from clap.
pub mod exit {
    pub const ERROR: i32 = 1;
    pub const MERGE_PENDING: i32 = 3;
    pub const NOT_FOUND: i32 = 4;
    pub const UNREACHABLE: i32 = 5;
    pub const TAKEN: i32 = 6;
}

/// Marker error for "a merge is in progress and must be resolved first".
#[derive(Debug)]
pub struct MergePending(pub String);

impl MergePending {
    pub fn new(msg: impl Into<String>) -> Self {
        MergePending(msg.into())
    }
}

impl fmt::Display for MergePending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MergePending {}

/// Marker error for "no task has this id". A broken or duplicated folder is
/// not this: the id exists, the repository needs repair, exit 1.
#[derive(Debug)]
pub struct NotFound(pub String);

impl NotFound {
    pub fn new(msg: impl Into<String>) -> Self {
        NotFound(msg.into())
    }
}

impl fmt::Display for NotFound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotFound {}

/// Marker error for "the cloud server could not be reached or failed". Cloud
/// mode only: git mode never produces exit 5.
#[derive(Debug)]
pub struct Unreachable(pub String);

impl Unreachable {
    /// Only cloud code constructs this marker; `exit_code_for` recognises it
    /// in both builds.
    #[cfg(feature = "cloud")]
    pub fn new(msg: impl Into<String>) -> Self {
        Unreachable(msg.into())
    }
}

impl fmt::Display for Unreachable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unreachable {}

/// Marker error for "`claim` found the task taken": closed, blocked, already
/// started, or somebody else's. Nothing was changed.
#[derive(Debug)]
pub struct Taken(pub String);

impl Taken {
    pub fn new(msg: impl Into<String>) -> Self {
        Taken(msg.into())
    }
}

impl fmt::Display for Taken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Taken {}

/// The exit code an error should produce.
pub fn exit_code_for(err: &anyhow::Error) -> i32 {
    if err.downcast_ref::<MergePending>().is_some() {
        exit::MERGE_PENDING
    } else if err.downcast_ref::<NotFound>().is_some() {
        exit::NOT_FOUND
    } else if err.downcast_ref::<Unreachable>().is_some() {
        exit::UNREACHABLE
    } else if err.downcast_ref::<Taken>().is_some() {
        exit::TAKEN
    } else {
        exit::ERROR
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    #[test]
    fn a_plain_error_exits_1() {
        assert_eq!(exit_code_for(&anyhow::anyhow!("x")), exit::ERROR);
    }

    #[test]
    fn merge_pending_keeps_exit_3_through_context() {
        let one = anyhow::Error::from(MergePending::new("m")).context("outer");
        assert_eq!(exit_code_for(&one), exit::MERGE_PENDING);
        let two = anyhow::Error::from(MergePending::new("m"))
            .context("a")
            .context("b");
        assert_eq!(exit_code_for(&two), exit::MERGE_PENDING);
    }

    #[test]
    fn not_found_keeps_exit_4_through_context() {
        let one = anyhow::Error::from(NotFound::new("t")).context("outer");
        assert_eq!(exit_code_for(&one), exit::NOT_FOUND);
        let two = anyhow::Error::from(NotFound::new("t"))
            .context("a")
            .context("b");
        assert_eq!(exit_code_for(&two), exit::NOT_FOUND);
        let r: anyhow::Result<()> = Err(NotFound::new("t").into());
        assert_eq!(
            exit_code_for(&r.context("ctx").unwrap_err()),
            exit::NOT_FOUND
        );
    }

    #[test]
    fn taken_keeps_exit_6_through_context() {
        let one = anyhow::Error::from(Taken::new("t")).context("outer");
        assert_eq!(exit_code_for(&one), exit::TAKEN);
    }

    #[cfg(feature = "cloud")]
    #[test]
    fn unreachable_keeps_exit_5_through_context() {
        let one = anyhow::Error::from(Unreachable::new("u")).context("outer");
        assert_eq!(exit_code_for(&one), exit::UNREACHABLE);
        let two = anyhow::Error::from(Unreachable::new("u"))
            .context("a")
            .context("b");
        assert_eq!(exit_code_for(&two), exit::UNREACHABLE);
        let r: anyhow::Result<()> = Err(Unreachable::new("u").into());
        assert_eq!(
            exit_code_for(&r.context("ctx").unwrap_err()),
            exit::UNREACHABLE
        );
    }
}
