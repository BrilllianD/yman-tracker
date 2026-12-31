//! `yman retire`: publish the tombstone of a converted tracker, so that old
//! clones stop at `sync`.
//!
//! The tombstone's only parent is the commit the server converted, and it is
//! pushed without force: origin accepts it only while `refs/tasks/main` is
//! that commit or an older one, so a commit the server never read cannot be
//! covered. Nothing here touches `.yman`, `refs/yman/local`, the index or
//! `FETCH_HEAD`. Git reads every object as it is, never its replacement, and
//! nothing printed holds the user part of an address.

use crate::cloud::Target;
use crate::cloud::client::{Client, unexpected};
use crate::cloud::wire::Conversion;
use crate::config;
use crate::git::Git;
use crate::repo::{self, Context, LOCAL, REMOTE_REF, YdirState};
use crate::task::one_line;
use crate::transport::{PushResult, push_commit, redact};
use anyhow::{Result, anyhow, bail};

const NO_REF: &str = "origin has no refs/tasks/main; nothing to retire";
const UNMARKED: &str = "cannot mark config.toml as moved; nothing pushed";
const PUSHED_ELSEWHERE: &str = "the tombstone was pushed to the push address, but origin pushes to another address than it fetches from; refs/tasks/main at the fetch address is unchanged";
const PUSHES_ELSEWHERE: &str = "origin pushes to another address than it fetches from; refs/tasks/main at the fetch address is unchanged";
const PUSHED_BACK: &str =
    "the tombstone was pushed, but refs/tasks/main is still the converted commit; run: yman retire";
const PUSHED_UNREAD: &str =
    "the tombstone was pushed, but refs/tasks/main could not be read again; run: yman retire";

/// The server's answer, checked.
struct Converted {
    head: String,
    moved_to: String,
    url: String,
    key: String,
}

/// The addresses of `origin` as git uses them, `insteadOf` and
/// `pushInsteadOf` applied.
struct Addresses {
    fetch: Vec<String>,
    push: Vec<String>,
}

impl Addresses {
    fn read(git: &Git) -> Result<Self> {
        let list = |args: &[&str]| -> Result<Vec<String>> {
            Ok(git.out(args)?.lines().map(str::to_string).collect())
        };
        Ok(Addresses {
            fetch: list(&["remote", "get-url", "--all", "origin"])?,
            push: list(&["remote", "get-url", "--push", "--all", "origin"])?,
        })
    }

    /// Does a push go anywhere but to the address a fetch reads?
    fn differ(&self) -> bool {
        self.push.len() != 1 || self.fetch.first() != self.push.first()
    }

    /// `text` without the user part of any of these addresses, taken literally
    /// because a password may hold `/`, a quote or a space; then without that
    /// of any other address, by the general rule.
    fn hide(&self, text: &str) -> String {
        let mut users: Vec<&str> = self
            .fetch
            .iter()
            .chain(&self.push)
            .filter_map(|address| {
                let (scheme, rest) = address.split_once("://")?;
                // The `@` of a path on this machine is no user part.
                let at = rest.rfind('@').filter(|_| scheme != "file")?;
                Some(&rest[..=at])
            })
            // An empty user part would take every `@` of the text away.
            .filter(|user| *user != "@")
            .collect();
        // The longest first: one user part may end with another.
        users.sort_by_key(|user| std::cmp::Reverse(user.len()));
        let mut text = text.to_string();
        for user in users {
            text = text.replace(user, "");
        }
        redact(&text)
    }
}

/// What `refs/tasks/main` of origin holds.
enum Head {
    /// The commit the server converted.
    Converted,
    /// Its tombstone.
    Retired,
    Other,
}

pub(super) fn run(target: &Target) -> Result<()> {
    let mut ctx = repo::discover()?;
    ctx.main = ctx.main.without_replace();
    ctx.wt = ctx.wt.without_replace();
    if ctx.origin_url()?.is_none() {
        bail!("no \"origin\" remote; retire publishes to origin");
    }
    let addresses = Addresses::read(&ctx.main)?;
    retire(&ctx, &addresses, target).map_err(|err| {
        let text = format!("{err:#}");
        let hidden = addresses.hide(&text);
        // An untouched error keeps its type, and with it its exit code.
        if hidden == text {
            err
        } else {
            anyhow::Error::msg(hidden)
        }
    })
}

fn retire(ctx: &Context, addresses: &Addresses, target: &Target) -> Result<()> {
    let client = Client::new(target)?;
    let answer: Conversion = client.read(
        "/projects/conversion/get",
        &[("project", target.project.clone())],
    )?;
    let conv = check(target, answer)?;

    let Some(head) = read_head(ctx, addresses)? else {
        bail!(NO_REF);
    };
    match classify(&ctx.main, &head, &conv)? {
        Head::Retired => {
            let warnings = local_warnings(ctx, &head)?;
            report(addresses, already(&conv), &warnings);
            return Ok(());
        }
        Head::Other => return Err(other_head(&ctx.main, &head, &conv, None)?),
        Head::Converted => {}
    }

    let tombstone = build(&ctx.main, &conv)?;
    let warnings = local_warnings(ctx, &head)?;
    let retired = format!(
        "retired {}: {REMOTE_REF} now points clones to {}",
        conv.key, conv.url
    );
    let push = push_commit(ctx, &tombstone, "tombstone", &|text| addresses.hide(text));
    let pushed = matches!(push, Ok(PushResult::Ok(_) | PushResult::UpToDate(_)));

    // Git's exit code says nothing about the address the clones read: it may
    // push to another one. A failed push may also have landed before the
    // connection was lost. So only the head says what happened.
    let reread = read_head(ctx, addresses).and_then(|head| {
        head.map(|head| Ok((classify(&ctx.main, &head, &conv)?, head)))
            .transpose()
    });
    let Ok(reread) = reread else {
        if pushed {
            bail!(PUSHED_UNREAD);
        }
        bail!("push failed, and {REMOTE_REF} could not be read again; run: yman retire");
    };
    match reread {
        None if pushed => Err(anyhow!(PUSHED_UNREAD)),
        None => Err(anyhow!(NO_REF)),
        Some((Head::Retired, head)) => {
            let line = if head == tombstone {
                retired
            } else {
                already(&conv)
            };
            report(addresses, line, &warnings);
            Ok(())
        }
        Some((Head::Other, head)) => {
            let landed = pushed || ctx.main.is_ancestor(&tombstone, &head)?;
            let pushed = landed.then_some(tombstone.as_str());
            Err(other_head(&ctx.main, &head, &conv, pushed)?)
        }
        Some((Head::Converted, _)) => match push {
            Err(err) => Err(err),
            _ if pushed && addresses.differ() => Err(anyhow!(PUSHED_ELSEWHERE)),
            _ if pushed => Err(anyhow!(PUSHED_BACK)),
            _ if addresses.differ() => Err(anyhow!(PUSHES_ELSEWHERE)),
            _ => Err(anyhow!(
                "{REMOTE_REF} moved during the push; run: yman retire"
            )),
        },
    }
}

fn check(target: &Target, answer: Conversion) -> Result<Converted> {
    let bad = || unexpected(&target.url);
    let head = answer.converted_head;
    if answer.project != target.project
        || head.len() != 40
        || !head.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(bad());
    }
    let (url, key) = answer.moved_to.rsplit_once('#').ok_or_else(bad)?;
    if key != target.project || super::check_url("moved_to", url).is_err() {
        return Err(bad());
    }
    Ok(Converted {
        head: head.to_ascii_lowercase(),
        url: url.to_string(),
        key: key.to_string(),
        moved_to: answer.moved_to,
    })
}

/// The commit at `refs/tasks/main` of origin, fetched so that it can be read,
/// or `None` when origin has no such ref.
fn read_head(ctx: &Context, addresses: &Addresses) -> Result<Option<String>> {
    let git = ctx.main.without_hooks();
    let listed = remote(&git, addresses, &["ls-remote", "origin", REMOTE_REF])?;
    // The pattern also matches the tail of longer names.
    let Some(head) = listed.lines().find_map(|line| {
        let (sha, name) = line.split_once('\t')?;
        (name == REMOTE_REF).then(|| sha.to_string())
    }) else {
        return Ok(None);
    };
    // An empty `--refmap=` keeps git from moving `refs/yman/remote` through
    // the configured refspec.
    remote(
        &git,
        addresses,
        &[
            "fetch",
            "--no-write-fetch-head",
            "--no-tags",
            "--refmap=",
            "origin",
            REMOTE_REF,
        ],
    )?;
    let commit = format!("{head}^{{commit}}");
    if !git.run(&["cat-file", "-e", &commit])?.ok() {
        bail!("{REMOTE_REF} moved while it was read; run: yman retire");
    }
    Ok(Some(head))
}

/// A git call that talks to origin: its stdout. Git's complaint may repeat an
/// address with a password in it.
fn remote(git: &Git, addresses: &Addresses, args: &[&str]) -> Result<String> {
    let out = git.run(args)?;
    if !out.ok() {
        eprint!("{}", addresses.hide(&out.stderr));
        bail!("fetch failed");
    }
    Ok(out.stdout)
}

fn classify(git: &Git, head: &str, conv: &Converted) -> Result<Head> {
    if head == conv.head {
        return Ok(Head::Converted);
    }
    let line = git.out(&["rev-list", "--parents", "-n", "1", head])?;
    if !line.split_whitespace().skip(1).eq([conv.head.as_str()]) {
        return Ok(Head::Other);
    }
    let config = git.run(&["cat-file", "blob", &format!("{head}:config.toml")])?;
    Ok(if config.ok() && marks(&config.stdout, &conv.moved_to) {
        Head::Retired
    } else {
        Head::Other
    })
}

/// Is `config` the tombstone that names `moved_to`?
fn marks(config: &str, moved_to: &str) -> bool {
    config::tombstone(config).is_some_and(|t| format!("{}#{}", t.url, t.project) == moved_to)
}

/// `config` marked as moved: `version = 0` with `moved_to` directly below it,
/// above the first table; everything else byte for byte.
fn tombstone_text(config: &str, moved_to: &str) -> Result<String> {
    let value = toml::Value::String(moved_to.to_string()).to_string();
    let sets = |line: &str, key: &str| {
        line.trim_start()
            .strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    };
    let mut text = String::new();
    let (mut top, mut placed) = (true, false);
    for line in config.split_inclusive('\n') {
        top &= !line.trim_start().starts_with('[');
        if top && sets(line, "moved_to") {
            continue;
        }
        if top && !placed && sets(line, "version") {
            let eol = &line[line.trim_end_matches(['\r', '\n']).len()..];
            let between = if eol.is_empty() { "\n" } else { eol };
            text.push_str(&format!("version = 0{between}moved_to = {value}{eol}"));
            placed = true;
            continue;
        }
        text.push_str(line);
    }

    // The edit is by lines, so the result is checked as TOML.
    let others = |text: &str| {
        let mut table = text.parse::<toml::Table>().ok()?;
        table.remove("version");
        table.remove("moved_to");
        Some(table)
    };
    match (others(config), others(&text)) {
        (Some(before), Some(after)) if before == after && marks(&text, moved_to) => Ok(text),
        _ => bail!(UNMARKED),
    }
}

/// The tombstone commit: the converted commit with `config.toml` marked.
fn build(git: &Git, conv: &Converted) -> Result<String> {
    // Not `out`, which trims.
    let config = git
        .ok(&["cat-file", "blob", &format!("{}:config.toml", conv.head)])?
        .stdout;
    let text = tombstone_text(&config, &conv.moved_to)?;
    let blob = git
        .with_stdin(&["hash-object", "-w", "--stdin"], &text)?
        .stdout;
    let mut entries = String::new();
    for entry in git.ok(&["ls-tree", "-z", &conv.head])?.stdout.split('\0') {
        match entry.split_once('\t') {
            Some((meta, "config.toml")) => {
                let kind = meta.rsplit_once(' ').map_or(meta, |(kind, _)| kind);
                entries.push_str(&format!("{kind} {}\tconfig.toml\0", blob.trim()));
            }
            Some(_) => {
                entries.push_str(entry);
                entries.push('\0');
            }
            None => {}
        }
    }
    // `--missing`: a partial clone holds no blob of an entry it only copies.
    let tree = git
        .with_stdin(&["mktree", "-z", "--missing"], &entries)?
        .stdout;
    let message = format!("yman: moved to {} (project {})", conv.url, conv.key);
    let commit = git.commit_tree(tree.trim(), &conv.head, &message)?;
    // Also catches a name that is not UTF-8 and was read lossily.
    let changed = git.ok(&["diff-tree", "-r", "--name-only", "-z", &conv.head, &commit])?;
    if changed.stdout != "config.toml\0" {
        bail!(UNMARKED);
    }
    Ok(commit)
}

/// One line per commit of `range`, oldest first.
fn commit_lines(git: &Git, range: &[&str]) -> Result<Vec<String>> {
    let mut args = vec![
        "log",
        "--reverse",
        "-z",
        "--date=short",
        "--format=%h%x00%an%x00%ad%x00%s",
    ];
    args.extend_from_slice(range);
    args.push("--");
    let out = git.ok(&args)?.stdout;
    let fields: Vec<&str> = out.split('\0').collect();
    // The tail left after the last NUL has no four fields and is dropped.
    Ok(fields
        .as_chunks::<4>()
        .0
        .iter()
        .map(|f| {
            redact(&format!(
                "  {} {}, {}: {}",
                one_line(f[0]),
                one_line(f[1]),
                one_line(f[2]),
                one_line(f[3])
            ))
        })
        .collect())
}

/// The refusal of a head that is neither the converted commit nor its
/// tombstone. `pushed` is the tombstone of this run once it left the clone; it
/// is no change to enter by hand.
fn other_head(
    git: &Git,
    head: &str,
    conv: &Converted,
    pushed: Option<&str>,
) -> Result<anyhow::Error> {
    let mut detail = String::new();
    if git.is_ancestor(&conv.head, head)? {
        detail
            .push_str("\nthese commits are not on the server; enter their changes there by hand:");
        let mut range = vec![head, "--not", conv.head.as_str()];
        range.extend(pushed);
        for line in commit_lines(git, &range)? {
            detail.push('\n');
            detail.push_str(&line);
        }
    } else {
        detail.push_str(
            "\nthe converted commit is not in the history of refs/tasks/main; its changes may be missing on the server",
        );
    }
    let done = match pushed {
        Some(_) => "the tombstone was pushed",
        None => "nothing pushed",
    };
    Ok(anyhow!(
        "{REMOTE_REF} is at {head}, but the server converted {}; {done}{detail}",
        conv.head
    ))
}

/// What this clone holds and the server does not.
fn local_warnings(ctx: &Context, head: &str) -> Result<Vec<String>> {
    let mut warnings = Vec::new();
    if ctx.main.rev_parse(LOCAL)?.is_some() {
        let lines = commit_lines(&ctx.main, &[LOCAL, "--not", head])?;
        if !lines.is_empty() {
            warnings.push(
                "warning: commits of this clone that were never pushed; they are not on the server:"
                    .to_string(),
            );
            warnings.extend(lines);
        }
    }
    // Without its optional lock `status` leaves the index of `.yman` alone.
    if ctx.ydir_state() == YdirState::Worktree
        && !ctx
            .wt
            .out(&["--no-optional-locks", "status", "--porcelain"])?
            .is_empty()
    {
        warnings
            .push("warning: .yman has uncommitted changes; they are not on the server".to_string());
    }
    Ok(warnings)
}

fn already(conv: &Converted) -> String {
    format!(
        "{} is retired already: {REMOTE_REF} points clones to {}",
        conv.key, conv.url
    )
}

fn report(addresses: &Addresses, line: String, warnings: &[String]) {
    println!("{line}");
    for warning in warnings {
        eprintln!("{}", addresses.hide(warning));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOVED: &str = "https://t.example.test#LGT";

    fn marked(config: &str) -> String {
        tombstone_text(config, MOVED).unwrap()
    }

    #[test]
    fn retire_hides_the_user_part_of_a_known_address() {
        for password in ["sec/ret", "se'cret", "sec ret"] {
            let addresses = Addresses {
                fetch: vec![format!("http://user:{password}@host/x")],
                push: vec![format!("ssh://git:{password}@other/y")],
            };
            let text = format!(
                "fatal: unable to access 'http://user:{password}@host/x/'\n\
                 git:{password}@other: Permission denied\n"
            );
            assert_eq!(
                addresses.hide(&text),
                "fatal: unable to access 'http://host/x/'\nother: Permission denied\n"
            );
        }
    }

    #[test]
    fn retire_keeps_an_at_sign_that_ends_no_user_part() {
        let addresses = Addresses {
            fetch: vec!["file:///srv/a@b/x.git".to_string()],
            push: vec!["https://@host/x".to_string()],
        };
        let text = "fatal: '/srv/a@b/x.git' does not appear to be a git repository\n";
        assert_eq!(addresses.hide(text), text);
    }

    #[test]
    fn retire_marks_the_default_config() {
        let config = "version = 2\n\n[ids]\nscheme = \"seq\"\nrandom_len = 4\n\n\
                      [slug]\nmax_bytes = 200\n";
        assert_eq!(
            marked(config),
            config.replace(
                "version = 2\n",
                "version = 0\nmoved_to = \"https://t.example.test#LGT\"\n"
            )
        );
    }

    #[test]
    fn retire_keeps_crlf_comments_and_table_keys() {
        let config = "# moved_to = \"a comment\"\r\nmoved_to = \"https://old.example.test#X\"\r\n\
                      version = 2 # schema\r\nextra = 1\r\n\r\n[mirror]\r\n# keep\r\n\
                      version = 7\r\nmoved_to = \"not ours\"\r\n";
        let want = "# moved_to = \"a comment\"\r\nversion = 0\r\n\
                    moved_to = \"https://t.example.test#LGT\"\r\nextra = 1\r\n\r\n[mirror]\r\n\
                    # keep\r\nversion = 7\r\nmoved_to = \"not ours\"\r\n";
        assert_eq!(marked(config), want);
    }

    #[test]
    fn retire_marks_a_version_line_without_a_line_ending() {
        assert_eq!(
            marked("version = 2"),
            "version = 0\nmoved_to = \"https://t.example.test#LGT\""
        );
    }

    #[test]
    fn retire_refuses_a_config_it_cannot_mark() {
        for config in [
            "[ids]\nscheme = \"seq\"\n",
            "[ids]\nversion = 2\n",
            "\"version\" = 2\n",
            "note = \"\"\"\nversion = 2\n\"\"\"\nversion = 2\n",
            "not toml",
        ] {
            let err = tombstone_text(config, MOVED).unwrap_err().to_string();
            assert_eq!(err, UNMARKED, "{config}");
        }
    }
}
