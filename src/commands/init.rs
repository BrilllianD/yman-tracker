use crate::cli::InitArgs;
use crate::config::{Config, Scheme, TrackerMoved};
use crate::hooks;
use crate::repo::{Context, LOCAL, REMOTE, REMOTE_REF, YDIR_NAME, YdirState};
use crate::task;
use crate::transport::{self, PUSH_ATTEMPTS, PushResult, push};
use anyhow::{Result, bail};
use std::path::Path;

const GITIGNORE: &str = "*.swp\n*~\n.#*\n*.orig\n";
const GITATTRIBUTES: &str =
    "**/d.md merge=union\n**/m.yml merge=ymanmeta\n**/decisions.md merge=union\n";

/// The attribute line `yman decide` makes sure `.yman/.gitattributes` holds.
pub(crate) const DECISIONS_ATTR: &str = "**/decisions.md merge=union";

/// Backfill [`DECISIONS_ATTR`] into a tracker created before `decide` existed.
/// Returns `true` when it changed the file.
pub(crate) fn ensure_decisions_attribute(ydir: &Path) -> Result<bool> {
    use std::io::Write;
    let path = ydir.join(".gitattributes");
    let mut prefix = "";
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            if text.lines().any(|l| l.trim() == DECISIONS_ATTR) {
                return Ok(false);
            }
            if !text.is_empty() && !text.ends_with('\n') {
                prefix = "\n";
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)?;
    writeln!(f, "{prefix}{DECISIONS_ATTR}")?;
    Ok(true)
}

/// The merge driver `.gitattributes` names. Registering it is per-clone — the
/// attribute travels in the history, the `merge.<name>.*` config does not.
const MERGE_DRIVER: &str = "ymanmeta";

const ALREADY_CHECKED_OUT: &str = "refs/yman/local is already checked out in another worktree of this repo; only one .yman per clone is supported";

pub fn run(ctx: &mut Context, a: InitArgs) -> Result<()> {
    let url = resolve_remote(ctx, a.remote.as_deref())?;
    // No origin means a local-only tracker: nothing to fetch from or push to
    // until one is added, and no `remote.origin.fetch` to hang the refspec on.
    let offline = a.offline || url.is_none();

    match ctx.ydir_state() {
        YdirState::Worktree => return repair(ctx, &a, url.as_deref()),
        YdirState::StandaloneRepo => {
            bail!(
                "{YDIR_NAME} is a standalone git repository, not a worktree; move it aside and rerun"
            )
        }
        YdirState::PlainDir => {
            bail!("{YDIR_NAME} exists and is not a yman worktree; move it aside and rerun")
        }
        YdirState::Absent => {}
    }

    // A previous `rm -rf .yman` leaves a stale worktree registration behind.
    ctx.main.run(&["worktree", "prune"])?;
    refuse_second_checkout(ctx)?;

    ctx.exclude_add()?;
    if url.is_some() && !ctx.fetch_refspec_present()? {
        ctx.fetch_refspec_add()?;
    }
    let policy = a.refresh.map(|r| r.as_str()).unwrap_or("lazy");
    ctx.set_cfg("yman.refresh", policy)?;
    if let Some(s) = a.autosync {
        ctx.set_cfg("yman.autosync", s.as_str())?;
    }
    if let Some(author) = &a.author {
        ctx.set_cfg("yman.author", author)?;
    }
    register_merge_driver(ctx)?;

    if !offline {
        transport::fetch(ctx, "fetch failed (see above); use --offline to skip")?;
    }

    // Where does the new worktree start, and whose history is it?
    let mut source = LOCAL_HISTORY;
    let half = half_made(ctx)?;
    if half {
        eprintln!("{FINISHING_NOTE}");
    }
    let fresh = if ctx.main.rev_parse(LOCAL)?.is_some() && !half {
        false
    } else if ctx.main.rev_parse(REMOTE)?.is_some() {
        ctx.main
            .without_hooks()
            .ok(&["update-ref", LOCAL, REMOTE])?;
        source = ORIGIN_HISTORY;
        false
    } else if half {
        true
    } else {
        let tree = ctx
            .main
            .with_stdin(&["mktree"], "")?
            .stdout
            .trim()
            .to_string();
        let commit = ctx.main.out(&["commit-tree", &tree, "-m", "yman: init"])?;
        ctx.main
            .without_hooks()
            .ok(&["update-ref", LOCAL, commit.trim()])?;
        true
    };

    add_worktree(ctx)?;

    let scheme = a.id_scheme.map(Scheme::from).unwrap_or(Scheme::Seq);
    // A push that fails after the tracker exists locally does not undo it:
    // hooks and the summary still follow, and the failure becomes a warning.
    let mut unpublished: Option<anyhow::Error> = None;
    if fresh {
        unpublished = create_history(ctx, scheme, offline)?;
    } else {
        ctx.config = Some(load_history_config(ctx, source)?);
        if a.id_scheme.is_some() {
            warn_scheme_ignored(ctx);
        }
    }

    if a.hooks {
        install_hooks(ctx);
    }

    summary(ctx, url.as_deref(), "initialized")?;
    if let Some(e) = unpublished {
        eprintln!("warning: not published to origin ({e:#}); run: yman sync");
    }
    Ok(())
}

/// Push a tracker we just created. A rejected push means someone created
/// `refs/tasks/main` between our fetch and our push: refetch and adopt their
/// history. If the refetch finds no ref after all (created, then deleted
/// again), there is nothing to adopt and nothing to reset to, so push again —
/// with the same attempt cap and message as `sync`. The local tracker stands
/// either way; `yman sync` publishes it later. A push that fails, or keeps
/// losing the race, comes back as `Ok(Some(why))` for the caller to report; so
/// does a refetch that fails, since the local tracker already exists.
fn publish_fresh(ctx: &mut Context) -> Result<Option<anyhow::Error>> {
    for _ in 0..PUSH_ATTEMPTS {
        match push(ctx) {
            Ok(PushResult::Rejected) => {}
            Ok(_) => return Ok(None),
            Err(e) => return Ok(Some(e)),
        }
        if let Err(e) = transport::fetch(ctx, "fetch failed") {
            return Ok(Some(e));
        }
        if ctx.main.rev_parse(REMOTE)?.is_some() {
            ctx.wt.ok(&["reset", "-q", "--hard", REMOTE])?;
            ctx.main
                .without_hooks()
                .ok(&["update-ref", LOCAL, REMOTE])?;
            eprintln!("warning: remote already had tasks; adopted remote state");
            ctx.config = Some(load_history_config(ctx, ORIGIN_HISTORY)?);
            return Ok(None);
        }
    }
    Ok(Some(anyhow::anyhow!("origin keeps moving")))
}

/// `.yman` is already a worktree: make sure the main-repo side is intact.
fn repair(ctx: &mut Context, a: &InitArgs, url: Option<&str>) -> Result<()> {
    if ctx.check_worktree_head().is_err() {
        reattach_head(ctx)?;
    }
    ctx.exclude_add()?;
    // A local-only tracker gains its refspec here once origin exists.
    if url.is_some() && !ctx.fetch_refspec_present()? {
        ctx.fetch_refspec_add()?;
    }
    if let Some(r) = a.refresh {
        ctx.set_cfg("yman.refresh", r.as_str())?;
    } else if ctx.get_cfg("yman.refresh")?.is_none() {
        ctx.set_cfg("yman.refresh", "lazy")?;
    }
    if let Some(s) = a.autosync {
        ctx.set_cfg("yman.autosync", s.as_str())?;
    }
    if let Some(author) = &a.author {
        ctx.set_cfg("yman.author", author)?;
    }
    register_merge_driver(ctx)?;
    let mut unpublished: Option<anyhow::Error> = None;
    let verb = if half_made(ctx)? {
        eprintln!("{FINISHING_NOTE}");
        let offline = a.offline || url.is_none();
        let scheme = a.id_scheme.map(Scheme::from).unwrap_or(Scheme::Seq);
        unpublished = create_history(ctx, scheme, offline)?;
        "initialized"
    } else {
        ctx.config = Some(load_history_config(ctx, LOCAL_HISTORY)?);
        if a.id_scheme.is_some() {
            warn_scheme_ignored(ctx);
        }
        "already initialized"
    };
    if a.hooks {
        install_hooks(ctx);
    }
    summary(ctx, url, verb)?;
    if let Some(e) = unpublished {
        eprintln!("warning: not published to origin ({e:#}); run: yman sync");
    }
    Ok(())
}

/// `init --hooks` is a convenience on top of a tracker that already exists:
/// a hook yman may not replace is a warning, not a reason to fail.
fn install_hooks(ctx: &Context) {
    if let Err(e) = hooks::install(ctx) {
        eprintln!("warning: {e:#}");
    }
}

const FINISHING_NOTE: &str = "note: finishing an interrupted yman init";

/// `refs/yman/local` as a fresh init leaves it before its own commit lands:
/// one parentless commit with the empty tree.
fn half_made(ctx: &Context) -> Result<bool> {
    if ctx.main.rev_parse(LOCAL)?.is_none() {
        return Ok(false);
    }
    let commits = ctx.main.out(&["rev-list", "--max-count=2", LOCAL])?;
    Ok(commits.lines().count() == 1 && ctx.main.out(&["ls-tree", LOCAL])?.trim().is_empty())
}

/// Write config.toml, .gitignore, .gitattributes into `.yman`, commit
/// `yman: init (<scheme>)`, set `ctx.config`, and publish unless offline.
/// The publish failure comes back as `Ok(Some(why))`, as in `run`.
fn create_history(
    ctx: &mut Context,
    scheme: Scheme,
    offline: bool,
) -> Result<Option<anyhow::Error>> {
    let cfg = Config::new(scheme);
    cfg.save(&ctx.ydir)?;
    std::fs::write(ctx.ydir.join(".gitignore"), GITIGNORE)?;
    std::fs::write(ctx.ydir.join(".gitattributes"), GITATTRIBUTES)?;
    ctx.wt.ok(&["add", "-A"])?;
    ctx.wt.commit(&format!("yman: init ({scheme})"))?;
    ctx.config = Some(cfg);
    if offline {
        return Ok(None);
    }
    publish_fresh(ctx)
}

/// Put `.yman`'s HEAD back on `refs/yman/local` — the repair preflight's
/// `run: yman init` promises. Only when nothing is lost by it: a HEAD with
/// commits or edits the ref lacks would have them read as uncommitted
/// changes against the ref, and the next snapshot would commit that tree,
/// reverting whatever the ref has that HEAD did not.
fn reattach_head(ctx: &Context) -> Result<()> {
    let head = ctx.wt.rev_parse("HEAD")?;
    let local = ctx.main.rev_parse(LOCAL)?;
    let behind = match (&head, &local) {
        (Some(h), Some(l)) if h == l => false,
        (Some(h), Some(l)) if !ctx.wt.is_dirty()? && ctx.wt.is_ancestor(h, l)? => true,
        _ => bail!(
            "{YDIR_NAME} HEAD has commits or changes not on {LOCAL}; resolve them with yman git, then rerun: yman init"
        ),
    };
    if behind {
        ctx.wt.ok(&["checkout", "-q", "--detach", LOCAL])?;
    }
    ctx.wt.ok(&["symbolic-ref", "HEAD", LOCAL])?;
    eprintln!("note: re-attached {YDIR_NAME} HEAD to {LOCAL}");
    Ok(())
}

/// Teach this clone how to run the `m.yml` merge driver. Idempotent, and
/// writes no commit — the `.gitattributes` side of the pair is history, this
/// side is local config. A clone that never ran this falls back to git's text
/// merge, which is what `m.yml` got before the driver existed.
fn register_merge_driver(ctx: &Context) -> Result<()> {
    // git runs the driver through a shell, so the path is quoted: `yman` need
    // not be on PATH, and an installed binary may live somewhere with spaces,
    // `$`, quotes or backslashes, none of which mean anything inside '…'.
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "yman".to_string());
    ctx.set_cfg(
        &format!("merge.{MERGE_DRIVER}.name"),
        "yman m.yml field-wise merge",
    )?;
    ctx.set_cfg(
        &format!("merge.{MERGE_DRIVER}.driver"),
        &format!("{} merge-driver %O %A %B", sh_quote(&exe)),
    )?;
    Ok(())
}

/// Why this clone's `m.yml` merge driver would not run, or `None`. Only a
/// program yman can resolve the way git's shell would is judged: one that is
/// `~`, `$` or `"` quoted, or a relative path (git runs from the toplevel, not
/// our cwd), is taken as working.
pub(crate) fn merge_driver_problem(ctx: &Context) -> Result<Option<String>> {
    let key = format!("merge.{MERGE_DRIVER}.driver");
    let driver = ctx.get_cfg(&key)?.filter(|d| !d.trim().is_empty());
    let Some(driver) = driver else {
        return Ok(Some(format!("merge driver {key} is not set")));
    };
    let driver = driver.trim_start();
    let program = match sh_unquote(driver) {
        Some((word, _)) if driver.starts_with('\'') => word,
        _ => driver.split_whitespace().next().unwrap_or("").to_string(),
    };
    if program.starts_with(['~', '"', '$']) || (program.contains('/') && !program.starts_with('/'))
    {
        return Ok(None);
    }
    let why = if program.contains('/') {
        let p = Path::new(&program);
        if !p.is_file() {
            "does not exist"
        } else if !hooks::is_executable(p) {
            "is not executable"
        } else {
            return Ok(None);
        }
    } else if hooks::on_path(&program).is_none() {
        "does not exist"
    } else {
        return Ok(None);
    };
    Ok(Some(format!(
        "merge driver {key} runs {program}, which {why}"
    )))
}

/// Read one shell word written by [`sh_quote`] from the start of `s`; returns
/// it and the rest.
fn sh_unquote(s: &str) -> Option<(String, &str)> {
    let mut word = String::new();
    let mut rest = s;
    loop {
        rest = rest.strip_prefix('\'')?;
        let end = rest.find('\'')?;
        word.push_str(&rest[..end]);
        rest = &rest[end + 1..];
        match rest.strip_prefix("\\'") {
            Some(after) => {
                word.push('\'');
                rest = after;
            }
            None => return Some((word, rest)),
        }
    }
}

/// One shell word, whatever `s` holds: single-quoted, with each `'` closed,
/// escaped and reopened.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn warn_scheme_ignored(ctx: &Context) {
    eprintln!(
        "warning: id scheme is \"{}\" (from config.toml); --id-scheme ignored",
        ctx.config().ids.scheme
    );
}

/// The URL we report, creating `origin` when the user supplied one and the
/// repo has none (push and fetch both address `origin` by name). `None` is a
/// repo with no origin and no `--remote`: the tracker stays local.
fn resolve_remote(ctx: &Context, requested: Option<&str>) -> Result<Option<String>> {
    match (ctx.origin_url()?, requested) {
        (Some(existing), Some(given)) if existing != given => {
            eprintln!("warning: origin already points at {existing}; --remote ignored");
            Ok(Some(existing))
        }
        (Some(existing), _) => Ok(Some(existing)),
        (None, Some(given)) => {
            ctx.main.ok(&["remote", "add", "origin", given])?;
            eprintln!("note: added remote \"origin\" -> {given}");
            Ok(Some(given.to_string()))
        }
        (None, None) => {
            eprintln!(
                "note: no \"origin\" remote; tasks stay local until you run: yman init --remote <url>"
            );
            Ok(None)
        }
    }
}

/// `.yman` is added with `--detach`, and git guards only branches against a
/// second checkout, so from a linked worktree of the project `worktree add`
/// would happily make a second `.yman` on the same ref. Ask git who has it.
fn refuse_second_checkout(ctx: &Context) -> Result<()> {
    let list = ctx.main.out(&["worktree", "list", "--porcelain"])?;
    if list.lines().any(|l| l == format!("branch {LOCAL}")) {
        bail!(ALREADY_CHECKED_OUT);
    }
    Ok(())
}

fn add_worktree(ctx: &mut Context) -> Result<()> {
    let ydir = ctx.ydir.to_string_lossy().into_owned();
    // `worktree add` fires `post-checkout` with `.yman` as its working
    // directory, so this one main-repo call runs without the user's hooks.
    // The user's hooks, a `reference-transaction` one included, are not for
    // yman's own refs.
    let out = ctx
        .main
        .without_hooks()
        .run(&["worktree", "add", "--detach", &ydir, LOCAL])?;
    if !out.ok() {
        if out.stderr.contains("already checked out")
            || out.stderr.contains("is already used by worktree")
        {
            bail!(ALREADY_CHECKED_OUT);
        }
        eprint!("{}", out.stderr);
        bail!("git worktree add failed");
    }
    // Point HEAD at the ref itself, so commits made here move refs/yman/local
    // while staying invisible to `git branch`.
    ctx.wt.ok(&["symbolic-ref", "HEAD", LOCAL])?;
    ctx.relearn_wt_gitdir();
    Ok(())
}

/// Which history `.yman` holds, for `load_history_config`'s message.
const ORIGIN_HISTORY: &str = "refs/tasks/main on origin";
const LOCAL_HISTORY: &str = LOCAL;

fn load_history_config(ctx: &Context, source: &str) -> Result<Config> {
    Config::load(&ctx.ydir).map_err(|e| {
        // A tombstone is not a broken history: it says where the tracker
        // went, and `init` must not bury that under its own prefix.
        if e.downcast_ref::<TrackerMoved>().is_some() {
            return e;
        }
        anyhow::anyhow!("{source} is not a yman history (missing or invalid config.toml): {e:#}")
    })
}

fn summary(ctx: &Context, url: Option<&str>, verb: &str) -> Result<()> {
    let tasks = task::list(&ctx.ydir)?.len();
    let refresh = ctx.refresh_policy()?;
    refresh.warn();
    let refresh = refresh.value.as_str();
    let hooks_state = if hooks::all_installed(ctx)? {
        "installed"
    } else {
        "not installed"
    };
    println!("{verb} {YDIR_NAME}");
    println!("  scheme:   {}", ctx.config().ids.scheme);
    match url {
        Some(url) => println!("  remote:   {url}  ({REMOTE_REF})"),
        None => println!("  remote:   none (local only)"),
    }
    println!("  refresh:  {refresh}");
    println!("  hooks:    {hooks_state}");
    println!("  tasks:    {tasks}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sh_quote_survives_the_shell() {
        for path in [
            "/usr/bin/yman",
            "/opt/my tools/yman",
            "/tmp/a\"b/yman",
            "/tmp/$HOME/yman",
            "/tmp/`id`/yman",
            "/tmp/it's/yman",
            "\\\\server\\share\\yman.exe",
        ] {
            let out = std::process::Command::new("sh")
                .arg("-c")
                .arg(format!("printf '%s' {}", sh_quote(path)))
                .output()
                .unwrap();
            assert_eq!(String::from_utf8(out.stdout).unwrap(), path);
        }
    }

    #[test]
    fn sh_unquote_reads_what_sh_quote_wrote() {
        for path in [
            "/usr/bin/yman",
            "/opt/my tools/yman",
            "/tmp/a\"b/yman",
            "/tmp/it's/yman",
            "\\\\server\\share\\yman.exe",
        ] {
            let driver = format!("{} merge-driver %O %A %B", sh_quote(path));
            assert_eq!(
                sh_unquote(&driver),
                Some((path.to_string(), " merge-driver %O %A %B"))
            );
        }
        assert_eq!(sh_unquote("yman merge-driver"), None);
    }

    #[test]
    fn ensure_decisions_attribute_cases() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join(".gitattributes");

        assert!(ensure_decisions_attribute(dir.path()).unwrap());
        assert_eq!(
            std::fs::read_to_string(&f).unwrap(),
            format!("{DECISIONS_ATTR}\n")
        );

        std::fs::write(&f, "**/d.md merge=union\n**/m.yml merge=ymanmeta\n").unwrap();
        assert!(ensure_decisions_attribute(dir.path()).unwrap());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), GITATTRIBUTES);

        std::fs::write(&f, "**/d.md merge=union").unwrap();
        assert!(ensure_decisions_attribute(dir.path()).unwrap());
        assert_eq!(
            std::fs::read_to_string(&f).unwrap(),
            format!("**/d.md merge=union\n{DECISIONS_ATTR}\n")
        );

        let padded = format!("{DECISIONS_ATTR}  \n");
        std::fs::write(&f, &padded).unwrap();
        assert!(!ensure_decisions_attribute(dir.path()).unwrap());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), padded);
    }
}
