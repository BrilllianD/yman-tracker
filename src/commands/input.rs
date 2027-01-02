//! What a command reads from a person or a pipe before `main` takes the clone
//! lock, so a slow typist or an open pipe never keeps another yman waiting.
//!
//! [`check`] looks at `.yman`, [`read`] does not touch it: between the two the
//! lock is free, and the command body loads everything again under it.

use super::comment::TempFile;
use super::{add, comment, confirm_remove, read_text_source, rm, set, tags, warn_skipped};
use crate::cli::{Cmd, StateAction, TagsAction};
use crate::repo::Context;
use anyhow::Result;

/// Input that has no place in the command's own arguments.
#[derive(Default)]
pub struct Input {
    /// Title and body of every task `add` creates.
    pub items: Option<Vec<(String, String)>>,
    /// What the prompt of `rm` or `tags rm` says.
    pub asked: Option<Asked>,
    /// The file the editor wrote.
    pub file: Option<TempFile>,
}

pub enum Asked {
    Task { title: String },
    Tag { count: usize, skipped: Vec<String> },
}

/// Refuse now what the body would refuse anyway, before anyone types.
pub fn check(ctx: &Context, cmd: &Cmd) -> Result<Input> {
    let asked = match cmd {
        Cmd::Comment(a) => crate::task::find(&ctx.ydir, &a.id).map(|_| None)?,
        Cmd::Add(a) => add::checked(ctx, a).map(|_| None)?,
        Cmd::Set(a) => set::check(ctx, a).map(|()| None)?,
        Cmd::Rm(a) => Some(rm::asked(ctx, a)?),
        Cmd::Tags(a) => match &a.action {
            Some(TagsAction::Rm(r)) => Some(tags::asked(ctx, r)?),
            _ => None,
        },
        _ => None,
    };
    Ok(Input {
        asked,
        ..Input::default()
    })
}

pub fn read(cmd: &mut Cmd, input: &mut Input) -> Result<()> {
    match cmd {
        Cmd::Comment(a) => {
            let (text, file) = comment::read(a)?;
            a.message = Some(text);
            input.file = file;
        }
        Cmd::Add(a) => {
            let (items, file) = add::read(a)?;
            input.items = Some(items);
            input.file = file;
        }
        Cmd::Set(a) => {
            if let Some(src) = a.body_file.take() {
                a.body = Some(read_text_source(&src)?);
            }
        }
        Cmd::State(a) => {
            if let Some(StateAction::Set(s)) = &mut a.action
                && let Some(src) = s.body_file.take()
            {
                s.message = Some(read_text_source(&src)?);
            }
        }
        Cmd::Rm(a) => {
            if let Some(Asked::Task { title }) = &input.asked {
                confirm_remove(&format!("remove task {} \"{title}\"?", a.id))?;
            }
        }
        Cmd::Tags(a) => {
            if let (Some(TagsAction::Rm(r)), Some(Asked::Tag { count, skipped })) =
                (&a.action, &input.asked)
            {
                warn_skipped(skipped);
                if *count > 0 {
                    confirm_remove(&tags::question(&r.tag, *count)?)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}
