//! `yman attach` and `yman detach` in cloud mode (cloud §6.2).
//!
//! `attach` runs git mode's pure checks through
//! [`commands::attach::source`], so no refusal wording drifts, then reads the
//! task once for the moved note, the folder and the names already taken, and
//! sends one multipart `/api/tasks/attachments/upload`. A body over 1 MiB is
//! checked against the server's advertised limit first: a request the server
//! cuts mid-stream reaches the client as a reset, and only the wording of an
//! explicit `413` is under our control. `detach` reads the task to resolve the name as git
//! mode does (exact spelling first, then case-folded) and sends one
//! `/api/tasks/attachments/delete` for the stored spelling.

use crate::cli::{AttachArgs, DetachArgs};
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::wire;
use crate::errors::NotFound;
use crate::task;
use anyhow::{Result, anyhow, bail};
use serde::de::IgnoredAny;
use std::path::PathBuf;

/// A multipart body above this is checked against `/api/server/meta`'s limit
/// before the upload: over the limit, the server would cut the request mid-body.
const LIMIT_CHECK_ABOVE: usize = 1_048_576;
/// The slack the server allows the whole body over its limit (api §8).
const BODY_SLACK: u64 = 65_536;

pub(super) fn run(target: &Target, a: AttachArgs) -> Result<()> {
    let AttachArgs {
        id,
        files: sources,
        name,
        force,
    } = a;
    if name.is_some() && sources.len() > 1 {
        bail!("--name only works with a single file");
    }
    if id.is_empty() {
        return Err(NotFound::new(format!("task {} not found", id)).into());
    }
    // Every source is checked and read before the client exists: a refusal or
    // an unreadable file costs no request.
    let mut files: Vec<(PathBuf, String, Vec<u8>)> = Vec::new();
    for src in &sources {
        let (name, _len) = crate::commands::attach::source(src, name.as_deref())?;
        if files
            .iter()
            .any(|(_, n, _)| task::fold_name(n) == task::fold_name(&name))
        {
            bail!("attachment \"{name}\" given more than once");
        }
        let bytes =
            std::fs::read(src).map_err(|e| anyhow!("cannot attach {}: {e}", src.display()))?;
        files.push((src.clone(), name, bytes));
    }

    let client = Client::new(target)?;
    let detail: wire::Detail = client.read_task("/tasks/get", &id, &[])?;
    let shown = wire::display_id(&target.project, &detail.project_key, &detail.local_id);
    if let Some(note) =
        wire::moved_note(&id, &target.project, &detail.project_key, &detail.local_id)
    {
        eprintln!("{note}");
    }
    if !force {
        for (_, name, _) in &files {
            if detail
                .attachments
                .iter()
                .any(|x| task::fold_name(&x.name) == task::fold_name(name))
            {
                bail!("attachment \"{name}\" already exists on task {shown}; use --force");
            }
        }
    }

    // The body borrows the bytes already in `files`: one copy per file plus
    // the body, never a third for a renamed tuple.
    let parts: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(_, name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let boundary = boundary(&parts, rand::random);
    let body = multipart(&boundary, &parts);
    let content_type = format!("multipart/form-data; boundary={boundary}");

    if body.len() > LIMIT_CHECK_ABOVE {
        let meta: wire::Meta = client.read("/server/meta", &[])?;
        if let Some(max) = meta.max_upload_bytes {
            if let Some((src, _, bytes)) = files.iter().find(|(_, _, b)| b.len() as u64 > max) {
                bail!(
                    "cannot attach {}: {} bytes is over the server's limit of {max} bytes",
                    src.display(),
                    bytes.len()
                );
            }
            if body.len() as u64 > max + BODY_SLACK {
                bail!(
                    "cannot attach these files together: they exceed the server's limit of {max} bytes; attach them one at a time"
                );
            }
        }
    }

    let mut query = vec![("task", id.clone()), ("project", target.project.clone())];
    if force {
        query.push(("replace", "true".to_string()));
    }
    let answer: wire::Uploaded =
        client.upload("/tasks/attachments/upload", &query, &content_type, &body)?;
    wire::print_notes(&answer.notes);
    for attachment in &answer.items {
        match &detail.dir {
            Some(dir) => println!(
                "attached {} -> {dir}/f/{}",
                attachment.name, attachment.name
            ),
            None => println!("attached {}", attachment.name),
        }
    }
    Ok(())
}

pub(super) fn run_detach(target: &Target, a: DetachArgs) -> Result<()> {
    let DetachArgs { id, name } = a;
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
    let Some(i) = find(&detail.attachments, &name) else {
        bail!("no attachment \"{}\" on task {shown}", name);
    };
    // The stored spelling is what the server matches and what git tracks.
    let stored = &detail.attachments[i].name;
    let _: IgnoredAny = client.send(
        "/tasks/attachments/delete",
        &wire::OnTask {
            task: &id,
            project: &target.project,
            body: wire::AttachmentName { name: stored },
        },
    )?;
    println!("detached {stored}");
    Ok(())
}

/// The index of the attachment behind `name`, as git mode's
/// `find_attachment`: an exact match first, then a case-folded one.
pub(super) fn find(attachments: &[wire::Attachment], name: &str) -> Option<usize> {
    attachments.iter().position(|x| x.name == name).or_else(|| {
        attachments
            .iter()
            .position(|x| task::fold_name(&x.name) == task::fold_name(name))
    })
}

/// The multipart body (api §8), per file in argument order: one `file` part
/// named by its `filename`, then the closing delimiter. No `name` field is
/// ever sent; `--name` is the filename.
fn multipart(boundary: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for &(name, bytes) in files {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

/// A boundary no file contains: `yman-` and 32 lowercase hex, redrawn while
/// `--<candidate>` occurs in any file. A client-chosen boundary the file
/// holds would split the body in two.
fn boundary(files: &[(&str, &[u8])], mut next: impl FnMut() -> [u8; 16]) -> String {
    loop {
        let bytes = next();
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let candidate = format!("yman-{hex}");
        let marker = format!("--{candidate}");
        if files
            .iter()
            .all(|&(_, body)| !contains(body, marker.as_bytes()))
        {
            return candidate;
        }
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};

    fn attachment(name: &str, added_at: &str) -> wire::Attachment {
        wire::Attachment {
            name: name.to_string(),
            added_at: added_at.parse::<DateTime<Utc>>().unwrap(),
            added_by: None,
            added_by_raw: None,
        }
    }

    /// The exact bytes of the body, written from the Global constraints: two
    /// files, one of them binary and ending in `\r\n`.
    #[test]
    fn multipart_keeps_every_byte() {
        let files: Vec<(&str, &[u8])> = vec![
            ("a.bin", b"one\r\n--rawnotaboundary\0\xff".as_slice()),
            ("b.txt", b"tail\r\n".as_slice()),
        ];
        let boundary = "yman-0123456789abcdef0123456789abcdef";
        let mut want = Vec::new();
        for &(name, bytes) in &files {
            want.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            );
            want.extend_from_slice(bytes);
            want.extend_from_slice(b"\r\n");
        }
        want.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        assert_eq!(multipart(boundary, &files), want);
    }

    #[test]
    fn boundary_skips_one_a_file_holds() {
        let first = "yman-00000000000000000000000000000000";
        let bytes = format!("x--{first}y").into_bytes();
        let files: Vec<(&str, &[u8])> = vec![("a.bin", &bytes)];
        let candidates = [[0u8; 16], [0xffu8; 16]];
        let mut i = 0;
        let got = boundary(&files, || {
            let candidate = candidates[i];
            i += 1;
            candidate
        });
        assert_eq!(got, "yman-ffffffffffffffffffffffffffffffff");
        assert_eq!(i, 2);
    }

    #[test]
    fn find_prefers_the_exact_spelling() {
        let attachments = vec![
            attachment("a.png", "2026-12-21T10:00:00Z"),
            attachment("A.PNG", "2026-12-21T10:01:00Z"),
        ];
        assert_eq!(find(&attachments, "A.PNG"), Some(1));
        assert_eq!(find(&attachments, "A.png"), Some(0));
        assert_eq!(find(&attachments, "nope.png"), None);
    }
}
