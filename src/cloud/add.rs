//! `yman add` in cloud mode (cloud §6.2): one `POST /projects/<KEY>/tasks`,
//! then one `added <id>  <dir>` line per created task on stdout and each note
//! on stderr.
//!
//! Every pure refusal of git mode that needs no config runs first, before a
//! client is built and before any request. Status roles, unknown related ids
//! and `--waits-on` depend on the project config, so the server answers those.

use crate::cli::AddArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire::{self, NewTask};
use crate::commands;
use crate::sections;
use crate::tags;
use crate::task::{self, TaskType};
use anyhow::Result;
use ureq::http::Method;

pub(super) fn run(target: &Target, a: AddArgs) -> Result<()> {
    if a.edit {
        return Err(super::refuse(target, "add -e"));
    }
    let title = a.title.as_deref().map(task::clean_title).transpose()?;
    let tags = tags::normalize_all(&a.tags)?;
    commands::check_links(&a.links)?;
    let assignee = a
        .assignee
        .map(commands::assignee_arg)
        .transpose()?
        .flatten();
    let relate = commands::related_args(a.related, None)?;
    let waits_on = commands::related_args(a.waits_on, None)?;
    let links = commands::dedupe(a.links);
    let kind = a.kind.map(|k| TaskType::from(k).as_str());
    // The whole input is read and checked before the first request, so a bad
    // file or heading costs no write.
    let (title, body_md, sections) = match (title, a.sections) {
        (Some(title), _) => {
            let body = match a.body_file {
                Some(src) => Some(commands::read_text_source(&src)?),
                None => a.message,
            };
            (Some(title), body, None)
        }
        (None, Some(src)) => {
            let text = commands::read_text_source(&src)?;
            for (title, _) in &mut sections::parse(&text, &src)? {
                task::clean_title(title)?;
            }
            (None, None, Some(text))
        }
        (None, None) => unreachable!("clap requires a title or --sections"),
    };
    let sections_mode = sections.is_some();
    let new = NewTask {
        title,
        body_md,
        sections,
        status: a.status,
        priority: a.priority,
        kind,
        assignee,
        tags,
        links,
        relate,
        waits_on,
    };

    let client = Client::new(target)?;
    let path = client.project("/tasks");
    if sections_mode {
        let answer: wire::AddedAll = client.send(Method::POST, &path, &new)?;
        for created in &answer.tasks {
            print_added(target, created);
        }
        wire::print_notes(&answer.notes);
    } else {
        let answer: wire::Added = client.send(Method::POST, &path, &new)?;
        print_added(target, &answer.task);
        wire::print_notes(&answer.notes);
    }
    Ok(())
}

/// `added <id>  <dir>`: the id is [`wire::Created::shown_id`], else the task
/// uuid, else `-`. A task without a folder gets `added <id>` alone; it exists
/// either way, so the notes still print and the exit stays 0.
fn print_added(target: &Target, created: &wire::Created) {
    let id = created
        .shown_id(&target.project)
        .or_else(|| created.id.clone())
        .unwrap_or_else(|| "-".to_string());
    match &created.dir {
        Some(dir) => println!("added {id}  {dir}"),
        None => println!("added {id}"),
    }
}
