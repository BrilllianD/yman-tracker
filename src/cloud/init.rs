//! `yman init` in cloud mode: check the token and the project, then print a
//! short summary (cloud §6.5).
//!
//! Plain `init` creates nothing, on the server or in git or on disk: it makes
//! the same three reads as `status` and prints five lines. The git-only flags
//! are accepted and ignored.
//!
//! `init --cloud <URL> --project <KEY>` runs the local checks first (URL,
//! `.yman`, an existing `.yman.toml`), then the same three reads, and only then
//! creates `.yman.toml` with `create_new`. An identical file is left alone and
//! prints no note.

use crate::cli::InitArgs;
use crate::cloud::status::{self, Snapshot};
use crate::cloud::wire::Project;
use crate::cloud::{FILE, Target, check_url, invalid_toml, string_key, walk};
use anyhow::{Result, anyhow, bail};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn run(target: &Target, a: InitArgs) -> Result<()> {
    // Accepted and ignored, docs/commands.md §4; `main` answers `--cloud`.
    let InitArgs {
        id_scheme: _,
        author: _,
        remote: _,
        offline: _,
        hooks: _,
        refresh: _,
        autosync: _,
        cloud: _,
        project: _,
    } = a;
    let s = status::snapshot(target)?;
    print!("{}", summary(&target.url, &s));
    Ok(())
}

/// What the local checks decided about `.yman.toml`: create it, or leave an
/// identical file in place.
#[derive(Debug, PartialEq, Eq)]
enum Prepared {
    Write(PathBuf),
    Same,
}

/// `init --cloud <URL> --project <KEY>`: every local check, then the three
/// server reads, then the write, then the summary and the note. Nothing is
/// sent or written before the checks pass.
pub fn run_cloud(url: &str, project: &str) -> Result<()> {
    let start =
        std::env::current_dir().map_err(|e| anyhow!("cannot read the current directory: {e}"))?;
    let prepared = prepare(&start, url, project)?;
    let s = status::snapshot(&Target {
        url: url.to_string(),
        project: project.to_string(),
        leftover: false,
    })?;
    if let Prepared::Write(path) = &prepared {
        write_new(path, url, project)?;
    }
    print!("{}", summary(url, &s));
    if let Prepared::Write(path) = &prepared {
        eprintln!(
            "note: wrote {}; commit it so every clone uses cloud mode",
            path.display()
        );
    }
    Ok(())
}

/// The local checks, in order: URL, the git-mode tracker, an existing
/// `.yman.toml`. Environment variables are not consulted: `--cloud` names
/// the target.
fn prepare(start: &Path, url: &str, project: &str) -> Result<Prepared> {
    check_url("--cloud", url)?;
    let walked = walk(start);
    if walked.yman_seen {
        bail!(".yman holds a git-mode tracker; it is converted on the server, not by init --cloud");
    }
    let Some(file) = walked.file else {
        return Ok(Prepared::Write(root(start).join(FILE)));
    };
    let display = file.display().to_string();
    let text = std::fs::read_to_string(&file).map_err(|e| anyhow!("cannot read {display}: {e}"))?;
    let table: toml::Table = toml::from_str(&text).map_err(|e| invalid_toml(&display, &e))?;
    let backend = string_key(&table, &file, "backend")?;
    let file_url = string_key(&table, &file, "url")?;
    let file_project = string_key(&table, &file, "project")?;
    let same = backend.as_deref() == Some("cloud")
        && file_url.as_deref() == Some(url)
        && file_project.as_deref() == Some(project);
    if same {
        return Ok(Prepared::Same);
    }
    bail!(
        "{display} already exists and selects another backend, url or project; edit or remove it first"
    )
}

/// The first of `start` and its ancestors that holds a `.git`, so a linked
/// work tree writes into its own root; none: `start`.
fn root(start: &Path) -> PathBuf {
    let mut dir = Some(start);
    while let Some(d) = dir {
        if std::fs::symlink_metadata(d.join(".git")).is_ok() {
            return d.to_path_buf();
        }
        dir = d.parent();
    }
    start.to_path_buf()
}

/// Create `path` and write the three lines; `create_new` never replaces a file
/// that appeared after the checks, and a failed write removes the new file.
fn write_new(path: &Path, url: &str, project: &str) -> Result<()> {
    let text = file_text(url, project);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| anyhow!("cannot write {}: {e}", path.display()))?;
    if let Err(e) = file.write_all(text.as_bytes()) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(anyhow!("cannot write {}: {e}", path.display()));
    }
    Ok(())
}

/// The file's three lines. A TOML string value quotes and escapes the flags.
fn file_text(url: &str, project: &str) -> String {
    format!(
        "backend = \"cloud\"\nurl = {}\nproject = {}\n",
        toml::Value::String(url.to_string()),
        toml::Value::String(project.to_string())
    )
}

/// Tasks in open statuses: the sum of `counts` over `statuses.list` entries
/// whose category is neither `done` nor `canceled`. A count for an unlisted
/// status is not counted.
fn open_count(project: &Project, counts: &BTreeMap<String, i64>) -> i64 {
    project
        .statuses
        .list
        .iter()
        .filter(|s| s.category != "done" && s.category != "canceled")
        .map(|s| counts.get(&s.name).copied().unwrap_or(0))
        .sum()
}

/// The five lines of the cloud §6.5 summary: two leading spaces, labels
/// padded to 10 columns.
fn summary(url: &str, s: &Snapshot) -> String {
    format!(
        concat!(
            "initialized cloud tracker\n",
            "  server:   {}  ({})\n",
            "  project:  {}  {}\n",
            "  actor:    {}\n",
            "  tasks:    {} open\n"
        ),
        url,
        s.meta.server_version,
        s.project.key,
        s.project.name,
        s.me.actor.handle,
        open_count(&s.project, &s.counts)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::wire::{Actor, Me, Meta, StatusName, Statuses};
    use std::fs;
    use tempfile::TempDir;

    fn statuses(pairs: &[(&str, &str)]) -> Statuses {
        Statuses {
            list: pairs
                .iter()
                .map(|(name, category)| StatusName {
                    name: name.to_string(),
                    category: category.to_string(),
                })
                .collect(),
        }
    }

    fn counts(pairs: &[(&str, i64)]) -> BTreeMap<String, i64> {
        pairs
            .iter()
            .map(|(name, n)| (name.to_string(), *n))
            .collect()
    }

    fn project(list: &[(&str, &str)]) -> Project {
        Project {
            key: "LGT".to_string(),
            name: "Logistic".to_string(),
            statuses: statuses(list),
            task_counts: None,
        }
    }

    fn snapshot(project: Project, counts: BTreeMap<String, i64>) -> Snapshot {
        Snapshot {
            meta: Meta {
                server_version: "0.4.0".to_string(),
                max_upload_bytes: None,
            },
            me: Me {
                actor: Actor {
                    handle: "claude".to_string(),
                    kind: "agent".to_string(),
                    aliases: Vec::new(),
                },
                token: None,
            },
            project,
            counts,
        }
    }

    #[test]
    fn open_count_sums_the_open_categories() {
        let p = project(&[
            ("todo", "open"),
            ("doing", "started"),
            ("blocked", "blocked"),
            ("done", "done"),
            ("cancelled", "canceled"),
        ]);
        let c = counts(&[
            ("todo", 31),
            ("doing", 2),
            ("blocked", 1),
            ("done", 420),
            ("cancelled", 12),
        ]);
        assert_eq!(open_count(&p, &c), 34);
    }

    #[test]
    fn open_count_goes_by_category_not_by_name() {
        let p = project(&[("closed", "done"), ("todo", "open")]);
        let c = counts(&[("closed", 5), ("todo", 3)]);
        assert_eq!(open_count(&p, &c), 3);
    }

    #[test]
    fn open_count_ignores_an_unlisted_status() {
        let p = project(&[("todo", "open")]);
        let c = counts(&[("todo", 2), ("review", 9)]);
        assert_eq!(open_count(&p, &c), 2);
    }

    #[test]
    fn summary_is_the_five_lines() {
        let p = project(&[
            ("todo", "open"),
            ("doing", "started"),
            ("blocked", "blocked"),
            ("done", "done"),
            ("cancelled", "canceled"),
        ]);
        let c = counts(&[
            ("todo", 31),
            ("doing", 2),
            ("blocked", 1),
            ("done", 420),
            ("cancelled", 12),
        ]);
        assert_eq!(
            summary("https://tracker.example.com", &snapshot(p, c)),
            concat!(
                "initialized cloud tracker\n",
                "  server:   https://tracker.example.com  (0.4.0)\n",
                "  project:  LGT  Logistic\n",
                "  actor:    claude\n",
                "  tasks:    34 open\n"
            )
        );
    }

    const URL: &str = "https://t.example.com";
    const KEY: &str = "LGT";

    fn prepare_err(start: &Path, url: &str, project: &str) -> String {
        format!("{:#}", prepare(start, url, project).unwrap_err())
    }

    fn invalid_cloud(url: &str) -> String {
        format!(
            "invalid --cloud: url \"{url}\" is not https://<host>[:<port>] (http is allowed only for localhost and 127.0.0.1)"
        )
    }

    const YMAN: &str =
        ".yman holds a git-mode tracker; it is converted on the server, not by init --cloud";

    #[test]
    fn prepare_refuses_a_bad_url_first() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".git")).unwrap();
        fs::create_dir(tmp.path().join(".yman")).unwrap();

        assert_eq!(
            prepare_err(tmp.path(), "http://example.test", KEY),
            invalid_cloud("http://example.test")
        );
    }

    #[test]
    fn prepare_refuses_yman() {
        for as_file in [false, true] {
            let tmp = TempDir::new().unwrap();
            fs::create_dir(tmp.path().join(".git")).unwrap();
            if as_file {
                fs::write(tmp.path().join(".yman"), "").unwrap();
            } else {
                fs::create_dir(tmp.path().join(".yman")).unwrap();
            }

            assert_eq!(prepare_err(tmp.path(), URL, KEY), YMAN);
        }
    }

    #[test]
    fn prepare_refuses_yman_of_the_main_checkout() {
        let tmp = TempDir::new().unwrap();
        let main = tmp.path().join("main");
        let gitdir = main.join(".git/worktrees/w");
        fs::create_dir_all(&gitdir).unwrap();
        fs::write(gitdir.join("commondir"), "../..\n").unwrap();
        fs::create_dir_all(main.join(".yman")).unwrap();
        let linked = tmp.path().join("wt");
        fs::create_dir(&linked).unwrap();
        fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", gitdir.display()),
        )
        .unwrap();

        assert_eq!(prepare_err(&linked, URL, KEY), YMAN);
    }

    #[test]
    fn prepare_checks_yman_before_the_file() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".git")).unwrap();
        fs::create_dir(tmp.path().join(".yman")).unwrap();
        fs::write(tmp.path().join(FILE), file_text(URL, KEY)).unwrap();

        assert_eq!(prepare_err(tmp.path(), URL, KEY), YMAN);
    }

    #[test]
    fn prepare_refuses_a_different_file() {
        for text in [
            format!("backend = \"cloud\"\nurl = \"{URL}\"\nproject = \"OTHER\"\n"),
            format!(
                "backend = \"cloud\"\nurl = \"https://other.example.com\"\nproject = \"{KEY}\"\n"
            ),
            format!("backend = \"git\"\nurl = \"{URL}\"\nproject = \"{KEY}\"\n"),
        ] {
            let tmp = TempDir::new().unwrap();
            fs::create_dir(tmp.path().join(".git")).unwrap();
            let path = tmp.path().join(FILE);
            fs::write(&path, &text).unwrap();

            assert_eq!(
                prepare_err(tmp.path(), URL, KEY),
                format!(
                    "{} already exists and selects another backend, url or project; edit or remove it first",
                    path.display()
                )
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
    }

    #[test]
    fn prepare_accepts_the_same_file() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".git")).unwrap();
        let text = format!("{}color = \"blue\"\n", file_text(URL, KEY));
        fs::write(tmp.path().join(FILE), &text).unwrap();

        assert_eq!(prepare(tmp.path(), URL, KEY).unwrap(), Prepared::Same);
        assert_eq!(fs::read_to_string(tmp.path().join(FILE)).unwrap(), text);
    }

    #[test]
    fn prepare_writes_at_the_root() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("root");
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        let start = root.join("a/b");
        fs::create_dir_all(&start).unwrap();

        assert_eq!(
            prepare(&start, URL, KEY).unwrap(),
            Prepared::Write(root.join(FILE))
        );

        let plain = TempDir::new().unwrap();
        let start = plain.path().join("a/b");
        fs::create_dir_all(&start).unwrap();
        assert_eq!(
            prepare(&start, URL, KEY).unwrap(),
            Prepared::Write(start.join(FILE))
        );
    }

    #[test]
    fn write_new_round_trips() {
        for key in [KEY, "A\"B\\C"] {
            let tmp = TempDir::new().unwrap();
            let path = tmp.path().join(FILE);
            write_new(&path, URL, key).unwrap();

            let target = crate::cloud::resolve(tmp.path(), &|_| None)
                .unwrap()
                .target
                .unwrap();
            assert_eq!(target.url, URL);
            assert_eq!(target.project, key);
            if key == KEY {
                assert_eq!(
                    fs::read_to_string(&path).unwrap(),
                    "backend = \"cloud\"\nurl = \"https://t.example.com\"\nproject = \"LGT\"\n"
                );
            }
        }
    }

    #[test]
    fn write_new_never_overwrites() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(FILE);
        fs::write(&path, "keep\n").unwrap();

        let err = format!("{:#}", write_new(&path, URL, KEY).unwrap_err());
        assert!(
            err.starts_with(&format!("cannot write {}: ", path.display())),
            "{err}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "keep\n");
    }
}
