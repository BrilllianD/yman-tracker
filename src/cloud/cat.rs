//! `yman cat` in cloud mode (cloud §6.2): one detail read, one download, and
//! nothing printed before the bytes.

use crate::cli::CatArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::errors::NotFound;
use anyhow::{Result, bail};

pub(super) fn run(target: &Target, a: CatArgs) -> Result<()> {
    let CatArgs { id, name } = a;
    if id.is_empty() {
        return Err(NotFound::new(format!("task {} not found", id)).into());
    }
    let client = Client::new(target)?;
    let detail: wire::Detail = client.read_task("/tasks/get", &id, &[])?;
    let shown = wire::display_id(&target.project, &detail.project_key, &detail.local_id);
    if let Some(note) =
        wire::moved_note(&id, &target.project, &detail.project_key, &detail.local_id)
    {
        eprintln!("{note}");
    }
    let Some(i) = super::attach::find(&detail.attachments, &name) else {
        bail!("no attachment \"{}\" on task {shown}", name);
    };
    // The stored spelling is what the server matches and what git tracks.
    let stored = &detail.attachments[i].name;
    let mut out = std::io::stdout().lock();
    client.download(
        "/tasks/attachments/download",
        &id,
        &[("name", stored.clone())],
        &mut out,
    )
}
