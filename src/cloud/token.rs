//! The cloud token (cloud §3): `YMAN_TOKEN`, else the credentials file.
//!
//! The file lives at `$XDG_CONFIG_HOME/yman/credentials.toml`, defaulting to
//! `~/.config/yman/credentials.toml`, and keeps one table per server url with
//! a `token` key. On Unix a file any group or other bit can reach is refused
//! before it is read, so a readable-elsewhere token never leaves the disk.

use crate::cloud::{env_var, invalid_toml};
use anyhow::{Result, anyhow, bail};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The token for `url`, sources in cloud §3 order.
pub fn read(url: &str) -> Result<String> {
    resolve(url, &env_var)
}

/// [`read`] with the environment as a function, so the precedence and the
/// no-token line are unit-tested without touching the process environment.
fn resolve(url: &str, env: &dyn Fn(&str) -> Option<String>) -> Result<String> {
    if let Some(token) = env("YMAN_TOKEN") {
        return Ok(token);
    }
    if let Some(path) = path(env)
        && let Some(table) = load(&path)?
        && let Some(token) = lookup(&table, url, &path)?
    {
        return Ok(token);
    }
    bail!("no token for {url}; set YMAN_TOKEN or run: yman login")
}

/// Refuse a token of the old format. The server revoked every `ymc_` token,
/// and its `401` would not say what to do about it, so the client knows the old
/// prefix and names the way out. The token is never part of the text.
pub fn refuse_old(token: &str) -> Result<()> {
    if token.starts_with("ymc_") {
        bail!(
            "this token has the old format ymc_, which the server no longer accepts; \
             create a new token in the web interface, then set YMAN_TOKEN or run: yman login"
        );
    }
    Ok(())
}

/// Where the credentials file lives: an absolute `XDG_CONFIG_HOME`, else
/// `$HOME/.config`. `None` means neither is usable, treated as "no file".
pub fn path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(xdg) = env("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        let base = Path::new(&xdg);
        if base.is_absolute() {
            return Some(base.join("yman").join("credentials.toml"));
        }
    }
    let home = env("HOME").filter(|v| !v.is_empty())?;
    Some(
        Path::new(&home)
            .join(".config")
            .join("yman")
            .join("credentials.toml"),
    )
}

/// The parsed file: `Ok(None)` when it does not exist. The mode check runs
/// before the read, so an insecure file's text is never loaded.
pub fn load(path: &Path) -> Result<Option<toml::Table>> {
    let display = path.display();
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => bail!("cannot read {display}: {e}"),
    };
    let meta = file
        .metadata()
        .map_err(|e| anyhow!("cannot read {display}: {e}"))?;
    check_private(path, &meta)?;
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|e| anyhow!("cannot read {display}: {e}"))?;
    let table: toml::Table =
        toml::from_str(&text).map_err(|e| invalid_toml(&display.to_string(), &e))?;
    Ok(Some(table))
}

/// The `token` of the table named exactly `url`; `None` when absent or empty.
fn lookup(table: &toml::Table, url: &str, path: &Path) -> Result<Option<String>> {
    let display = path.display();
    let Some(entry) = table.get(url) else {
        return Ok(None);
    };
    let Some(entry) = entry.as_table() else {
        bail!("invalid {display}: token for {url} must be a string");
    };
    match entry.get("token") {
        None => Ok(None),
        Some(toml::Value::String(token)) if token.is_empty() => Ok(None),
        Some(toml::Value::String(token)) => Ok(Some(token.clone())),
        Some(_) => bail!("invalid {display}: token for {url} must be a string"),
    }
}

/// Refuse a file any group or other bit can reach (cloud §3, Unix only).
#[cfg(unix)]
fn check_private(path: &Path, meta: &std::fs::Metadata) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if meta.permissions().mode() & 0o077 != 0 {
        let display = path.display();
        bail!("{display} is readable by others; run: chmod 600 {display}");
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_private(path: &Path, meta: &std::fs::Metadata) -> Result<()> {
    let _ = (path, meta);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn env_map<'a>(map: &'a BTreeMap<&str, &str>) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| map.get(key).map(|v| (*v).to_string())
    }

    #[test]
    fn path_uses_an_absolute_xdg_config_home() {
        let map = BTreeMap::from([("XDG_CONFIG_HOME", "/cfg"), ("HOME", "/home/u")]);
        assert_eq!(
            path(&env_map(&map)),
            Some(PathBuf::from("/cfg/yman/credentials.toml"))
        );
    }

    #[test]
    fn path_falls_back_to_home_without_xdg() {
        let map = BTreeMap::from([("HOME", "/home/u")]);
        assert_eq!(
            path(&env_map(&map)),
            Some(PathBuf::from("/home/u/.config/yman/credentials.toml"))
        );
    }

    #[test]
    fn path_falls_back_to_home_for_an_empty_xdg() {
        let map = BTreeMap::from([("XDG_CONFIG_HOME", ""), ("HOME", "/home/u")]);
        assert_eq!(
            path(&env_map(&map)),
            Some(PathBuf::from("/home/u/.config/yman/credentials.toml"))
        );
    }

    #[test]
    fn path_falls_back_to_home_for_a_relative_xdg() {
        let map = BTreeMap::from([("XDG_CONFIG_HOME", "cfg"), ("HOME", "/home/u")]);
        assert_eq!(
            path(&env_map(&map)),
            Some(PathBuf::from("/home/u/.config/yman/credentials.toml"))
        );
    }

    #[test]
    fn path_is_none_without_xdg_and_home() {
        let map = BTreeMap::from([("XDG_CONFIG_HOME", "cfg")]);
        assert_eq!(path(&env_map(&map)), None);
    }

    #[test]
    fn lookup_picks_the_table_named_exactly_by_the_url() {
        let table: toml::Table = toml::from_str(
            r#"
                ["http://127.0.0.1:1"]
                token = "yms_one"
                ["http://127.0.0.1:12"]
                token = "yms_twelve"
            "#,
        )
        .unwrap();
        let path = Path::new("/cfg/yman/credentials.toml");
        assert_eq!(
            lookup(&table, "http://127.0.0.1:1", path).unwrap(),
            Some("yms_one".to_string())
        );
        assert_eq!(
            lookup(&table, "http://127.0.0.1:12", path).unwrap(),
            Some("yms_twelve".to_string())
        );
        assert_eq!(lookup(&table, "http://127.0.0.1:2", path).unwrap(), None);
    }

    #[test]
    fn lookup_without_the_url_is_none() {
        let table: toml::Table =
            toml::from_str("[\"http://127.0.0.1:1\"]\ntoken = \"yms_one\"\n").unwrap();
        let path = Path::new("/cfg/yman/credentials.toml");
        assert_eq!(lookup(&table, "http://127.0.0.1:12", path).unwrap(), None);
    }

    #[test]
    fn lookup_treats_an_empty_or_missing_token_as_absent() {
        let empty: toml::Table = toml::from_str("[\"http://u\"]\ntoken = \"\"\n").unwrap();
        let missing: toml::Table = toml::from_str("[\"http://u\"]\nother = \"x\"\n").unwrap();
        let path = Path::new("/cfg/yman/credentials.toml");
        assert_eq!(lookup(&empty, "http://u", path).unwrap(), None);
        assert_eq!(lookup(&missing, "http://u", path).unwrap(), None);
    }

    #[test]
    fn lookup_refuses_an_entry_that_is_not_a_string_token() {
        let numeric: toml::Table = toml::from_str("[\"http://u\"]\ntoken = 5\n").unwrap();
        let plain: toml::Table = toml::from_str("\"http://u\" = \"x\"\n").unwrap();
        let path = Path::new("/cfg/yman/credentials.toml");
        let want = "invalid /cfg/yman/credentials.toml: token for http://u must be a string";
        assert_eq!(
            lookup(&numeric, "http://u", path).unwrap_err().to_string(),
            want
        );
        assert_eq!(
            lookup(&plain, "http://u", path).unwrap_err().to_string(),
            want
        );
    }

    #[test]
    fn env_token_is_read_before_any_file() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join(".config").join("yman");
        std::fs::create_dir_all(&config).unwrap();
        let file = config.join("credentials.toml");
        std::fs::write(&file, "not toml at all =").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let mut map = BTreeMap::from([
            ("YMAN_TOKEN", "yms_env"),
            ("HOME", dir.path().to_str().unwrap()),
        ]);
        {
            let env = env_map(&map);
            assert_eq!(resolve("http://u", &env).unwrap(), "yms_env");
        }

        // Without the env token the same malformed file is reached and fails.
        map.remove("YMAN_TOKEN");
        let env = env_map(&map);
        let err = resolve("http://u", &env).unwrap_err();
        assert!(
            err.to_string().starts_with("invalid ") && err.to_string().contains("credentials.toml"),
            "{err}"
        );
    }

    #[test]
    fn refuse_old_knows_only_the_old_prefix() {
        for token in ["ymc_", "ymc_SECRETPART"] {
            let err = refuse_old(token).unwrap_err().to_string();
            assert_eq!(
                err,
                "this token has the old format ymc_, which the server no longer accepts; \
                 create a new token in the web interface, then set YMAN_TOKEN or run: yman login"
            );
            assert!(!err.contains("SECRETPART"), "{err}");
        }
        for token in ["yms_x", "YMC_x", "ymc", "ymcx", "xymc_x"] {
            assert!(refuse_old(token).is_ok(), "{token}");
        }
    }

    #[test]
    fn resolve_without_any_source_names_the_url() {
        let map = BTreeMap::from([("HOME", "/nonexistent-home")]);
        let err = resolve("http://u", &env_map(&map)).unwrap_err();
        assert_eq!(
            err.to_string(),
            "no token for http://u; set YMAN_TOKEN or run: yman login"
        );
    }

    #[cfg(unix)]
    #[test]
    fn load_refuses_every_group_and_other_bit() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.toml");
        std::fs::write(&path, "[\"http://u\"]\ntoken = \"yms_secret\"\n").unwrap();
        let p = path.display();

        // One bit at a time in both the group and the other triples: any of
        // them lets another account reach the token, so every one refuses.
        for mode in [0o640, 0o620, 0o610, 0o604, 0o602, 0o601, 0o677] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            let err = load(&path).unwrap_err().to_string();
            assert_eq!(
                err,
                format!("{p} is readable by others; run: chmod 600 {p}"),
                "{mode:o}"
            );
            assert!(!err.contains("yms_secret"), "{mode:o}: {err}");
        }

        // No group or other bit: the token is read, even owner-read-only.
        for mode in [0o600, 0o400] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            let table = load(&path).unwrap().expect("the private file is read");
            assert_eq!(
                table["http://u"]["token"].as_str(),
                Some("yms_secret"),
                "{mode:o}"
            );
        }
    }
}
