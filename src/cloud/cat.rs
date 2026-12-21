//! `yman cat` in cloud mode (cloud §6.2): one detail read, one download, and
//! nothing printed before the bytes.

use crate::cli::CatArgs;
use crate::cloud::Target;
use crate::cloud::client::{self, Client};
use crate::cloud::wire;
use crate::errors::NotFound;
use anyhow::{Result, bail};

pub(super) fn run(target: &Target, a: CatArgs) -> Result<()> {
    if a.id.is_empty() {
        return Err(NotFound::new(format!("task {} not found", a.id)).into());
    }
    let client = Client::new(target)?;
    let task_path = client.project(&format!("/tasks/{}", client::encode(&a.id)));
    let detail: wire::Detail = client.get_task(&a.id, &task_path, &[])?;
    let shown = wire::display_id(&target.project, &detail.project_key, &detail.local_id);
    if let Some(note) = wire::moved_note(
        &a.id,
        &target.project,
        &detail.project_key,
        &detail.local_id,
    ) {
        eprintln!("{note}");
    }
    let Some(i) = super::attach::find(&detail.attachments, &a.name) else {
        bail!("no attachment \"{}\" on task {shown}", a.name);
    };
    // The stored spelling is what the server matches and what git tracks.
    let stored = &detail.attachments[i].name;
    let path = format!("{task_path}/attachments/{}", client::encode(stored));
    let mut out = std::io::stdout().lock();
    client.download(&a.id, &path, &mut out)
}
