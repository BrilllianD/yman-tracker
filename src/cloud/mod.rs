//! Backend detection (cloud §2.1-2.4).
//!
//! A `.yman.toml` at the root of a repository, or `YMAN_URL` and
//! `YMAN_PROJECT` outside a git-mode tracker, select the cloud backend. This
//! module reads the file and the linked work tree's git metadata by hand: no
//! `repo` or `git` code and no git process run before the fork in `main`.
//!
//! This build carries no cloud client yet, so [`dispatch`] refuses every cloud
//! command with the §2.4 line.

use crate::cli::Cmd;
use anyhow::{Result, anyhow, bail};
use std::path::{Path, PathBuf};

/// Where cloud commands would send their requests. `leftover` is true when the
/// walk reached a repository that still holds a `.yman` work tree.
#[derive(Debug)]
pub struct Target {
    pub url: String,
    pub project: String,
    pub leftover: bool,
}

const FILE: &str = ".yman.toml";
const LEFTOVER: &str = "warning: .yman.toml selects the cloud backend; .yman is left over from git mode, remove it with: git worktree remove --force .yman";
const ENV_IN_GIT: &str = "YMAN_URL and YMAN_PROJECT select the cloud backend, but this repository keeps its tasks in git (.yman); unset them, or add a .yman.toml";
const NOTE_URL_ONLY: &str =
    "note: YMAN_URL is set but YMAN_PROJECT is not; the cloud backend needs both";
const NOTE_PROJECT_ONLY: &str =
    "note: YMAN_PROJECT is set but YMAN_URL is not; the cloud backend needs both";

/// What the upward walk found: the first `.yman.toml` up to the first `.git`,
/// and whether that repository (the main checkout for a linked work tree)
/// holds a `.yman` entry.
struct Walk {
    file: Option<PathBuf>,
    yman_seen: bool,
}

#[derive(Debug)]
struct Resolved {
    target: Option<Target>,
    warnings: Vec<String>,
}

/// Walk from `start` upwards. The file search stops at the first `.git`, in
/// any form, but a file already found does not end the climb: the walk still
/// reaches that `.git` to learn whether the repository keeps a `.yman`.
fn walk(start: &Path) -> Walk {
    let mut file = None;
    let mut dir = Some(start);
    while let Some(d) = dir {
        if file.is_none() {
            let candidate = d.join(FILE);
            if candidate.is_file() {
                file = Some(candidate);
            }
        }
        if std::fs::symlink_metadata(d.join(".git")).is_ok() {
            let main = main_checkout(d);
            if file.is_none()
                && let Some(m) = &main
            {
                let candidate = m.join(FILE);
                if candidate.is_file() {
                    file = Some(candidate);
                }
            }
            let yman_seen = std::fs::symlink_metadata(d.join(".yman")).is_ok()
                || main
                    .as_ref()
                    .is_some_and(|m| std::fs::symlink_metadata(m.join(".yman")).is_ok());
            return Walk { file, yman_seen };
        }
        dir = d.parent();
    }
    Walk {
        file,
        yman_seen: false,
    }
}

/// The main checkout of a linked work tree rooted at `dir`, or `None` for a
/// normal repository, a submodule or anything unreadable.
fn main_checkout(dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join(".git")).ok()?;
    let target = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    let gitdir = dir.join(target);
    let common = std::fs::read_to_string(gitdir.join("commondir")).ok()?;
    let common = std::fs::canonicalize(gitdir.join(common.trim())).ok()?;
    if common.file_name()? != ".git" {
        return None;
    }
    common.parent().map(Path::to_path_buf)
}

/// `url` must be `https://<host>[:<port>]`, with no path, query, fragment or
/// credentials; `http` is accepted for loopback hosts only.
fn check_url(source: &str, url: &str) -> Result<()> {
    let (scheme, authority) = if let Some(rest) = url.strip_prefix("https://") {
        ("https", rest)
    } else if let Some(rest) = url.strip_prefix("http://") {
        ("http", rest)
    } else {
        return Err(invalid_url(source, url));
    };
    let bad = authority.is_empty()
        || authority.ends_with(':')
        || authority
            .chars()
            .any(|c| "/?#@".contains(c) || c.is_whitespace());
    if bad {
        return Err(invalid_url(source, url));
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port)) => {
            if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
                return Err(invalid_url(source, url));
            }
            host
        }
        None => authority,
    };
    if host.is_empty() || (scheme == "http" && host != "localhost" && host != "127.0.0.1") {
        return Err(invalid_url(source, url));
    }
    Ok(())
}

fn invalid_url(source: &str, url: &str) -> anyhow::Error {
    anyhow!(
        "invalid {source}: url \"{url}\" is not https://<host>[:<port>] (http is allowed only for localhost and 127.0.0.1)"
    )
}

/// Read one of the three keys: absent and empty mean `None`, a non-string is
/// an error.
fn string_key(table: &toml::Table, file: &Path, key: &str) -> Result<Option<String>> {
    let Some(value) = table.get(key) else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .ok_or_else(|| anyhow!("invalid {}: {key} must be a string", file.display()))?;
    Ok(if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    })
}

/// The §2.2 rules over the walk's result. `env` is a closure so the unit tests
/// can supply a map; the binary passes [`env_var`].
fn resolve(start: &Path, env: &dyn Fn(&str) -> Option<String>) -> Result<Resolved> {
    let walked = walk(start);
    let Some(file) = walked.file else {
        let (Some(url), Some(project)) = (env("YMAN_URL"), env("YMAN_PROJECT")) else {
            return Ok(Resolved {
                target: None,
                warnings: Vec::new(),
            });
        };
        if walked.yman_seen {
            bail!(ENV_IN_GIT);
        }
        check_url("YMAN_URL", &url)?;
        return Ok(Resolved {
            target: Some(Target {
                url,
                project,
                leftover: false,
            }),
            warnings: Vec::new(),
        });
    };

    let display = file.display().to_string();
    let text = std::fs::read_to_string(&file).map_err(|e| anyhow!("cannot read {display}: {e}"))?;
    let table: toml::Table = toml::from_str(&text).map_err(|e| {
        let rendered = e.to_string();
        let first = rendered.lines().next().unwrap_or_default();
        let message = e.message().trim().replace('\n', "; ");
        anyhow!("invalid {display}: {first}: {message}")
    })?;
    let mut warnings = Vec::new();
    for key in table.keys() {
        if !matches!(key.as_str(), "backend" | "url" | "project") {
            warnings.push(format!("warning: .yman.toml: unknown key {key} ignored"));
        }
    }

    let backend = string_key(&table, &file, "backend")?;
    let url = string_key(&table, &file, "url")?;
    let project = string_key(&table, &file, "project")?;
    let Some(backend) = backend else {
        bail!("invalid {display}: no backend; allowed: git, cloud");
    };
    match backend.as_str() {
        "git" => Ok(Resolved {
            target: None,
            warnings,
        }),
        "cloud" => {
            let env_url = env("YMAN_URL");
            let url_from_env = env_url.is_some();
            let url = match env_url {
                Some(v) => v,
                None => {
                    url.ok_or_else(|| anyhow!("invalid {display}: backend \"cloud\" needs url"))?
                }
            };
            let project = match env("YMAN_PROJECT") {
                Some(v) => v,
                None => project
                    .ok_or_else(|| anyhow!("invalid {display}: backend \"cloud\" needs project"))?,
            };
            let source = if url_from_env { "YMAN_URL" } else { &display };
            check_url(source, &url)?;
            Ok(Resolved {
                target: Some(Target {
                    url,
                    project,
                    leftover: walked.yman_seen,
                }),
                warnings,
            })
        }
        other => Err(anyhow!(
            "invalid {display}: unknown backend \"{other}\"; allowed: git, cloud"
        )),
    }
}

/// An env variable that is unset, empty or not UTF-8 counts as unset.
fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn half_set(url: bool, project: bool) -> Option<&'static str> {
    match (url, project) {
        (true, false) => Some(NOTE_URL_ONLY),
        (false, true) => Some(NOTE_PROJECT_ONLY),
        _ => None,
    }
}

/// Detect the backend; `.yman.toml` warnings print on stderr when it returns
/// `Ok`. A `current_dir()` failure is git mode's error to report.
pub fn detect() -> Result<Option<Target>> {
    let Ok(cwd) = std::env::current_dir() else {
        return Ok(None);
    };
    let resolved = resolve(&cwd, &env_var)?;
    for warning in &resolved.warnings {
        eprintln!("{warning}");
    }
    Ok(resolved.target)
}

/// [`detect`] without the `.yman.toml` warnings: `refresh --quiet` promises
/// silence.
pub fn detect_quietly() -> Result<Option<Target>> {
    let Ok(cwd) = std::env::current_dir() else {
        return Ok(None);
    };
    Ok(resolve(&cwd, &env_var)?.target)
}

/// The missing-variable note for a failed discovery, when git mode was chosen
/// because only one of the two variables is set.
pub fn missing_var_note(err: &anyhow::Error) -> Option<&'static str> {
    if !format!("{err:#}").starts_with("not inside a git repository") {
        return None;
    }
    let cwd = std::env::current_dir().ok()?;
    if walk(&cwd).file.is_some() {
        return None;
    }
    half_set(
        env_var("YMAN_URL").is_some(),
        env_var("YMAN_PROJECT").is_some(),
    )
}

/// Refuse every cloud command with the §2.4 line. The table is exhaustive on
/// purpose: a new command must decide what cloud mode does with it (cloud §9.2
/// rule 4).
pub fn dispatch(target: &Target, cmd: Cmd) -> Result<()> {
    let quiet = matches!(&cmd, Cmd::Refresh(a) if a.quiet);
    if target.leftover && !quiet {
        eprintln!("{LEFTOVER}");
    }
    match cmd {
        Cmd::Refresh(a) if a.quiet => Ok(()),
        Cmd::Guide | Cmd::Completions(_) | Cmd::Man(_) | Cmd::MergeDriver(_) => {
            unreachable!("main answers documentation commands and merge-driver before detection")
        }
        Cmd::Init(_)
        | Cmd::Add(_)
        | Cmd::Ls(_)
        | Cmd::Show(_)
        | Cmd::Plan(_)
        | Cmd::Edit(_)
        | Cmd::Set(_)
        | Cmd::Start(_)
        | Cmd::Done(_)
        | Cmd::Move(_)
        | Cmd::Cancel(_)
        | Cmd::Reopen(_)
        | Cmd::Prio(_)
        | Cmd::Rm(_)
        | Cmd::Attach(_)
        | Cmd::Detach(_)
        | Cmd::Cat(_)
        | Cmd::Comment(_)
        | Cmd::Decide(_)
        | Cmd::Decisions(_)
        | Cmd::Path(_)
        | Cmd::Tags(_)
        | Cmd::State(_)
        | Cmd::Log(_)
        | Cmd::Status(_)
        | Cmd::Refresh(_)
        | Cmd::Hooks(_)
        | Cmd::Sync(_)
        | Cmd::Git(_) => Err(unsupported(target)),
    }
}

fn unsupported(target: &Target) -> anyhow::Error {
    anyhow!(
        "this repository keeps its tasks at {} (project {}), and this yman was built without cloud support; reinstall without --no-default-features: cargo install yman-tracker",
        target.url,
        target.project
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fs;
    use tempfile::TempDir;

    fn dirs(base: &Path, rel: &str) -> PathBuf {
        let path = base.join(rel);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn file(base: &Path, rel: &str, text: &str) -> PathBuf {
        let path = base.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn env_of(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn resolve_with(start: &Path, env: &HashMap<String, String>) -> Result<Resolved> {
        super::resolve(start, &|k| env.get(k).cloned())
    }

    #[test]
    fn walk_finds_a_file_at_the_root_from_a_subdirectory() {
        let tmp = TempDir::new().unwrap();
        let root = dirs(tmp.path(), "root");
        let want = file(&root, ".yman.toml", "");
        let sub = dirs(&root, "sub");

        let got = walk(&sub);
        assert_eq!(got.file, Some(want));
        assert!(!got.yman_seen);
    }

    #[test]
    fn walk_does_not_see_a_file_above_a_repository() {
        let tmp = TempDir::new().unwrap();
        file(tmp.path(), ".yman.toml", "");
        let repo = dirs(tmp.path(), "repo");
        dirs(&repo, ".git");
        let sub = dirs(&repo, "sub");

        let got = walk(&sub);
        assert_eq!(got.file, None);
        assert!(!got.yman_seen);
    }

    #[test]
    fn walk_finds_a_file_above_a_plain_directory() {
        let tmp = TempDir::new().unwrap();
        let want = file(tmp.path(), ".yman.toml", "");
        let plain = dirs(tmp.path(), "plain");

        let got = walk(&plain);
        assert_eq!(got.file, Some(want));
        assert!(!got.yman_seen);
    }

    #[test]
    fn walk_sees_yman_at_the_root() {
        let tmp = TempDir::new().unwrap();
        let repo = dirs(tmp.path(), "repo");
        dirs(&repo, ".git");
        dirs(&repo, ".yman");
        let sub = dirs(&repo, "sub");

        let got = walk(&sub);
        assert_eq!(got.file, None);
        assert!(got.yman_seen);
    }

    #[test]
    fn walk_keeps_climbing_past_a_found_file_to_see_yman() {
        let tmp = TempDir::new().unwrap();
        let repo = dirs(tmp.path(), "repo");
        dirs(&repo, ".git");
        dirs(&repo, ".yman");
        let want = file(&repo, "sub/.yman.toml", "");
        let sub = dirs(&repo, "sub");

        let got = walk(&sub);
        assert_eq!(got.file, Some(want));
        assert!(got.yman_seen);
    }

    #[test]
    fn main_checkout_follows_the_commondir() {
        let tmp = TempDir::new().unwrap();
        let main = dirs(tmp.path(), "main");
        let worktree = main.join(".git/worktrees/w");
        dirs(&worktree, "");
        fs::write(worktree.join("commondir"), "../..\n").unwrap();
        let linked = dirs(tmp.path(), "wt");
        fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", worktree.display()),
        )
        .unwrap();

        assert_eq!(
            main_checkout(&linked),
            Some(fs::canonicalize(&main).unwrap())
        );
    }

    #[test]
    fn main_checkout_without_a_commondir_is_none() {
        let tmp = TempDir::new().unwrap();
        let modules = dirs(tmp.path(), "main/.git/modules/sub");
        let linked = dirs(tmp.path(), "wt");
        fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", modules.display()),
        )
        .unwrap();

        assert_eq!(main_checkout(&linked), None);
    }

    #[test]
    fn main_checkout_of_a_plain_directory_is_none() {
        let tmp = TempDir::new().unwrap();
        let repo = dirs(tmp.path(), "repo");
        dirs(&repo, ".git");

        assert_eq!(main_checkout(&repo), None);
    }

    #[test]
    fn check_url_accepts_https_and_loopback_http() {
        for url in [
            "https://t.example.com",
            "https://t.example.com:8443",
            "http://127.0.0.1:9",
            "http://localhost",
        ] {
            check_url("YMAN_URL", url).unwrap_or_else(|e| panic!("{url}: {e}"));
        }
    }

    #[test]
    fn check_url_rejects_everything_else() {
        for url in [
            "http://t.example.com",
            "https://t.example.com/",
            "https://t.example.com/x",
            "https://",
            "",
            "ftp://t.example.com",
            "https://t.example.com:abc",
            "https://t.example.com:",
        ] {
            let err = check_url("YMAN_URL", url).unwrap_err().to_string();
            assert_eq!(
                err,
                format!(
                    "invalid YMAN_URL: url \"{url}\" is not https://<host>[:<port>] (http is allowed only for localhost and 127.0.0.1)"
                )
            );
        }
    }

    #[test]
    fn resolve_reports_an_unknown_backend() {
        let tmp = TempDir::new().unwrap();
        let cfg = file(tmp.path(), ".yman.toml", "backend = \"svn\"\n");
        let err = resolve_with(tmp.path(), &env_of(&[])).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!(
                "invalid {}: unknown backend \"svn\"; allowed: git, cloud",
                cfg.display()
            )
        );
    }

    #[test]
    fn resolve_needs_a_backend() {
        let tmp = TempDir::new().unwrap();
        let cfg = file(
            tmp.path(),
            ".yman.toml",
            "url = \"https://t.example.com\"\n",
        );
        let err = resolve_with(tmp.path(), &env_of(&[])).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("invalid {}: no backend; allowed: git, cloud", cfg.display())
        );
    }

    #[test]
    fn resolve_needs_string_values() {
        let tmp = TempDir::new().unwrap();
        let cfg = file(tmp.path(), ".yman.toml", "backend = 1\n");
        let err = resolve_with(tmp.path(), &env_of(&[])).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("invalid {}: backend must be a string", cfg.display())
        );
    }

    #[test]
    fn resolve_needs_project_for_a_cloud_file() {
        let tmp = TempDir::new().unwrap();
        let cfg = file(
            tmp.path(),
            ".yman.toml",
            "backend = \"cloud\"\nurl = \"https://t.example.com\"\n",
        );
        let err = resolve_with(tmp.path(), &env_of(&[])).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("invalid {}: backend \"cloud\" needs project", cfg.display())
        );
    }

    #[test]
    fn resolve_needs_url_for_a_cloud_file() {
        let tmp = TempDir::new().unwrap();
        let cfg = file(
            tmp.path(),
            ".yman.toml",
            "backend = \"cloud\"\nproject = \"LGT\"\n",
        );
        let err = resolve_with(tmp.path(), &env_of(&[])).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("invalid {}: backend \"cloud\" needs url", cfg.display())
        );
    }

    #[test]
    fn resolve_checks_a_file_url() {
        let tmp = TempDir::new().unwrap();
        let cfg = file(
            tmp.path(),
            ".yman.toml",
            "backend = \"cloud\"\nurl = \"http://t.example.com\"\nproject = \"LGT\"\n",
        );
        let err = resolve_with(tmp.path(), &env_of(&[])).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!(
                "invalid {}: url \"http://t.example.com\" is not https://<host>[:<port>] (http is allowed only for localhost and 127.0.0.1)",
                cfg.display()
            )
        );
    }

    #[test]
    fn resolve_checks_an_environment_url() {
        let tmp = TempDir::new().unwrap();
        file(
            tmp.path(),
            ".yman.toml",
            "backend = \"cloud\"\nurl = \"https://t.example.com\"\nproject = \"LGT\"\n",
        );
        let env = env_of(&[("YMAN_URL", "http://t.example.com")]);
        let err = resolve_with(tmp.path(), &env).unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid YMAN_URL: url \"http://t.example.com\" is not https://<host>[:<port>] (http is allowed only for localhost and 127.0.0.1)"
        );
    }

    #[test]
    fn resolve_folds_a_toml_error_into_one_line() {
        let tmp = TempDir::new().unwrap();
        let cfg = file(tmp.path(), ".yman.toml", "backend = \n");
        let err = resolve_with(tmp.path(), &env_of(&[]))
            .unwrap_err()
            .to_string();
        assert!(
            err.starts_with(&format!(
                "invalid {}: TOML parse error at line",
                cfg.display()
            )),
            "{err}"
        );
        assert!(!err.contains('\n'), "{err}");
    }

    #[test]
    fn resolve_lets_the_environment_override_one_key() {
        let tmp = TempDir::new().unwrap();
        file(
            tmp.path(),
            ".yman.toml",
            "backend = \"cloud\"\nurl = \"https://file.example.com\"\nproject = \"LGT\"\n",
        );
        let env = env_of(&[("YMAN_URL", "https://env.example.com")]);
        let got = resolve_with(tmp.path(), &env).unwrap();
        let target = got.target.unwrap();
        assert_eq!(target.url, "https://env.example.com");
        assert_eq!(target.project, "LGT");
        assert!(!target.leftover);
    }

    #[test]
    fn resolve_refuses_the_environment_inside_a_git_tracker() {
        let tmp = TempDir::new().unwrap();
        let repo = dirs(tmp.path(), "repo");
        dirs(&repo, ".git");
        dirs(&repo, ".yman");
        let sub = dirs(&repo, "sub");
        let env = env_of(&[
            ("YMAN_URL", "https://t.example.com"),
            ("YMAN_PROJECT", "LGT"),
        ]);
        let err = resolve_with(&sub, &env).unwrap_err();
        assert_eq!(err.to_string(), ENV_IN_GIT);
    }

    #[test]
    fn resolve_takes_both_variables_outside_a_repository() {
        let tmp = TempDir::new().unwrap();
        let plain = dirs(tmp.path(), "plain");
        let env = env_of(&[
            ("YMAN_URL", "https://t.example.com"),
            ("YMAN_PROJECT", "LGT"),
        ]);
        let got = resolve_with(&plain, &env).unwrap();
        let target = got.target.unwrap();
        assert_eq!(target.url, "https://t.example.com");
        assert_eq!(target.project, "LGT");
        assert!(!target.leftover);
    }

    #[test]
    fn resolve_needs_both_variables() {
        let tmp = TempDir::new().unwrap();
        let plain = dirs(tmp.path(), "plain");
        for env in [
            env_of(&[]),
            env_of(&[("YMAN_URL", "https://t.example.com")]),
            env_of(&[("YMAN_PROJECT", "LGT")]),
        ] {
            assert!(resolve_with(&plain, &env).unwrap().target.is_none());
        }
    }

    #[test]
    fn resolve_warns_about_unknown_keys() {
        let tmp = TempDir::new().unwrap();
        file(tmp.path(), ".yman.toml", "backend = \"git\"\ncolor = 1\n");
        let got = resolve_with(tmp.path(), &env_of(&[])).unwrap();
        assert!(got.target.is_none());
        assert_eq!(
            got.warnings,
            vec!["warning: .yman.toml: unknown key color ignored".to_string()]
        );
    }

    #[test]
    fn half_set_names_the_missing_variable() {
        assert_eq!(half_set(true, false), Some(NOTE_URL_ONLY));
        assert_eq!(half_set(false, true), Some(NOTE_PROJECT_ONLY));
        assert_eq!(half_set(true, true), None);
        assert_eq!(half_set(false, false), None);
    }
}
