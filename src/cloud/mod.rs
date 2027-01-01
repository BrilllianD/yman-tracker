//! Backend detection (cloud §2.1-2.4).
//!
//! A `.yman.toml` at the root of a repository, or `YMAN_URL` and
//! `YMAN_PROJECT` outside a git-mode tracker, select the cloud backend. This
//! module reads the file and the linked work tree's git metadata by hand: no
//! `repo` or `git` code and no git process run before the fork in `main`.
//!
//! Without the `cloud` feature [`dispatch`] refuses every cloud command with
//! the §2.4 line; with it, every command has a cloud answer.

#[cfg(feature = "cloud")]
mod add;
#[cfg(feature = "cloud")]
mod attach;
#[cfg(feature = "cloud")]
mod cat;
#[cfg(feature = "cloud")]
mod client;
#[cfg(feature = "cloud")]
pub(crate) use client::poke;
#[cfg(feature = "cloud")]
mod comment;
#[cfg(feature = "cloud")]
mod decide;
#[cfg(feature = "cloud")]
mod decisions;
#[cfg(feature = "cloud")]
mod edit;
#[cfg(feature = "cloud")]
mod inbox;
#[cfg(feature = "cloud")]
mod init;
#[cfg(feature = "cloud")]
mod log;
#[cfg(feature = "cloud")]
mod login;
#[cfg(feature = "cloud")]
mod ls;
#[cfg(feature = "cloud")]
mod plan;
#[cfg(feature = "cloud")]
mod refusal;
#[cfg(feature = "cloud")]
mod retire;
#[cfg(feature = "cloud")]
mod rm;
#[cfg(feature = "cloud")]
mod set;
#[cfg(feature = "cloud")]
mod show;
#[cfg(feature = "cloud")]
mod state;
#[cfg(feature = "cloud")]
mod status;
#[cfg(feature = "cloud")]
mod tags;
#[cfg(feature = "cloud")]
mod token;
#[cfg(feature = "cloud")]
mod verbs;
#[cfg(feature = "cloud")]
mod wire;

use crate::cli::{Cmd, RefreshArgs};
#[cfg(feature = "cloud")]
use crate::cli::{HooksAction, HooksArgs, IdArgs, SyncArgs};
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
    let host = if authority.starts_with('[') {
        let close = authority
            .find(']')
            .ok_or_else(|| invalid_url(source, url))?;
        if close == 1 {
            return Err(invalid_url(source, url));
        }
        let after = &authority[close + 1..];
        let port_ok = match after.strip_prefix(':') {
            Some(port) => !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()),
            None => after.is_empty(),
        };
        if !port_ok {
            return Err(invalid_url(source, url));
        }
        &authority[..=close]
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => {
                if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
                    return Err(invalid_url(source, url));
                }
                host
            }
            None => authority,
        }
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
    let table: toml::Table = toml::from_str(&text).map_err(|e| invalid_toml(&display, &e))?;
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

/// A TOML error as the `invalid <path>: <first line>: <message>` line shared
/// with `.yman.toml`; the parser's snippet never reaches the message.
pub(super) fn invalid_toml(display: &str, e: &toml::de::Error) -> anyhow::Error {
    let rendered = e.to_string();
    let first = rendered.lines().next().unwrap_or_default();
    let message = e.message().trim().replace('\n', "; ");
    anyhow!("invalid {display}: {first}: {message}")
}

/// An env variable that is unset, empty or not UTF-8 counts as unset.
pub(super) fn env_var(name: &str) -> Option<String> {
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

/// `init --cloud`: its flags name the target, so `main` answers it before
/// detection: no `.yman.toml` is read and no git process runs.
#[cfg(feature = "cloud")]
pub fn init_cloud(url: &str, project: &str) -> Result<()> {
    init::run_cloud(url, project)
}

/// Without the feature there is no server to check and nothing to write: the
/// §2.4 refusal is built from the flags alone.
#[cfg(not(feature = "cloud"))]
pub fn init_cloud(url: &str, project: &str) -> Result<()> {
    Err(refuse(
        &Target {
            url: url.to_string(),
            project: project.to_string(),
            leftover: false,
        },
        "init",
    ))
}

/// `retire`: the flags, else `.yman.toml`, never `YMAN_URL` or
/// `YMAN_PROJECT`. `main` answers it before detection, as `init --cloud`.
pub fn retire(cloud: Option<&str>, project: Option<&str>) -> Result<()> {
    let target = retire_target(cloud, project)?;
    #[cfg(feature = "cloud")]
    return retire::run(&target);
    #[cfg(not(feature = "cloud"))]
    Err(refuse(&target, "retire"))
}

fn retire_target(cloud: Option<&str>, project: Option<&str>) -> Result<Target> {
    // `check_url` repeats the value it refuses, user information included.
    let hidden = |e: anyhow::Error| anyhow::Error::msg(hide_refused(&format!("{e:#}")));
    if let (Some(url), Some(project)) = (cloud, project) {
        check_url("--cloud", url).map_err(hidden)?;
        return Ok(Target {
            url: url.to_string(),
            project: project.to_string(),
            leftover: false,
        });
    }
    let resolved = resolve(&std::env::current_dir()?, &|_| None).map_err(hidden)?;
    for warning in &resolved.warnings {
        eprintln!("{warning}");
    }
    resolved.target.ok_or_else(|| {
        anyhow!("no .yman.toml here; name the server: yman retire --cloud <URL> --project <KEY>")
    })
}

/// The message of a refused url, with `<scheme>://` and what follows the last
/// `@` for its value. A password may hold `/`, a quote or a space, where the
/// general rule of `redact` stops.
fn hide_refused(message: &str) -> String {
    let value = message.split_once("url \"").and_then(|(head, rest)| {
        let (value, tail) = rest.rsplit_once("\" is not https://")?;
        Some((head, value, tail))
    });
    let Some((head, value, tail)) = value else {
        return crate::transport::redact(message);
    };
    let value = match value.rfind('@') {
        Some(at) => {
            // A `://` after the user part would bring that part back.
            let is_name = |s: &str| {
                s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
            };
            let scheme = match value[..at].find("://") {
                Some(end) if is_name(&value[..end]) => &value[..end + 3],
                _ => "",
            };
            format!("{scheme}{}", &value[at + 1..])
        }
        None => value.to_string(),
    };
    format!("{head}url \"{value}\" is not https://{tail}")
}

/// Answer every cloud command. The table is exhaustive on purpose: a new
/// command must decide what cloud mode does with it (cloud §9.2 rule 4). Each
/// command takes its arguments apart with a pattern that names every field;
/// `cloud_decides_about_every_flag` in `tests/cloud.rs` checks it.
pub fn dispatch(target: &Target, cmd: Cmd) -> Result<()> {
    let quiet = matches!(&cmd, Cmd::Refresh(RefreshArgs { quiet: true }));
    if target.leftover && !quiet {
        eprintln!("{LEFTOVER}");
    }
    match cmd {
        Cmd::Refresh(RefreshArgs { quiet: true }) => Ok(()),
        Cmd::Retire(_) => unreachable!("main answers retire before detection"),
        Cmd::Guide | Cmd::Completions(_) | Cmd::Man(_) | Cmd::MergeDriver(_) => {
            unreachable!("main answers documentation commands and merge-driver before detection")
        }
        #[cfg(feature = "cloud")]
        Cmd::Init(a) => init::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Init(_) => Err(refuse(target, "init")),
        #[cfg(feature = "cloud")]
        Cmd::Add(a) => add::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Add(_) => Err(refuse(target, "add")),
        #[cfg(feature = "cloud")]
        Cmd::Ls(a) => ls::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Ls(_) => Err(refuse(target, "ls")),
        #[cfg(feature = "cloud")]
        Cmd::Show(a) => show::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Show(_) => Err(refuse(target, "show")),
        #[cfg(feature = "cloud")]
        Cmd::Plan(a) => plan::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Plan(_) => Err(refuse(target, "plan")),
        #[cfg(feature = "cloud")]
        Cmd::Edit(a) => edit::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Edit(_) => Err(refuse(target, "edit")),
        #[cfg(feature = "cloud")]
        Cmd::Set(a) => set::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Set(_) => Err(refuse(target, "set")),
        #[cfg(feature = "cloud")]
        Cmd::Claim(a) => verbs::claim(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Claim(_) => Err(refuse(target, "claim")),
        #[cfg(feature = "cloud")]
        Cmd::Start(a) => verbs::verb(target, "start", a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Start(_) => Err(refuse(target, "start")),
        #[cfg(feature = "cloud")]
        Cmd::Done(a) => verbs::verb(target, "done", a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Done(_) => Err(refuse(target, "done")),
        #[cfg(feature = "cloud")]
        Cmd::Move(a) => verbs::run_move(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Move(_) => Err(refuse(target, "move")),
        #[cfg(feature = "cloud")]
        Cmd::Cancel(a) => verbs::verb(target, "cancel", a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Cancel(_) => Err(refuse(target, "cancel")),
        #[cfg(feature = "cloud")]
        Cmd::Reopen(a) => verbs::verb(target, "reopen", a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Reopen(_) => Err(refuse(target, "reopen")),
        #[cfg(feature = "cloud")]
        Cmd::Prio(a) => verbs::run_prio(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Prio(_) => Err(refuse(target, "prio")),
        #[cfg(feature = "cloud")]
        Cmd::Rm(a) => rm::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Rm(_) => Err(refuse(target, "rm")),
        #[cfg(feature = "cloud")]
        Cmd::Attach(a) => attach::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Attach(_) => Err(refuse(target, "attach")),
        #[cfg(feature = "cloud")]
        Cmd::Detach(a) => attach::run_detach(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Detach(_) => Err(refuse(target, "detach")),
        #[cfg(feature = "cloud")]
        Cmd::Cat(a) => cat::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Cat(_) => Err(refuse(target, "cat")),
        #[cfg(feature = "cloud")]
        Cmd::Comment(a) => comment::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Comment(_) => Err(refuse(target, "comment")),
        #[cfg(feature = "cloud")]
        Cmd::Decide(a) => decide::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Decide(_) => Err(refuse(target, "decide")),
        #[cfg(feature = "cloud")]
        Cmd::Decisions(a) => decisions::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Decisions(_) => Err(refuse(target, "decisions")),
        #[cfg(feature = "cloud")]
        Cmd::Path(IdArgs { id }) => Err(path(target, &id)),
        #[cfg(not(feature = "cloud"))]
        Cmd::Path(_) => Err(refuse(target, "path")),
        #[cfg(feature = "cloud")]
        Cmd::Tags(a) => tags::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Tags(_) => Err(refuse(target, "tags")),
        #[cfg(feature = "cloud")]
        Cmd::State(a) => state::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::State(_) => Err(refuse(target, "state")),
        #[cfg(feature = "cloud")]
        Cmd::Log(a) => log::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Log(_) => Err(refuse(target, "log")),
        #[cfg(feature = "cloud")]
        Cmd::Status(a) => status::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Status(_) => Err(refuse(target, "status")),
        #[cfg(feature = "cloud")]
        Cmd::Login(a) => login::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Login(_) => Err(refuse(target, "login")),
        #[cfg(feature = "cloud")]
        Cmd::Inbox(a) => inbox::run(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Inbox(_) => Err(refuse(target, "inbox")),
        #[cfg(feature = "cloud")]
        Cmd::Refresh(RefreshArgs { quiet: false }) => refresh_note(),
        #[cfg(not(feature = "cloud"))]
        Cmd::Refresh(_) => Err(refuse(target, "refresh")),
        #[cfg(feature = "cloud")]
        Cmd::Hooks(a) => hooks(a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Hooks(_) => Err(refuse(target, "hooks")),
        #[cfg(feature = "cloud")]
        Cmd::Sync(a) => sync(target, a),
        #[cfg(not(feature = "cloud"))]
        Cmd::Sync(_) => Err(refuse(target, "sync")),
        #[cfg(feature = "cloud")]
        Cmd::Git(_) => Err(anyhow!("no task history in git in cloud mode")),
        #[cfg(not(feature = "cloud"))]
        Cmd::Git(_) => Err(refuse(target, "git")),
    }
}

/// Cloud mode has no merge of its own, so `--continue` and `--abort` have
/// nothing to finish; the other syncs report the no-op summary git mode would
/// print after an empty round.
#[cfg(feature = "cloud")]
fn sync(target: &Target, a: SyncArgs) -> Result<()> {
    // Nothing is ever pushed, so `--no-push` asks for what happens anyway.
    let SyncArgs {
        cont,
        abort,
        no_push: _,
    } = a;
    if cont || abort {
        bail!("no merge in progress");
    }
    println!(
        "synced  pulled 0, pushed 0, renumbered 0   cloud {} {}",
        target.url, target.project
    );
    Ok(())
}

/// Plain `refresh` has nothing to fetch or merge in cloud mode; `--quiet` is
/// answered before this match and stays silent.
#[cfg(feature = "cloud")]
fn refresh_note() -> Result<()> {
    eprintln!("note: cloud mode, nothing to refresh");
    Ok(())
}

/// `hooks status` reports that git hooks are not used; installing or removing
/// one is a refusal.
#[cfg(feature = "cloud")]
fn hooks(a: HooksArgs) -> Result<()> {
    let HooksArgs { action } = a;
    match action {
        HooksAction::Status => {
            println!("hooks: not used (cloud mode)");
            Ok(())
        }
        HooksAction::Install | HooksAction::Remove => {
            Err(anyhow!("hooks are not used in cloud mode"))
        }
    }
}

/// The `path` refusal names the web URL instead of a folder. An all-digit id
/// is local to the configured project, so it gains the `<KEY>-` prefix; any
/// other id is passed through as typed.
#[cfg(feature = "cloud")]
fn path(target: &Target, id: &str) -> anyhow::Error {
    let full = if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
        format!("{}-{id}", target.project)
    } else {
        id.to_string()
    };
    anyhow!(
        "no task folder in cloud mode ({full} is at {})",
        wire::task_url(&target.url, &full)
    )
}

#[cfg(not(feature = "cloud"))]
fn refuse(target: &Target, _cmd: &str) -> anyhow::Error {
    anyhow!(
        "this repository keeps its tasks at {} (project {}), and this yman was built without cloud support; reinstall without --no-default-features: cargo install yman-tracker",
        target.url,
        target.project
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::{CommandFactory, Parser};
    use std::collections::{BTreeSet, HashMap};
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
            "https://[::1]",
            "https://[::1]:8443",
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
            "https://[::1",
            "https://[]",
            "https://[::1]x",
            "https://[::1]:",
            "http://[::1]:9",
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

    fn init_error(args: &[&str]) -> clap::error::Error {
        Cli::try_parse_from(["yman", "init"].iter().copied().chain(args.iter().copied()))
            .unwrap_err()
    }

    #[test]
    fn init_project_needs_cloud() {
        for args in [
            &["--project", "LGT"][..],
            &["--cloud", "https://t.example.com"][..],
        ] {
            let err = init_error(args);
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::MissingRequiredArgument,
                "{args:?}"
            );
        }
    }

    #[test]
    fn init_cloud_conflicts_with_git_flags() {
        for flag in [
            &["--offline"][..],
            &["--hooks"][..],
            &["--remote", "x"][..],
            &["--id-scheme", "seq"][..],
            &["--author", "x"][..],
            &["--refresh", "manual"][..],
            &["--autosync", "push"][..],
        ] {
            let mut args = vec!["--cloud", "https://t.example.com", "--project", "LGT"];
            args.extend_from_slice(flag);
            let err = init_error(&args);
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "{args:?}"
            );
        }
    }

    #[test]
    fn init_rejects_an_empty_project() {
        let err = init_error(&["--cloud", "https://t.example.com", "--project", ""]);
        assert_eq!(err.kind(), clap::error::ErrorKind::InvalidValue);
    }

    fn inbox_error(args: &[&str]) -> clap::error::Error {
        Cli::try_parse_from(
            ["yman", "inbox"]
                .iter()
                .copied()
                .chain(args.iter().copied()),
        )
        .unwrap_err()
    }

    #[test]
    fn inbox_flag_rules() {
        for (args, kind) in [
            (
                &["read"][..],
                clap::error::ErrorKind::MissingRequiredArgument,
            ),
            (
                &["read", "a", "--all"][..],
                clap::error::ErrorKind::ArgumentConflict,
            ),
            (&["-n", "0"][..], clap::error::ErrorKind::ValueValidation),
            (&["-n", "201"][..], clap::error::ErrorKind::ValueValidation),
        ] {
            assert_eq!(inbox_error(args).kind(), kind, "{args:?}");
        }
        for args in [
            &["-n", "200", "--all", "--json"][..],
            &["read", "a", "b"][..],
        ] {
            Cli::try_parse_from(
                ["yman", "inbox"]
                    .iter()
                    .copied()
                    .chain(args.iter().copied()),
            )
            .unwrap_or_else(|e| panic!("{args:?}: {e}"));
        }
    }

    #[cfg(not(feature = "cloud"))]
    #[test]
    fn init_cloud_without_the_feature_refuses() {
        let err = init_cloud("https://t.example.test", "LGT").unwrap_err();
        assert_eq!(
            format!("error: {err:#}"),
            format!("error: {}", refusal_line("init"))
        );
    }

    #[cfg(not(feature = "cloud"))]
    #[test]
    fn retire_without_the_feature_refuses() {
        let err = retire(Some("https://t.example.test"), Some("LGT")).unwrap_err();
        assert_eq!(
            format!("error: {err:#}"),
            format!("error: {}", refusal_line("retire"))
        );
    }

    #[cfg(not(feature = "cloud"))]
    fn refusal_line(_cmd: &str) -> String {
        "this repository keeps its tasks at https://t.example.test (project LGT), and this yman \
         was built without cloud support; reinstall without --no-default-features: cargo install \
         yman-tracker"
            .to_string()
    }

    /// The outcome of a command the cloud build answers without a request;
    /// `None` in that build means the command has no cloud arm. The
    /// `not(feature)` build always expects `refusal_line`.
    #[cfg(feature = "cloud")]
    fn answer(name: &str) -> Option<Result<(), String>> {
        match name {
            "path" => Some(Err(
                "no task folder in cloud mode (LGT-1 is at https://t.example.test/tasks/LGT-1)"
                    .to_string(),
            )),
            "git" => Some(Err("no task history in git in cloud mode".to_string())),
            "hooks" | "sync" | "refresh" => Some(Ok(())),
            _ => None,
        }
    }

    #[cfg(not(feature = "cloud"))]
    fn answer(_name: &str) -> Option<Result<(), String>> {
        None
    }

    /// Commands with a cloud arm: their names stay in the exhaustive set
    /// below, but `dispatch` must not run (it would ask the network).
    #[cfg(feature = "cloud")]
    const SERVED: &[&str] = &[
        "status",
        "login",
        "ls",
        "plan",
        "show",
        "tags",
        "state",
        "add",
        "set",
        "start",
        "done",
        "move",
        "cancel",
        "reopen",
        "prio",
        "rm",
        "attach",
        "detach",
        "cat",
        "comment",
        "edit",
        "log",
        "init",
        "inbox",
        "claim",
        "decide",
        "decisions",
    ];
    #[cfg(not(feature = "cloud"))]
    const SERVED: &[&str] = &[];

    /// One argv per command, so the exhaustive match in [`dispatch`] is
    /// proven to decide every case.
    const TABLE: &[(&str, &[&str])] = &[
        ("init", &["init"]),
        ("add", &["add", "T"]),
        ("ls", &["ls"]),
        ("show", &["show", "1"]),
        ("plan", &["plan", "1"]),
        ("edit", &["edit", "1"]),
        ("set", &["set", "1", "--title", "x"]),
        ("claim", &["claim", "1"]),
        ("start", &["start", "1"]),
        ("done", &["done", "1"]),
        ("move", &["move", "1", "done"]),
        ("cancel", &["cancel", "1"]),
        ("reopen", &["reopen", "1"]),
        ("prio", &["prio", "1", "5"]),
        ("rm", &["rm", "1"]),
        ("attach", &["attach", "1", "file"]),
        ("detach", &["detach", "1", "name"]),
        ("cat", &["cat", "1", "name"]),
        ("comment", &["comment", "1"]),
        (
            "decide",
            &[
                "decide",
                "1",
                "-m",
                "x",
                "--why",
                "y",
                "--evidence",
                "inferred: z",
            ],
        ),
        ("decisions", &["decisions"]),
        ("path", &["path", "1"]),
        ("tags", &["tags"]),
        ("state", &["state"]),
        ("log", &["log"]),
        ("status", &["status"]),
        ("login", &["login"]),
        ("inbox", &["inbox"]),
        ("refresh", &["refresh"]),
        ("hooks", &["hooks", "status"]),
        ("sync", &["sync"]),
        ("git", &["git", "status"]),
    ];

    #[test]
    fn dispatch_refuses_every_command() {
        let target = Target {
            url: "https://t.example.test".to_string(),
            project: "LGT".to_string(),
            leftover: false,
        };

        for (name, argv) in TABLE {
            let cli = Cli::try_parse_from(["yman"].iter().copied().chain(argv.iter().copied()))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            if SERVED.contains(name) {
                continue;
            }
            let got = dispatch(&target, cli.cmd).map_err(|e| e.to_string());
            match answer(name) {
                Some(want) => assert_eq!(got, want, "{name}"),
                #[cfg(feature = "cloud")]
                None => panic!("{name}: neither served nor answered in cloud mode"),
                #[cfg(not(feature = "cloud"))]
                None => assert_eq!(got, Err(refusal_line(name)), "{name}"),
            }
        }

        let command = Cli::command();
        let names: BTreeSet<&str> = command
            .get_subcommands()
            .map(|c| c.get_name())
            .filter(|n| !["guide", "completions", "man", "merge-driver", "retire"].contains(n))
            .collect();
        let table_names: BTreeSet<&str> = TABLE.iter().map(|(name, _)| *name).collect();
        assert_eq!(table_names, names);

        let quiet = Cli::try_parse_from(["yman", "refresh", "--quiet"]).unwrap();
        dispatch(&target, quiet.cmd).unwrap();
    }
}
