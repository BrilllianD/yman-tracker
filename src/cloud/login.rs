//! `yman login` and `yman login --logout` (cloud §3).
//!
//! Login reads a token from stdin (or prompts without echo on a terminal),
//! checks it with `GET /api/auth/me`, and only then stores it in the
//! credentials file under the server's table, keeping every other table.
//! Logout removes that table only and sends no request. Both write through
//! [`store`]: a temp file created `0600` and renamed over the file, so the
//! token is never readable by others and a failed write leaves the old file
//! alone.

use crate::cli::LoginArgs;
use crate::cloud::Target;
use crate::cloud::client::Client;
use crate::cloud::token;
use crate::cloud::wire::Me;
use crate::cloud::{env_var, token::path as credentials_path};
use anyhow::{Result, anyhow, bail};
use std::io::{IsTerminal, Read, Write};
use std::path::Path;

pub fn run(target: &Target, a: LoginArgs) -> Result<()> {
    let LoginArgs { logout } = a;
    let path = credentials_path(&env_var).ok_or_else(|| {
        anyhow!("cannot locate the credentials file; set XDG_CONFIG_HOME or HOME")
    })?;
    // Load first, so an insecure or malformed file is refused before the token
    // is read and before any request.
    let mut table = token::load(&path)?.unwrap_or_default();

    if logout {
        if table.remove(&target.url).is_some() {
            store(&path, &table)?;
        }
        println!("logged out of {}", target.url);
        return Ok(());
    }

    let token = read_token()?;
    let client = Client::with_token(target, token.clone())?;
    let me: Me = client.read("/auth/me", &[])?;

    let mut entry = match table.remove(&target.url) {
        Some(toml::Value::Table(entry)) => entry,
        _ => toml::Table::new(),
    };
    entry.insert("token".to_string(), toml::Value::String(token));
    table.insert(target.url.clone(), toml::Value::Table(entry));
    store(&path, &table)?;
    println!("logged in to {} as {}", target.url, me.actor.handle);
    Ok(())
}

/// The token from stdin to EOF off a terminal, else a no-echo `token: `
/// prompt. Surrounding whitespace is dropped; an empty answer is refused.
fn read_token() -> Result<String> {
    let cannot_read = |e: std::io::Error| anyhow!("cannot read the token: {e}");
    let raw = if std::io::stdin().is_terminal() {
        rpassword::prompt_password("token: ").map_err(cannot_read)?
    } else {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .map_err(cannot_read)?;
        buf
    };
    let token = raw.trim();
    if token.is_empty() {
        bail!("empty token");
    }
    Ok(token.to_string())
}

/// Replace the credentials file with `table` atomically: the parent directory
/// is created `0700`, the text goes to `credentials.toml.tmp` opened `0600`
/// with `create_new`, and the temp file is renamed over `path`. A stale temp
/// file is removed first, so an old mode is never reused.
fn store(path: &Path, table: &toml::Table) -> Result<()> {
    let cannot_write = |e: std::io::Error| anyhow!("cannot write {}: {e}", path.display());
    if let Some(parent) = path.parent() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(parent).map_err(cannot_write)?;
    }

    let tmp = path.with_file_name("credentials.toml.tmp");
    match std::fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(cannot_write(e)),
    }
    let text =
        toml::to_string(table).map_err(|e| anyhow!("cannot write {}: {e}", path.display()))?;
    let written = open_tmp(&tmp)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&tmp, path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(cannot_write(e));
    }
    Ok(())
}

/// Create the temp file, `0600` on Unix: no chmod and no second open.
fn open_tmp(tmp: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(tmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_of(rows: &[(&str, &str)]) -> toml::Table {
        rows.iter()
            .map(|(url, token)| {
                let entry = toml::Table::from_iter([(
                    "token".to_string(),
                    toml::Value::String((*token).to_string()),
                )]);
                ((*url).to_string(), toml::Value::Table(entry))
            })
            .collect()
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    #[test]
    fn store_creates_0600() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("home/.config/yman/credentials.toml");
        store(&path, &table_of(&[("http://u", "yms_x")])).unwrap();

        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        let text = std::fs::read_to_string(&path).unwrap();
        let table: toml::Table = toml::from_str(&text).unwrap();
        assert_eq!(table["http://u"]["token"].as_str(), Some("yms_x"));
    }

    #[cfg(unix)]
    #[test]
    fn store_replaces_a_stale_world_readable_temp_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yman/credentials.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let tmp = path.with_file_name("credentials.toml.tmp");
        std::fs::write(&tmp, "stale").unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644)).unwrap();

        store(&path, &table_of(&[("http://u", "yms_x")])).unwrap();

        assert_eq!(mode(&path), 0o600);
        assert!(!tmp.exists(), "the temp file is gone");
    }

    #[test]
    fn store_keeps_other_tables() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.toml");
        let table = table_of(&[("http://one", "yms_one"), ("http://two", "yms_two")]);

        store(&path, &table).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        let parsed: toml::Table = toml::from_str(&text).unwrap();
        assert_eq!(parsed, table);
        assert_eq!(parsed["http://two"]["token"].as_str(), Some("yms_two"));
    }
}
