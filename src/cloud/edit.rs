//! `yman edit` in cloud mode (cloud §6.2, api §8.3): read the task, open the
//! editor on a rendered `t.md`, then one `/api/tasks/update` carrying only
//! what changed.
//!
//! From the moment the temp file exists, every failure keeps it and names it
//! on stderr before the original error, so exit codes and pinned messages
//! survive. The body is guarded by `base_rev`; a server that answers
//! `409 tasks.body_conflict` applies nothing, and the user's text stays on disk.

use crate::cli::IdArgs;
use crate::cloud::Target;
use crate::cloud::client::{BodyConflict, Client};
use crate::cloud::wire;
use crate::commands::comment::TempFile;
use crate::commands::editor;
use crate::errors::NotFound;
use crate::task;
use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};

/// The detail fields `edit` reads (api §16.2). `wire::Detail` carries no
/// `rev`, and requiring one there would break `show`, `rm` and `attach`.
#[derive(Deserialize)]
struct Editable {
    local_id: String,
    project_key: String,
    title: String,
    body_md: String,
    rev: i64,
}

/// The patch of the one update (api §8.3): each field only when it changed,
/// `base_rev` exactly when `body_md` is sent.
#[derive(Serialize, Default)]
struct EditPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    body_md: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base_rev: Option<i64>,
}

pub(super) fn run(target: &Target, a: IdArgs) -> Result<()> {
    let IdArgs { id } = a;
    // An empty id names no task; git mode reports it not found without a
    // lookup, and no editor is needed to say so.
    if id.is_empty() {
        return Err(NotFound::new(format!("task {} not found", id)).into());
    }
    let instead = format!("yman set {} --body / --body-file", id);
    // Resolve first: a refused editor must cost no request and create no file.
    editor::resolve_editor(&instead)?;
    let client = Client::new(target)?;
    let read: Editable = client.read_task("/tasks/get", &id, &[])?;
    if let Some(note) = wire::moved_note(&id, &target.project, &read.project_key, &read.local_id) {
        eprintln!("{note}");
    }

    let tmp = TempFile::create(
        &format!("edit-{}", safe_label(&id)),
        &task::render_md(&read.title, &read.body_md),
    )?;
    if let Err(e) = editor::run_editor(tmp.path(), "file left as is", &instead) {
        return Err(kept(tmp, e));
    }
    let text = match std::fs::read_to_string(tmp.path()) {
        Ok(text) => text,
        Err(e) => {
            return Err(kept(
                tmp,
                anyhow!("t.md invalid after edit: cannot read t.md: {e}"),
            ));
        }
    };
    let parsed = task::extract_title(&text)
        .and_then(|(title, body)| task::clean_title(&title).map(|title| (title, body)));
    let (title, body) = match parsed {
        Ok(parsed) => parsed,
        Err(e) => return Err(kept(tmp, anyhow!("t.md invalid after edit: {e:#}"))),
    };

    let body = task::body_edges(&body);
    let title_changed = title != read.title;
    let body_changed = body != task::body_edges(&read.body_md);
    if !title_changed && !body_changed {
        println!("no changes");
        return Ok(());
    }
    let patch = EditPatch {
        title: title_changed.then_some(title),
        body_md: body_changed.then(|| body.to_string()),
        base_rev: body_changed.then_some(read.rev),
    };

    let body = wire::OnTask {
        task: &id,
        project: &target.project,
        body: &patch,
    };
    let answer: wire::Patched = match client.send("/tasks/update", &body) {
        Ok(answer) => answer,
        Err(e) => {
            let e = if e.downcast_ref::<BodyConflict>().is_some() {
                anyhow!("{} changed on the server while you were editing", id)
            } else {
                e
            };
            return Err(kept(tmp, e));
        }
    };
    if answer.changes.is_empty() {
        println!("no changes");
    } else {
        let id = answer
            .task
            .shown_id(&target.project)
            .unwrap_or_else(|| id.clone());
        match &answer.task.dir {
            Some(dir) => println!("edited {id}  {dir}"),
            None => println!("edited {id}"),
        }
    }
    wire::print_notes(&answer.notes);
    drop(tmp);
    Ok(())
}

/// Keep the temp file, name it on stderr when it still exists, and return the
/// original error untouched: `main` prints it, and its exit code survives.
/// Called by [`run`], `cloud::add::run`, `cloud::add::edit_in_editor` and
/// `cloud::comment::run`.
pub(super) fn kept(tmp: TempFile, err: anyhow::Error) -> anyhow::Error {
    let path = tmp.keep();
    if path.exists() {
        eprintln!("note: your text is kept in {}", path.display());
    }
    err
}

/// The id as a temp file label: ASCII alphanumerics and `-` kept, every other
/// char an `_`, at most 40 chars.
pub(super) fn safe_label(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_label_folds_the_path_characters() {
        assert_eq!(safe_label("1"), "1");
        assert_eq!(safe_label("../x y"), "___x_y");
        assert_eq!(safe_label(&"a".repeat(50)), "a".repeat(40));
    }

    /// The patch carries only the fields that changed, in api §8.3's order;
    /// a title-only edit sends no `base_rev`.
    #[test]
    fn the_patch_carries_only_the_changed_fields() {
        let title = EditPatch {
            title: Some("x".to_string()),
            ..Default::default()
        };
        assert_eq!(serde_json::to_string(&title).unwrap(), r#"{"title":"x"}"#);

        let body = EditPatch {
            body_md: Some("b".to_string()),
            base_rev: Some(7),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_string(&body).unwrap(),
            r#"{"body_md":"b","base_rev":7}"#
        );
    }
}
