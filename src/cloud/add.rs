//! `yman add` in cloud mode (cloud §6.2): one `/api/tasks/create`, or
//! `/api/tasks/create-from-sections`, then one `added <id>  <dir>` line per
//! created task on stdout and each note on stderr.
//!
//! Every pure refusal of git mode that needs no config runs first, before a
//! client is built and before any request. Status roles, unknown related ids
//! and `--waits-on` depend on the project config, so the server answers those.

use crate::cli::AddArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire::{self, NewTask};
use crate::commands;
use crate::commands::add::edit_in_editor;
use crate::commands::editor;
use crate::sections;
use crate::tags;
use crate::task::{self, TaskType};
use anyhow::Result;

pub(super) fn run(target: &Target, a: AddArgs) -> Result<()> {
    let AddArgs {
        title,
        priority,
        status,
        tags,
        kind,
        message,
        body_file,
        edit,
        assignee,
        links,
        related,
        waits_on,
        sections,
    } = a;
    let title = title.as_deref().map(task::clean_title).transpose()?;
    let tags = tags::normalize_all(&tags)?;
    commands::check_links(&links)?;
    let assignee = assignee.map(commands::assignee_arg).transpose()?.flatten();
    let relate = commands::related_args(related, None)?;
    let waits_on = commands::related_args(waits_on, None)?;
    let links = commands::dedupe(links);
    let kind = kind.map(|k| TaskType::from(k).as_str());
    // The whole input is read and checked before the first request, so a bad
    // file or heading costs no write.
    let (title, body_md, sections) = match (title, sections) {
        (Some(title), _) => {
            let body = match body_file {
                Some(src) => Some(commands::read_text_source(&src)?),
                None => message,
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
    let mut new = NewTask {
        title,
        body_md,
        sections,
        status,
        priority,
        kind,
        assignee,
        tags,
        links,
        relate,
        waits_on,
    };

    // Resolve before the client is built: a refused editor must cost no
    // request and create no file. The editor itself runs after the client,
    // like git mode, so a missing token fails before the user types.
    if edit {
        editor::resolve_editor("-m / --body-file")?;
    }
    let client = Client::new(target)?;
    let mut tmp = None;
    if edit {
        let title = new
            .title
            .as_deref()
            .expect("clap refuses --sections with -e");
        let (file, edited_title, edited_body) = edit_in_editor(title, new.body_md.as_deref())?;
        new.title = Some(edited_title);
        new.body_md = edited_body;
        tmp = Some(file);
    }
    if sections_mode {
        let answer: wire::AddedAll = client.send(
            "/tasks/create-from-sections",
            &wire::InProject {
                project: &target.project,
                body: &new,
            },
        )?;
        for created in &answer.items {
            print_added(target, created);
        }
        wire::print_notes(&answer.notes);
    } else {
        let body = wire::InProject {
            project: &target.project,
            body: &new,
        };
        let answer: wire::Added = match client.send("/tasks/create", &body) {
            Ok(answer) => answer,
            Err(e) => {
                return Err(match tmp {
                    Some(file) => file.kept(e),
                    None => e,
                });
            }
        };
        print_added(target, &answer.task);
        wire::print_notes(&answer.notes);
    }
    drop(tmp);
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
