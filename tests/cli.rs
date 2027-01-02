mod common;

use common::{Fx, move_once, skip, stderr, stdout};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[test]
fn init_creates_worktree_and_config() {
    let fx = Fx::new();
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("initialized .yman"), "{text}");
    assert!(text.contains("scheme:   seq"), "{text}");
    assert!(text.contains("tasks:    0"), "{text}");

    // The worktree is a linked one, not a nested repo.
    assert!(fx.a.join(".yman/.git").is_file());
    assert!(fx.a.join(".yman/config.toml").is_file());
    let attrs = fx.read(&fx.a.join(".yman/.gitattributes"));
    assert!(attrs.lines().any(|l| l == "**/d.md merge=union"), "{attrs}");
    assert!(
        attrs.lines().any(|l| l == "**/m.yml merge=ymanmeta"),
        "{attrs}"
    );
    assert!(
        attrs.lines().any(|l| l == "**/decisions.md merge=union"),
        "{attrs}"
    );

    // The attribute is history; the driver that implements it is per-clone.
    let driver = fx.git(&fx.a, &["config", "--get", "merge.ymanmeta.driver"]);
    assert!(driver.contains("merge-driver %O %A %B"), "{driver}");
    assert!(driver.starts_with('\''), "single-quoted for sh: {driver}");

    // HEAD points at the ref, and the ref is not a branch.
    assert_eq!(
        fx.git(&fx.a.join(".yman"), &["symbolic-ref", "HEAD"]),
        "refs/yman/local"
    );
    let branches = fx.git(&fx.a, &["branch", "-a"]);
    assert!(!branches.contains("yman"), "{branches}");
    let refs = fx.git(&fx.a, &["show-ref"]);
    assert!(refs.contains("refs/yman/local"), "{refs}");

    // The main worktree is untouched and does not see .yman.
    assert_eq!(fx.git(&fx.a, &["status", "--porcelain"]), "");
    let exclude = fx.read(&fx.a.join(".git/info/exclude"));
    assert!(exclude.lines().any(|l| l.trim() == ".yman/"), "{exclude}");

    // The fetch refspec is in place; remote.origin.push is not.
    let fetch = fx.git(&fx.a, &["config", "--get-all", "remote.origin.fetch"]);
    assert!(
        fetch
            .lines()
            .any(|l| l == "+refs/tasks/main:refs/yman/remote"),
        "{fetch}"
    );
    let (ok, _, _) = fx.git_try(&fx.a, &["config", "--get", "remote.origin.push"]);
    assert!(!ok, "remote.origin.push must stay unset");

    // A fresh init publishes the tasks ref and no branch.
    let remote_refs = fx.git(&fx.remote, &["for-each-ref", "--format=%(refname)"]);
    let mut names: Vec<&str> = remote_refs.lines().collect();
    names.sort();
    assert_eq!(names, ["refs/heads/main", "refs/tasks/main"]);
}

#[test]
fn init_idempotent() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let head1 = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);

    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("already initialized .yman"));
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), head1);

    // The refspec is added once, not once per run.
    let fetch = fx.git(&fx.a, &["config", "--get-all", "remote.origin.fetch"]);
    assert_eq!(
        fetch
            .lines()
            .filter(|l| *l == "+refs/tasks/main:refs/yman/remote")
            .count(),
        1,
        "{fetch}"
    );
    let exclude = fx.read(&fx.a.join(".git/info/exclude"));
    assert_eq!(exclude.lines().filter(|l| l.trim() == ".yman/").count(), 1);

    // A different --id-scheme is refused, loudly but harmlessly.
    let out = fx
        .yman(&fx.a)
        .args(["init", "--id-scheme", "random"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        stderr(&out).contains("--id-scheme ignored"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn init_requires_a_repo() {
    let fx = Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let out = fx.yman(&plain).arg("init").output().unwrap();
    assert!(!out.status.success());
    assert!(
        stderr(&out)
            .starts_with("error: not inside a git repository\n  fatal: not a git repository"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn discovery_failure_keeps_gits_reason() {
    let fx = Fx::new();
    let out = fx.yman(&fx.remote).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert_eq!(
        stderr(&out),
        "error: not inside a git repository\n  fatal: this operation must be run in a work tree\n"
    );

    let out = fx
        .yman(&fx.a)
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
        .arg("ls")
        .output()
        .unwrap();
    if !stderr(&out).contains("dubious ownership") {
        skip("git ignores GIT_TEST_ASSUME_DIFFERENT_OWNER");
        return;
    }
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).starts_with(
            "error: not inside a git repository\n  fatal: detected dubious ownership in repository at"
        ),
        "{}",
        stderr(&out)
    );
}

#[test]
fn add_ls_show() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    let out = fx
        .yman(&fx.a)
        .args([
            "add",
            "Fix login",
            "-p",
            "2",
            "-t",
            "auth",
            "-t",
            "bug",
            "-m",
            "body text",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).starts_with("added 1  2.1.fix-login"),
        "{}",
        stdout(&out)
    );
    assert!(fx.a.join(".yman/2.1.fix-login/t.md").is_file());
    assert_eq!(
        fx.read(&fx.a.join(".yman/2.1.fix-login/t.md")),
        "# Fix login\n\nbody text\n"
    );

    // Second task takes the next sequential id and the default priority.
    fx.yman(&fx.a)
        .args(["add", "Write docs"])
        .assert()
        .success();
    assert!(fx.a.join(".yman/5.2.write-docs").is_dir());

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    let text = stdout(&out);
    assert!(text.contains("2  1  todo  Fix login   auth,bug"), "{text}");
    assert!(text.contains("5  2  todo  Write docs"), "{text}");
    // No header when stdout is not a tty.
    assert!(!text.contains("STATUS"), "{text}");

    let out = fx.yman(&fx.a).args(["ls", "-t", "auth"]).output().unwrap();
    let text = stdout(&out);
    assert!(text.contains("Fix login"), "{text}");
    assert!(!text.contains("Write docs"), "{text}");

    let out = fx.yman(&fx.a).args(["show", "1"]).output().unwrap();
    let text = stdout(&out);
    assert!(text.starts_with("1  Fix login\n"), "{text}");
    assert!(
        text.contains("priority: 2   status: todo   type: feature   assignee: -   tags: auth, bug"),
        "{text}"
    );
    assert!(text.contains("folder:   2.1.fix-login"), "{text}");
    assert!(text.contains("\nbody text\n"), "{text}");
    assert!(!text.contains("attachments:"), "{text}");
    assert!(!text.contains("discussion:"), "{text}");

    // path prints exactly one absolute line.
    let out = fx.yman(&fx.a).args(["path", "1"]).output().unwrap();
    assert_eq!(
        stdout(&out).trim_end(),
        fx.a.join(".yman/2.1.fix-login").to_string_lossy()
    );

    // Unknown ids and statuses fail with the documented wording.
    let out = fx.yman(&fx.a).args(["show", "99"]).output().unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(stderr(&out).trim(), "error: task 99 not found");

    let out = fx
        .yman(&fx.a)
        .args(["add", "X", "-s", "nope"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: unknown status \"nope\"; allowed: todo, doing, done, cancelled"
    );

    // Every task commit lands on refs/yman/local and nowhere else.
    let log = fx.git(&fx.a.join(".yman"), &["log", "--oneline"]);
    assert!(log.contains("task(1): add \"Fix login\""), "{log}");
    assert_eq!(fx.git(&fx.a, &["status", "--porcelain"]), "");
    let branches = fx.git(&fx.a, &["branch", "-a"]);
    assert!(!branches.contains("yman"), "{branches}");
}

#[test]
fn ls_json_and_unicode_slug() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Первая задача", "-p", "1", "-t", "demo"])
        .assert()
        .success();
    assert!(fx.a.join(".yman/1.1.первая-задача").is_dir());

    let out = fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap();
    let text = stdout(&out);
    assert!(text.starts_with('['), "{text}");
    assert!(text.contains("\"id\":\"1\""), "{text}");
    assert!(text.contains("\"priority\":1"), "{text}");
    assert!(text.contains("\"title\":\"Первая задача\""), "{text}");
    assert!(text.contains("\"tags\":[\"demo\"]"), "{text}");
    assert!(text.contains("\"assignee\":null"), "{text}");
    assert!(text.contains("\"attachments\":0"), "{text}");
    assert!(text.contains("\"dir\":\"1.1.первая-задача\""), "{text}");
}

/// `yman ls | head -1`: the reader goes away before yman has written
/// everything. That has to end quietly, the way git and coreutils do, not
/// with a `println!` panic on stderr.
#[test]
fn ls_into_a_closed_pipe_exits_quietly() {
    use std::process::{Command, Stdio};

    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    for title in ["One", "Two", "Three"] {
        fx.yman(&fx.a).args(["add", title]).assert().success();
    }

    // Another test thread that forks between our spawn and its own exec
    // briefly holds a copy of this pipe's read end. A write in that window
    // succeeds and yman exits 0, so one run cannot demand SIGPIPE. Every run
    // must be quiet; at least one of several must die of SIGPIPE.
    for args in [&["ls"][..], &["ls", "--json"][..]] {
        let mut sigpipes = 0;
        for _ in 0..5 {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_yman"));
            fx.sandbox(&mut cmd)
                .current_dir(&fx.a)
                .args(args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut child = cmd.spawn().unwrap();
            // Close the read end before yman can write anything, so every
            // write it attempts hits a pipe with no reader.
            drop(child.stdout.take());
            let out = child.wait_with_output().unwrap();
            assert_eq!(stderr(&out), "", "{args:?}");
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                match out.status.signal() {
                    Some(13) => sigpipes += 1,
                    None if out.status.success() => {}
                    _ => panic!("{args:?}: {:?}", out.status),
                }
            }
            #[cfg(not(unix))]
            {
                sigpipes += 1;
            }
        }
        assert!(sigpipes > 0, "{args:?}: no run died of SIGPIPE");
    }
}

#[test]
fn init_existing_remote() {
    let fx = Fx::new();
    fx.yman(&fx.a)
        .args(["init", "--id-scheme", "seq"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("tasks:    1"), "{}", stdout(&out));
    assert_eq!(fx.title(&fx.b, "1"), "Fix login");
    assert_eq!(
        fx.git(&fx.b, &["rev-parse", "refs/yman/local"]),
        fx.git(&fx.b, &["rev-parse", "refs/yman/remote"])
    );

    // B's next task continues A's numbering.
    fx.yman(&fx.b)
        .args(["add", "Write docs"])
        .assert()
        .success();
    assert!(fx.has_task(&fx.b, "2"));
}

#[test]
fn commands_refuse_before_init() {
    let fx = Fx::new();
    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: .yman is not initialized; run: yman init"
    );
}

// ---------------------------------------------------------------- mutations

#[test]
fn set_priority_renames_folder() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    assert!(fx.a.join(".yman/5.1.fix-login").is_dir());

    let out = fx.yman(&fx.a).args(["prio", "1", "0"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim_end(), "1: priority 5 -> 0");
    assert!(fx.a.join(".yman/0.1.fix-login").is_dir());
    assert!(!fx.a.join(".yman/5.1.fix-login").exists());

    let subject = fx.git(&fx.a.join(".yman"), &["log", "--oneline", "-1"]);
    assert!(subject.contains("set priority=5->0"), "{subject}");

    // The rename is recorded as a rename, and `log <id>` still sees the add.
    let log = stdout(&fx.yman(&fx.a).args(["log", "1"]).output().unwrap());
    assert!(log.contains("task(1): add \"Fix login\""), "{log}");
    assert!(log.contains("set priority=5->0"), "{log}");

    // Working tree of the main repo is still untouched.
    assert_eq!(fx.git(&fx.a, &["status", "--porcelain"]), "");
}

#[test]
fn set_title_renames_folder() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let out = fx
        .yman(&fx.a)
        .args([
            "set",
            "1",
            "--title",
            "Fix logout",
            "--status",
            "doing",
            "--tag",
            "auth",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("1: status todo -> doing"), "{text}");
    assert!(text.contains("1: title Fix login -> Fix logout"), "{text}");
    assert!(text.contains("1: tags +auth"), "{text}");

    assert!(fx.a.join(".yman/5.1.fix-logout").is_dir());
    assert_eq!(fx.title(&fx.a, "1"), "Fix logout");
    assert_eq!(fx.status(&fx.a, "1"), "doing");

    let subject = fx.git(&fx.a.join(".yman"), &["log", "--oneline", "-1"]);
    assert!(subject.contains("status=todo->doing"), "{subject}");
    assert!(subject.contains("title"), "{subject}");
    assert!(subject.contains("tags=+auth"), "{subject}");
}

#[test]
fn start_done_and_ls_hiding() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    fx.yman(&fx.a).args(["add", "Two"]).assert().success();

    fx.yman(&fx.a).args(["start", "1"]).assert().success();
    assert_eq!(fx.status(&fx.a, "1"), "doing");
    fx.yman(&fx.a).args(["done", "2"]).assert().success();
    assert_eq!(fx.status(&fx.a, "2"), "done");

    // Done tasks are hidden by default, shown with -a or an explicit -s.
    let text = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());
    assert!(text.contains("One"), "{text}");
    assert!(!text.contains("Two"), "{text}");
    let text = stdout(&fx.yman(&fx.a).args(["ls", "-a"]).output().unwrap());
    assert!(text.contains("Two"), "{text}");
    let text = stdout(&fx.yman(&fx.a).args(["ls", "-s", "done"]).output().unwrap());
    assert!(text.contains("Two"), "{text}");
    assert!(!text.contains("One"), "{text}");

    // A no-op set says so and commits nothing.
    let before = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--status", "doing"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(stdout(&out).trim_end(), "no changes");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), before);

    // `set` with no flags at all is a usage error.
    let out = fx.yman(&fx.a).args(["set", "1"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn attach_detach() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src = fx.tmp.path().join("screenshot.png");
    fx.write(&src, "not really a png");

    let out = fx
        .yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("attached screenshot.png"),
        "{}",
        stdout(&out)
    );
    assert!(fx.a.join(".yman/5.1.fix-login/f/screenshot.png").is_file());

    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(shown.contains("attachments:"), "{shown}");
    assert!(shown.contains("screenshot.png   (added "), "{shown}");
    assert!(shown.contains("by Test A)"), "{shown}");

    // A second attach under the same name needs --force.
    let out = fx
        .yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(stderr(&out).contains("already exists"), "{}", stderr(&out));
    fx.yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap(), "--force"])
        .assert()
        .success();

    // ls counts attachments in the F column.
    let text = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(text.contains("\"attachments\":1"), "{text}");

    let out = fx
        .yman(&fx.a)
        .args(["detach", "1", "screenshot.png"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!fx.a.join(".yman/5.1.fix-login/f/screenshot.png").exists());
    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(!shown.contains("attachments:"), "{shown}");

    let out = fx
        .yman(&fx.a)
        .args(["detach", "1", "nope.png"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: no attachment \"nope.png\" on task 1"
    );
}

/// `--force` is about the attachment, not the file: a listed entry whose
/// file is gone still needs it, and a different-case name replaces the old
/// entry and file instead of adding a second pair.
#[test]
fn attach_force_matches_entries_and_case() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src = fx.tmp.path().join("a.png");
    fx.write(&src, "one");
    let attach = |extra: &[&str]| {
        fx.yman(&fx.a)
            .args(["attach", "1", src.to_str().unwrap()])
            .args(extra)
            .output()
            .unwrap()
    };
    let fdir = fx.a.join(".yman/5.1.fix-login/f");
    assert!(attach(&[]).status.success());

    // The entry stays, the file is gone: still taken.
    std::fs::remove_file(fdir.join("a.png")).unwrap();
    let out = attach(&[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("attachment \"a.png\" already exists on task 1; use --force"),
        "{}",
        stderr(&out)
    );
    assert!(attach(&["--force"]).status.success());

    // Same name, other case: refused without --force, replaced with it.
    let out = attach(&["--name", "A.PNG"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let out = attach(&["--name", "A.PNG", "--force"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let files: Vec<String> = std::fs::read_dir(&fdir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files, ["A.PNG"]);
    let json = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(json.contains("\"attachments\":1"), "{json}");
    let tracked = fx.git(&fx.a.join(".yman"), &["ls-files", "5.1.fix-login/f"]);
    assert_eq!(tracked, "5.1.fix-login/f/A.PNG");
}

/// A case-only `--force` rename must reach the index: on a case-insensitive
/// checkout `git add` would keep the old spelling, so the old path is removed
/// from the index first. The `rm` in the spawn log pins that mechanism.
#[cfg(unix)]
#[test]
fn attach_force_case_change_reaches_the_index() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.git(&fx.a, &["config", "core.ignorecase", "true"]);
    let src = fx.tmp.path().join("a.png");
    fx.write(&src, "one");
    let src = src.to_str().unwrap();
    fx.yman(&fx.a).args(["attach", "1", src]).assert().success();
    let log = fx.git_spawn_log(&fx.a, &["attach", "1", src, "--name", "A.png", "--force"]);
    assert!(log.iter().any(|s| s == "rm"), "{log:?}");
    let tracked = fx.git(&fx.a.join(".yman"), &["ls-files", "5.1.fix-login/f"]);
    assert_eq!(tracked, "5.1.fix-login/f/A.png");
    assert_eq!(fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]), "");
}

/// Two clones attaching one name in two cases conflict: the merge driver keys
/// attachments the way `attach` does, so it cannot merge them into two entries.
#[test]
fn two_clones_attaching_one_name_in_two_cases_conflict() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v1_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });
    let upper = fx.a.join("A.png");
    fx.write(&upper, "one");
    fx.yman(&fx.a)
        .args(["attach", "1", upper.to_str().unwrap()])
        .assert()
        .success();
    let lower = fx.b.join("a.png");
    fx.write(&lower, "two");
    fx.yman(&fx.b)
        .args(["attach", "1", lower.to_str().unwrap()])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("note: unmerged files:\n  5.1.fix-login/m.yml\n"),
        "{}",
        stderr(&out)
    );
}

/// A hand edit can set an attachment `name` that is not a plain file name.
/// `detach` refuses it rather than `git rm` a path outside `f/`, and `show`
/// reports it missing instead of looking outside `f/`.
#[test]
fn detach_refuses_an_attachment_name_that_escapes_f() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src = fx.tmp.path().join("a.png");
    fx.write(&src, "one");
    fx.yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .assert()
        .success();
    let dir = fx.task_dir(&fx.a, "1");
    let meta = dir.join("m.yml");
    let text = std::fs::read_to_string(&meta).unwrap();
    assert!(text.contains("name: a.png"), "{text}");
    fx.write(&meta, &text.replace("name: a.png", "name: ../t.md"));

    let out = fx
        .yman(&fx.a)
        .args(["detach", "1", "../t.md"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        stderr(&out)
            .contains("task 1 has an attachment named \"../t.md\", which is not a plain file name"),
        "{}",
        stderr(&out)
    );
    assert!(dir.join("t.md").exists());
    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(
        shown.contains("../t.md") && shown.contains("(missing)"),
        "{shown}"
    );
}

/// `detach` compares names ignoring case, as `attach` does, and removes the
/// file under the spelling it was stored with, not the one typed.
#[test]
fn detach_matches_names_ignoring_case() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src = fx.tmp.path().join("a.png");
    fx.write(&src, "one");
    fx.yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .assert()
        .success();

    let out = fx
        .yman(&fx.a)
        .args(["detach", "1", "A.png"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "detached a.png\n");
    assert!(!fx.a.join(".yman/5.1.fix-login/f/a.png").exists());
    let json = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(json.contains("\"attachments\":0"), "{json}");
    let tracked = fx.git(&fx.a.join(".yman"), &["ls-files", "5.1.fix-login/f"]);
    assert_eq!(tracked, "");
    let log = fx.git(&fx.a.join(".yman"), &["log", "-1", "--format=%s"]);
    assert_eq!(log, "task(1): detach a.png");
    assert_eq!(fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]), "");
}

/// `cat` writes the file under `f/` exactly as stored, adding no newline and
/// doing no decoding. The name matches as in `detach`, ignoring case, and cat
/// is a reader, so the history stays as it was.
#[test]
fn cat_prints_an_attachment() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src = fx.tmp.path().join("notes.txt");
    fx.write(&src, "line one\nline two");
    fx.yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .assert()
        .success();

    for name in ["notes.txt", "NOTES.TXT"] {
        let out = fx.yman(&fx.a).args(["cat", "1", name]).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(out.stdout, b"line one\nline two", "{name}");
    }

    assert_eq!(fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]), "");
    let log = fx.git(&fx.a, &["-C", ".yman", "log", "-1", "--format=%s"]);
    assert_eq!(log, "task(1): attach notes.txt");
}

/// Both halves of a lookup that finds nothing: the task first (exit 4), then
/// the name on a task that exists (exit 1). Neither writes to stdout.
#[test]
fn cat_refuses_unknown_task_and_name() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src = fx.tmp.path().join("a.png");
    fx.write(&src, "one");
    fx.yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .assert()
        .success();

    let out = fx.yman(&fx.a).args(["cat", "9", "a.png"]).output().unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(
        stderr(&out).contains("task 9 not found"),
        "{}",
        stderr(&out)
    );
    assert!(out.stdout.is_empty());

    let out = fx.yman(&fx.a).args(["cat", "1", "b.png"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("no attachment \"b.png\" on task 1"),
        "{}",
        stderr(&out)
    );
    assert!(out.stdout.is_empty());
}

/// The `m.yml` entry outlives the file when someone deletes it outside yman.
/// `cat` says so under the stored spelling and exits 1.
#[test]
fn cat_reports_an_entry_without_a_file() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src = fx.tmp.path().join("a.png");
    fx.write(&src, "one");
    fx.yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .assert()
        .success();

    std::fs::remove_file(fx.a.join(".yman/5.1.fix-login/f/a.png")).unwrap();

    let out = fx.yman(&fx.a).args(["cat", "1", "A.PNG"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("attachment \"a.png\" on task 1 has no file"),
        "{}",
        stderr(&out)
    );
    assert!(out.stdout.is_empty());
}

/// A hand-edited name that is not a plain file name is refused before
/// anything is read, so `cat 1 ../t.md` cannot print `t.md`.
#[test]
fn cat_refuses_an_attachment_name_that_escapes_f() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src = fx.tmp.path().join("a.png");
    fx.write(&src, "one");
    fx.yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .assert()
        .success();
    let dir = fx.task_dir(&fx.a, "1");
    let meta = dir.join("m.yml");
    let text = std::fs::read_to_string(&meta).unwrap();
    assert!(text.contains("name: a.png"), "{text}");
    fx.write(&meta, &text.replace("name: a.png", "name: ../t.md"));

    let out = fx
        .yman(&fx.a)
        .args(["cat", "1", "../t.md"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out)
            .contains("task 1 has an attachment named \"../t.md\", which is not a plain file name"),
        "{}",
        stderr(&out)
    );
    assert!(out.stdout.is_empty());
}

/// The bytes a text path would damage: invalid UTF-8, NULs, a CRLF and no
/// trailing newline. `cat` must hand them back unchanged, and the case-folded
/// name has to find the entry.
#[test]
fn cat_returns_attached_bytes_unchanged() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    const BYTES: &[u8] = b"\xff\xfe\x00bin\r\nline\x80\xc3(\x00end";
    let src = fx.tmp.path().join("Photo.BIN");
    std::fs::write(&src, BYTES).unwrap();
    fx.yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .assert()
        .success();

    // An attach fault would already show here, before cat is involved.
    let stored = std::fs::read(fx.a.join(".yman/5.1.fix-login/f/Photo.BIN")).unwrap();
    assert_eq!(
        stored, BYTES,
        "stored file under f/ differs from the source"
    );

    let out = fx
        .yman(&fx.a)
        .args(["cat", "1", "photo.bin"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        out.stdout.as_slice(),
        BYTES,
        "stdout {:?}, expected {:?}",
        out.stdout,
        BYTES
    );
    assert_eq!(out.stdout.len(), BYTES.len());
}

/// Names a Windows checkout cannot hold are refused before anything is copied.
#[test]
fn attach_refuses_unportable_names() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src = fx.tmp.path().join("a.png");
    fx.write(&src, "one");
    for (name, why) in [
        ("a:b", "contains ':'"),
        ("what?", "contains '?'"),
        ("a|b", "contains '|'"),
        ("trail.", "ends with '.'"),
        ("trail ", "ends with a space"),
        ("tab\there", "contains a control character"),
        ("a\u{202e}b.txt", "contains a control character"),
        ("a\u{200b}b", "contains a control character"),
        ("", "it is empty"),
        ("nul.txt", "it is a reserved device name"),
        ("CON", "it is a reserved device name"),
        ("Lpt9.log", "it is a reserved device name"),
    ] {
        let out = fx
            .yman(&fx.a)
            .args(["attach", "1", src.to_str().unwrap(), "--name", name])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{name:?}");
        let shown = name.escape_debug().to_string();
        assert_eq!(
            stderr(&out).trim_end(),
            format!("error: attachment name \"{shown}\" is not portable: {why}")
        );
    }
    assert!(!fx.a.join(".yman/5.1.fix-login/f").exists());
}

/// `attach` checks every source before copying any, so a failure on a later
/// file leaves neither an untracked copy of an earlier one nor a commit.
#[test]
fn attach_validates_every_source_before_copying() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let ydir = fx.a.join(".yman");
    let head = fx.git(&ydir, &["rev-parse", "HEAD"]);
    let a = fx.tmp.path().join("a/x.png");
    let b = fx.tmp.path().join("b/x.png");
    fx.write(&a, "first");
    fx.write(&b, "second");
    let missing = fx.tmp.path().join("missing.png");

    let untouched = |out: &std::process::Output| {
        assert_eq!(out.status.code(), Some(1), "{}", stderr(out));
        assert_eq!(stdout(out), "", "nothing was attached");
        assert!(!fx.task_dir(&fx.a, "1").join("f").exists());
        assert_eq!(fx.git(&ydir, &["status", "--porcelain"]), "");
        assert_eq!(fx.git(&ydir, &["rev-parse", "HEAD"]), head);
    };

    // Two sources with the same file name: --force does not make it one.
    for force in [false, true] {
        let mut args = vec!["attach", "1", a.to_str().unwrap(), b.to_str().unwrap()];
        if force {
            args.push("--force");
        }
        let out = fx.yman(&fx.a).args(&args).output().unwrap();
        untouched(&out);
        assert_eq!(
            stderr(&out).trim(),
            "error: attachment \"x.png\" given more than once"
        );
    }

    // A missing second file.
    let out = fx
        .yman(&fx.a)
        .args([
            "attach",
            "1",
            a.to_str().unwrap(),
            missing.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    untouched(&out);
    assert!(
        stderr(&out).starts_with(&format!("error: cannot attach {}: ", missing.display())),
        "{}",
        stderr(&out)
    );
}

/// The entry in `m.yml` outlives its file when someone deletes it outside
/// yman. `show` says so rather than rendering the entry as if the file were
/// still there; `ls` keeps counting it, because it stats nothing under `f/`.
#[test]
fn show_marks_a_missing_attachment() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let shot = fx.tmp.path().join("screenshot.png");
    fx.write(&shot, "not really a png");
    let notes = fx.tmp.path().join("notes.txt");
    fx.write(&notes, "still here");
    for src in [&shot, &notes] {
        fx.yman(&fx.a)
            .args(["attach", "1", src.to_str().unwrap()])
            .assert()
            .success();
    }

    std::fs::remove_file(fx.a.join(".yman/5.1.fix-login/f/screenshot.png")).unwrap();

    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    let line = shown
        .lines()
        .find(|l| l.contains("screenshot.png"))
        .unwrap_or_else(|| panic!("{shown}"));
    assert!(line.starts_with("  screenshot.png   (added "), "{shown}");
    assert!(line.ends_with(" by Test A) (missing)"), "{shown}");
    // The file that is still there reads exactly as before.
    let kept = shown
        .lines()
        .find(|l| l.contains("notes.txt"))
        .unwrap_or_else(|| panic!("{shown}"));
    assert!(kept.starts_with("  notes.txt   (added "), "{shown}");
    assert!(kept.ends_with(" by Test A)"), "{shown}");

    let json = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "--json"])
            .output()
            .unwrap(),
    );
    assert!(
        json.contains("\"name\":\"screenshot.png\"") && json.contains("\"missing\":true"),
        "{json}"
    );
    assert!(json.contains("\"missing\":false"), "{json}");

    // `ls` counts the entry, not the file.
    let listed = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(listed.contains("\"attachments\":2"), "{listed}");

    // And the entry can still be detached.
    let out = fx
        .yman(&fx.a)
        .args(["detach", "1", "screenshot.png"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(!shown.contains("screenshot.png"), "{shown}");
    assert!(!shown.contains("(missing)"), "{shown}");
}

/// `init` writes `*.swp`, `*~`, `.#*` and `*.orig` to `.yman/.gitignore`, and a
/// plain `git add <dir>` skips an ignored path in silence. Attaching a merge
/// leftover therefore recorded the entry in `m.yml`, never committed the file,
/// and left every other clone with a dangling attachment after `sync`.
#[test]
fn attach_stages_a_gitignored_file() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    // One of each shape `init` ignores: a merge leftover and an editor backup.
    let orig = fx.tmp.path().join("notes.orig");
    fx.write(&orig, "the other side of the merge");
    let backup = fx.tmp.path().join("draft~");
    fx.write(&backup, "an editor left this");

    fx.yman(&fx.a)
        .args([
            "attach",
            "1",
            orig.to_str().unwrap(),
            backup.to_str().unwrap(),
        ])
        .assert()
        .success();

    let tracked = fx.git(&fx.a, &["-C", ".yman", "ls-files"]);
    assert!(
        tracked.contains("5.1.fix-login/f/notes.orig"),
        "attachment was not committed: {tracked}"
    );
    assert!(
        tracked.contains("5.1.fix-login/f/draft~"),
        "attachment was not committed: {tracked}"
    );
    // Nothing left behind: the copy is committed, not sitting untracked.
    assert_eq!(fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]), "");

    // The point of all this: the other clone actually receives the bytes.
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    assert_eq!(
        fx.read(&fx.b.join(".yman/5.1.fix-login/f/notes.orig")),
        "the other side of the merge"
    );
    let tracked = fx.git(&fx.b, &["-C", ".yman", "ls-files"]);
    assert!(
        tracked.contains("5.1.fix-login/f/notes.orig"),
        "attachment did not reach the second clone: {tracked}"
    );

    // And detach still removes what force-add put in.
    fx.yman(&fx.a)
        .args(["detach", "1", "notes.orig"])
        .assert()
        .success();
    assert!(
        !fx.git(&fx.a, &["-C", ".yman", "ls-files"])
            .contains("notes.orig"),
        "detached file is still tracked"
    );
    assert_eq!(fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]), "");
}

#[test]
fn comment_appends() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "first note"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "second note"])
        .assert()
        .success();

    let d = fx.read(&fx.a.join(".yman/5.1.fix-login/d.md"));
    assert_eq!(d.matches("— Test A").count(), 2, "{d}");
    assert!(d.contains("first note"), "{d}");
    assert!(d.contains("second note"), "{d}");
    // Entries are appended, never rewritten.
    assert!(d.find("first note").unwrap() < d.find("second note").unwrap());

    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(shown.contains("discussion:"), "{shown}");
    assert!(shown.contains("    first note"), "{shown}");

    let text = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(text.contains("\"comments\":2"), "{text}");

    let out = fx
        .yman(&fx.a)
        .args(["comment", "1", "-m", "   "])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(stderr(&out).trim(), "error: empty comment");
}

/// A comment may quote a markdown heading, including one shaped exactly like
/// `d.md`'s own entry header. It stays one comment.
#[test]
fn a_heading_inside_a_comment_is_still_one_comment() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    fx.yman(&fx.a)
        .args([
            "comment",
            "1",
            "-m",
            "repro:\n## Steps\n## 2020-01-01T00:00:00Z — Mallory\ndone",
        ])
        .assert()
        .success();

    let text = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(text.contains("\"comments\":1"), "{text}");

    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(shown.contains("    ## Steps"), "{shown}");
    assert!(
        shown.contains("    ## 2020-01-01T00:00:00Z — Mallory"),
        "{shown}"
    );
    assert_eq!(shown.matches("— Test A").count(), 1, "{shown}");

    // On disk the quoted headers are indented, so nothing reads them as one.
    let d = fx.read(&fx.a.join(".yman/5.1.fix-login/d.md"));
    assert!(d.contains("\n ## Steps\n"), "{d}");
}

#[test]
fn rm_requires_force_without_a_tty() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let out = fx.yman(&fx.a).args(["rm", "1"]).output().unwrap();
    assert!(!out.status.success());
    assert_eq!(stderr(&out).trim(), "error: refusing to remove without -f");
    assert_eq!(stdout(&out), "", "no prompt or anything else on stdout");

    let out = fx.yman(&fx.a).args(["rm", "1", "-f"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim_end(), "removed 1");
    assert!(!fx.a.join(".yman/5.1.fix-login").exists());
    let subject = fx.git(&fx.a.join(".yman"), &["log", "--oneline", "-1"]);
    assert!(
        subject.contains("task(1): remove \"Fix login\""),
        "{subject}"
    );

    // The id is never handed out again.
    fx.yman(&fx.a).args(["add", "Another"]).assert().success();
    assert!(fx.has_task(&fx.a, "2"));
    assert!(!fx.has_task(&fx.a, "1"));
}

#[test]
fn log_follows_renames() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .args(["add", "Other task"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["prio", "1", "2"]).assert().success();
    fx.yman(&fx.a)
        .args(["set", "1", "--title", "Fix logout"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "note"])
        .assert()
        .success();

    let log = stdout(&fx.yman(&fx.a).args(["log", "1"]).output().unwrap());
    assert!(log.contains("task(1): add \"Fix login\""), "{log}");
    assert!(log.contains("task(1): set priority=5->2"), "{log}");
    assert!(log.contains("task(1): set title"), "{log}");
    assert!(log.contains("task(1): comment"), "{log}");
    assert!(!log.contains("Other task"), "{log}");
    let pos = |needle: &str| log.find(needle).expect(needle);
    assert!(
        pos("task(1): comment") < pos("task(1): set title")
            && pos("task(1): set title") < pos("task(1): set priority=5->2")
            && pos("task(1): set priority=5->2") < pos("task(1): add \"Fix login\""),
        "not newest first:\n{log}"
    );
    assert_eq!(log.lines().count(), 4, "{log}");

    // The unfiltered log shows everything, newest first.
    let log = stdout(&fx.yman(&fx.a).args(["log", "-n", "2"]).output().unwrap());
    assert_eq!(log.lines().count(), 2, "{log}");
}

/// A sync renumber is the one rename that changes the id, so `log` follows it
/// by its subject: the moved task keeps its history from before the move, and
/// the task that kept the id shows none of it.
#[test]
fn log_follows_a_renumber() {
    let fx = Fx::new();
    fx.shared_titles(&["Shared"]);

    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    fx.yman(&fx.a).args(["done", "2"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b)
        .args(["set", "2", "--title", "B two, retitled"])
        .assert()
        .success();
    fx.yman(&fx.b).args(["done", "2"]).assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(
        stdout(&out).contains("renumbered 2 -> 3"),
        "{}",
        stdout(&out)
    );
    fx.yman(&fx.b)
        .args(["comment", "3", "-m", "after"])
        .assert()
        .success();

    let log = stdout(&fx.yman(&fx.b).args(["log", "3"]).output().unwrap());
    let subjects: Vec<&str> = log.lines().map(|l| l.split_once(' ').unwrap().1).collect();
    assert_eq!(
        subjects,
        [
            "task(3): comment",
            "yman: renumber 2->3 (sync collision)",
            "task(2): set status=todo->done",
            "task(2): set title",
            "task(2): add \"B two\"",
        ],
        "{log}"
    );
    // `-n` counts across the renumber.
    let log = stdout(
        &fx.yman(&fx.b)
            .args(["log", "3", "-n", "3"])
            .output()
            .unwrap(),
    );
    assert_eq!(log.lines().count(), 3, "{log}");

    let log = stdout(&fx.yman(&fx.b).args(["log", "2"]).output().unwrap());
    let subjects: Vec<&str> = log.lines().map(|l| l.split_once(' ').unwrap().1).collect();
    assert_eq!(
        subjects,
        ["task(2): set status=todo->done", "task(2): add \"A two\""],
        "{log}"
    );
}

#[test]
fn detach_removes_only_the_named_file_when_its_name_is_a_glob() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src_a = fx.tmp.path().join("one.txt");
    let src_b = fx.tmp.path().join("two.txt");
    fx.write(&src_a, "one\n");
    fx.write(&src_b, "two\n");
    fx.yman(&fx.a)
        .args(["attach", "1", src_a.to_str().unwrap(), "--name", "a.png"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["attach", "1", src_b.to_str().unwrap(), "--name", "[ab].png"])
        .assert()
        .success();
    let out = fx
        .yman(&fx.a)
        .args(["detach", "1", "[ab].png"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        fx.git(&fx.a.join(".yman"), &["ls-files", "5.1.fix-login/f"]),
        "5.1.fix-login/f/a.png"
    );
}

// --------------------------------------------------------------------- sync

#[cfg(unix)]
#[test]
fn a_merge_that_fails_without_conflicts_exits_1_and_leaves_no_merge() {
    let fx = Fx::new();
    fx.shared_titles(&["One"]);
    fx.yman(&fx.a).args(["add", "Two"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["comment", "1", "-m", "from b"])
        .assert()
        .success();

    let out = fx
        .yman_shimmed(
            &fx.b,
            r#"[ "$sub" = merge ] && case " $* " in
  *" --no-commit "*) echo "fatal: shim refuses the merge" >&2; exit 1;; esac"#,
        )
        .arg("sync")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("fatal: shim refuses the merge"),
        "{}",
        stderr(&out)
    );
    assert!(
        stderr(&out).ends_with("error: merge failed\n"),
        "{}",
        stderr(&out)
    );
    let merging = fx.git_try(
        &fx.b.join(".yman"),
        &["rev-parse", "-q", "--verify", "MERGE_HEAD"],
    );
    assert!(!merging.0, "MERGE_HEAD survived");
    fx.yman(&fx.b).arg("status").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let out = fx.yman(&fx.b).arg("ls").output().unwrap();
    assert!(stdout(&out).contains("Two"), "{}", stdout(&out));
}

#[test]
fn round_trip() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-p", "2"])
        .assert()
        .success();

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("synced  pulled 0, pushed 1"), "{text}");

    // The remote grew exactly one extra ref, and it is not a branch.
    let remote_refs = fx.git(&fx.remote, &["for-each-ref", "--format=%(refname)"]);
    let mut names: Vec<&str> = remote_refs.lines().collect();
    names.sort();
    assert_eq!(names, ["refs/heads/main", "refs/tasks/main"]);

    // B picks the task up through a plain init.
    fx.yman(&fx.b).arg("init").assert().success();
    assert_eq!(fx.title(&fx.b, "1"), "Fix login");

    // Nothing about any of this is visible to ordinary git use in A.
    let branches = fx.git(&fx.a, &["branch", "-a"]);
    assert!(!branches.contains("yman"), "{branches}");
    let refs = fx.git(&fx.a, &["show-ref"]);
    assert!(refs.contains("refs/yman/local"), "{refs}");
    assert!(refs.contains("refs/yman/remote"), "{refs}");
    assert_eq!(fx.git(&fx.a, &["status", "--porcelain"]), "");
    assert!(fx.a.join(".yman/.git").is_file());

    // B's change comes back to A.
    fx.yman(&fx.b)
        .args(["add", "Write docs"])
        .assert()
        .success();
    fx.yman(&fx.b).arg("sync").assert().success();
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    let text = stdout(&out);
    assert!(text.contains("pulled 1"), "{text}");
    assert_eq!(fx.title(&fx.a, "2"), "Write docs");
    assert_eq!(
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"]),
        fx.git(&fx.a, &["rev-parse", "refs/yman/remote"])
    );
}

#[test]
fn seq_collision_renumber() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);

    // Both add offline; both mint id 2.
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("renumbered 2 -> 3"), "{text}");
    assert!(text.contains("renumbered 1"), "{text}");

    // B keeps its task under the new id; A's task 2 arrives intact.
    assert_eq!(fx.title(&fx.b, "3"), "B two");
    assert_eq!(fx.title(&fx.b, "2"), "A two");

    // A ends up with all three.
    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(fx.title(&fx.a, "1"), "A one");
    assert_eq!(fx.title(&fx.a, "2"), "A two");
    assert_eq!(fx.title(&fx.a, "3"), "B two");
}

/// The `git mv` a renumber makes is a rename to `git log`, not an add. The
/// id it lands on must still count as assigned once the task is removed.
#[test]
fn a_renumbered_id_is_not_reused_after_rm() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);

    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(
        stdout(&out).contains("renumbered 2 -> 3"),
        "{}",
        stdout(&out)
    );

    fx.yman(&fx.b).args(["rm", "3", "-f"]).assert().success();
    let out = fx.yman(&fx.b).args(["add", "B three"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).starts_with("added 4 "), "{}", stdout(&out));
}

/// An id added and removed on one side of a sync merge must not be handed out
/// again after the merge: the scan follows the whole history, not one parent.
#[test]
fn an_id_removed_on_a_merged_side_is_not_reused() {
    let fx = Fx::new();
    fx.shared_titles(&["One"]);

    // B mints id 2 and removes it offline; A changes task 1 and syncs.
    fx.yman(&fx.b).args(["add", "Two"]).assert().success();
    fx.yman(&fx.b).args(["rm", "2", "-f"]).assert().success();
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "x"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();

    let parents = fx.git(
        &fx.b,
        &["rev-list", "--parents", "-n", "1", "refs/yman/local"],
    );
    assert_eq!(
        parents.split_whitespace().count(),
        3,
        "not a merge commit: {parents}"
    );

    for clone in [&fx.b, &fx.a] {
        fx.yman(clone).arg("sync").assert().success();
        let out = fx.yman(clone).args(["add", "Next"]).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(stdout(&out).starts_with("added 3 "), "{}", stdout(&out));
    }
}

/// A colliding task that was closed offline is renumbered inside its status
/// directory, not lifted back to the top of `.yman`.
#[test]
fn collision_renumber_keeps_a_closed_task_in_its_status_folder() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v2_config(&fx.a);
        fx.yman(&fx.a).args(["add", "A one"]).assert().success();
    });

    // Both add offline and mint id 2; B closes its copy before syncing.
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).args(["done", "2"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("renumbered 2 -> 3"),
        "{}",
        stdout(&out)
    );

    assert_eq!(fx.task_rel(&fx.b, "3"), "done/5.3.b-two");
    assert_eq!(fx.status(&fx.b, "3"), "done");
    assert!(!fx.b.join(".yman/5.3.b-two").exists());
    assert_eq!(fx.task_rel(&fx.b, "2"), "5.2.a-two");
    assert_eq!(fx.git(&fx.b.join(".yman"), &["status", "--porcelain"]), "");

    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(fx.task_rel(&fx.a, "3"), "done/5.3.b-two");
}

#[test]
fn collision_renumber_rewrites_related() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);

    // Both mint id 2 offline; B also has a task 3 pointing at its own 2.
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).args(["add", "B three"]).assert().success();
    fx.yman(&fx.b)
        .args(["set", "3", "--relate", "2"])
        .assert()
        .success();
    fx.yman(&fx.b)
        .args(["set", "2", "--relate", "3"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("renumbered 2 -> 4"),
        "{}",
        stdout(&out)
    );
    let err = stderr(&out);
    assert!(err.contains("rewrote 1 reference(s)"), "{err}");
    assert!(!err.contains("manually"), "{err}");

    // The reference followed the move; the moved task keeps its own.
    assert_eq!(fx.title(&fx.b, "4"), "B two");
    let three = stdout(&fx.yman(&fx.b).args(["show", "3"]).output().unwrap());
    assert!(three.contains("related:  4"), "{three}");
    let four = stdout(&fx.yman(&fx.b).args(["show", "4"]).output().unwrap());
    assert!(four.contains("related:  3"), "{four}");

    // Nothing was left uncommitted by the rewrite.
    assert_eq!(fx.git(&fx.b, &["-C", ".yman", "status", "--porcelain"]), "");
}

#[test]
fn author_collision_renumber() {
    let fx = Fx::new();
    fx.yman(&fx.a)
        .args(["init", "--id-scheme", "author", "--author", "iv"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "A one"]).assert().success();
    assert!(fx.has_task(&fx.a, "iv-1"));
    fx.yman(&fx.a).arg("sync").assert().success();

    // B adopts the scheme from config.toml but uses its own prefix.
    fx.yman(&fx.b)
        .args(["init", "--author", "iv"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    assert!(fx.has_task(&fx.a, "iv-2"));
    assert!(fx.has_task(&fx.b, "iv-2"));

    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("renumbered iv-2 -> iv-3"), "{text}");
    assert_eq!(fx.title(&fx.b, "iv-3"), "B two");
    assert_eq!(fx.title(&fx.b, "iv-2"), "A two");
}

/// What every mutating command prints while a sync merge is unresolved.
const MERGE_PENDING: &str = "error: sync merge in progress; resolve conflicts then run: yman sync --continue  (or: yman sync --abort)\n";

#[test]
fn conflict_and_continue() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v1_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });

    // Same task, different status on each side.
    fx.yman(&fx.a)
        .args(["set", "1", "--status", "doing"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["set", "1", "--status", "done"])
        .assert()
        .success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.contains("note: unmerged files:\n  5.1.fix-login/m.yml\n"),
        "{err}"
    );
    assert!(err.contains("yman sync --continue"), "{err}");
    // Every stderr line yman wrote is prefixed or continues one.
    for line in err
        .lines()
        .filter(|l| !l.starts_with("Auto-merging") && !l.starts_with("CONFLICT"))
    {
        assert!(
            ["error: ", "warning: ", "note: ", "  "]
                .iter()
                .any(|p| line.starts_with(p))
                || line.starts_with("Automatic merge failed"),
            "unprefixed stderr line {line:?} in\n{err}"
        );
    }

    // Any mutating command is refused until the merge is settled.
    let out = fx.yman(&fx.b).args(["add", "Nope"]).output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(stderr(&out), MERGE_PENDING);

    // --continue refuses while markers are still there.
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(stderr(&out).contains("still unmerged"), "{}", stderr(&out));

    // Resolve by hand, the way the docs describe.
    let mpath = fx.b.join(".yman/5.1.fix-login/m.yml");
    let conflicted = fx.read(&mpath);
    assert!(conflicted.contains("<<<<<<<"), "{conflicted}");
    let resolved: String = conflicted
        .lines()
        .filter(|l| {
            !l.starts_with("<<<<<<<") && !l.starts_with("=======") && !l.starts_with(">>>>>>>")
        })
        .filter(|l| !l.starts_with("status: doing"))
        .map(|l| format!("{l}\n"))
        .collect();
    fx.write(&mpath, &resolved);

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.status(&fx.b, "1"), "done");

    // A sees the resolution.
    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(fx.status(&fx.a, "1"), "done");
}

/// A commit made while a push is in flight must not be recorded as
/// published: `refs/yman/remote` mirrors what origin got, not a later
/// re-read of `refs/yman/local`.
#[cfg(unix)]
#[test]
fn a_commit_during_push_stays_unpublished() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let ydir = fx.a.join(".yman");
    let wrapper = fx.script(
        "receive-pack-then-commit",
        &format!(
            "git receive-pack \"$@\"; rc=$?\n\
             ( unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
             GIT_COMMON_DIR GIT_QUARANTINE_PATH GIT_ALTERNATE_OBJECT_DIRECTORIES\n\
             git -C '{}' -c core.hooksPath=/dev/null commit -q --allow-empty \
             --no-verify -m between ) </dev/null >/dev/null 2>&1\n\
             exit $rc\n",
            ydir.display()
        ),
    );
    fx.git(
        &fx.a,
        &[
            "config",
            "remote.origin.receivepack",
            wrapper.to_str().unwrap(),
        ],
    );
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));

    let on_origin = fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"]);
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/remote"]), on_origin);
    assert_eq!(
        fx.git(
            &fx.a,
            &["rev-list", "--count", "refs/yman/remote..refs/yman/local"]
        ),
        "1"
    );
    let status = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(status.contains("ahead 1"), "{status}");

    fx.git(&fx.a, &["config", "--unset", "remote.origin.receivepack"]);
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("pushed 1,"), "{}", stdout(&out));
}

/// A renumber that fails part-way is rolled back to the snapshot commit, not
/// left half-applied for the next sync to snapshot.
#[cfg(unix)]
#[test]
fn a_failed_renumber_restores_yman() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).args(["add", "B three"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    fx.yman(&fx.a).args(["add", "A three"]).assert().success();
    let local = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);

    // 2 renumbers first; writing 3's m.yml then fails.
    let meta = fx.task_dir(&fx.a, "3").join("m.yml");
    std::fs::set_permissions(&meta, std::fs::Permissions::from_mode(0o444)).unwrap();
    if std::fs::OpenOptions::new().write(true).open(&meta).is_ok() {
        skip("running as root, read-only files are writable");
        return;
    }
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("renumber aborted; .yman restored"),
        "{}",
        stderr(&out)
    );
    assert!(!stdout(&out).contains("renumbered"), "{}", stdout(&out));
    let ydir = fx.a.join(".yman");
    assert_eq!(fx.git(&ydir, &["status", "--porcelain"]), "");
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), local);
    assert_eq!(fx.task_rel(&fx.a, "2"), "5.2.a-two");
    assert_eq!(fx.task_rel(&fx.a, "3"), "5.3.a-three");
    assert_eq!(fx.task_dirs(&fx.a).len(), 3);

    // The reset recreated 3's m.yml writable, so a rerun goes through.
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("renumbered 2 -> 4"), "{text}");
    assert!(text.contains("renumbered 3 -> 5"), "{text}");
}

/// `sync` keeps its fetches out of the user's `FETCH_HEAD`.
#[test]
fn sync_leaves_fetch_head_alone() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let head = fx.a.join(".git/FETCH_HEAD");
    fx.write(&head, "sentinel\n");
    fx.yman(&fx.b).arg("init").assert().success();
    fx.write(&fx.b.join(".git/FETCH_HEAD"), "sentinel\n");
    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(fx.read(&head), "sentinel\n");
    assert_eq!(fx.read(&fx.b.join(".git/FETCH_HEAD")), "sentinel\n");
}

/// `init` fetches the way `sync` does: a `refs/yman/remote` that origin has
/// since deleted is dropped, not adopted as the new tracker.
#[test]
fn init_drops_a_remote_ref_origin_deleted() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);

    fx.git(&fx.remote, &["update-ref", "-d", "refs/tasks/main"]);
    std::fs::remove_dir_all(fx.b.join(".yman")).unwrap();
    fx.git(&fx.b, &["worktree", "prune"]);
    fx.git(&fx.b, &["update-ref", "-d", "refs/yman/local"]);
    assert!(
        fx.git_try(&fx.b, &["rev-parse", "--verify", "-q", "refs/yman/remote"])
            .0
    );

    let out = fx.yman(&fx.b).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out)
            .contains("warning: refs/tasks/main disappeared from origin; will recreate it\n"),
        "{}",
        stderr(&out)
    );
    assert!(fx.task_dirs(&fx.b).is_empty());
    assert_eq!(
        fx.git(&fx.remote, &["rev-list", "--count", "refs/tasks/main"]),
        "2"
    );
}

/// A committed symlink loop under a task folder must not send the marker
/// scan of `sync --continue` round in circles; the summary counts what the
/// merge pulled.
#[cfg(unix)]
#[test]
fn continue_ignores_symlinks_and_counts_pulled() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v1_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });

    let f = fx.task_dir(&fx.a, "1").join("f");
    std::fs::create_dir_all(&f).unwrap();
    std::os::unix::fs::symlink("..", f.join("loop")).unwrap();
    fx.yman(&fx.a)
        .args(["set", "1", "--status", "doing"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["set", "1", "--status", "done"])
        .assert()
        .success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));

    let mpath = fx.b.join(".yman/5.1.fix-login/m.yml");
    let resolved: String = fx
        .read(&mpath)
        .lines()
        .filter(|l| {
            !l.starts_with("<<<<<<<") && !l.starts_with("=======") && !l.starts_with(">>>>>>>")
        })
        .filter(|l| !l.starts_with("status: doing"))
        .map(|l| format!("{l}\n"))
        .collect();
    fx.write(&mpath, &resolved);
    let ydir = fx.b.join(".yman");
    let pulled = fx.git(&ydir, &["rev-list", "--count", "HEAD..MERGE_HEAD"]);
    assert_ne!(pulled, "0");

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains(&format!("pulled {pulled}, pushed 2,")),
        "{}",
        stdout(&out)
    );
}

/// `rm` on one clone and a first comment on the other merge cleanly into a
/// folder holding only `d.md`. Whichever side removed the task, sync drops
/// the remnant with a note instead of leaving a folder nothing can load.
#[test]
fn a_removed_task_does_not_leave_its_new_files_behind() {
    for remover_first in [true, false] {
        let fx = Fx::new();
        fx.shared_titles(&["Fix login"]);

        let rm = |fx: &Fx| {
            fx.yman(&fx.b).args(["rm", "-f", "1"]).assert().success();
        };
        // A d.md with no m.yml change: `comment` touching `updated` inside
        // the same second writes exactly this.
        let comment = |fx: &Fx| {
            fx.write(
                &fx.task_dir(&fx.a, "1").join("d.md"),
                "## 2026-10-05T10:00:00Z — Test A\n\nhi\n\n",
            );
        };
        let (first, second) = if remover_first {
            rm(&fx);
            fx.yman(&fx.b).arg("sync").assert().success();
            comment(&fx);
            (&fx.b, &fx.a)
        } else {
            comment(&fx);
            fx.yman(&fx.a).arg("sync").assert().success();
            rm(&fx);
            (&fx.a, &fx.b)
        };
        let out = fx.yman(second).arg("sync").output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(
            stderr(&out).contains(
                "note: dropped 5.1.fix-login: task 1 was removed on one side; \
                 1 file(s) added on the other are gone"
            ),
            "{}",
            stderr(&out)
        );
        assert!(
            fx.task_dirs(second).is_empty(),
            "{:?}",
            fx.task_dirs(second)
        );
        let ls = fx.yman(second).arg("ls").output().unwrap();
        assert!(!stdout(&ls).contains("broken"), "{}", stdout(&ls));
        let ydir = second.join(".yman");
        assert_eq!(fx.git(&ydir, &["status", "--porcelain"]), "");

        // And the other clone converges on the same empty tree.
        fx.yman(first).arg("sync").assert().success();
        assert!(fx.task_dirs(first).is_empty());
    }
}

/// Under `--continue` the drop runs on a tree the user has touched. A
/// modify/delete conflict on `d.md` that the user settled by keeping the file
/// must not be undone by the drop: the command stops with exit 3 and the
/// kept file is still there.
#[test]
fn continue_does_not_drop_a_d_md_the_user_kept() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "first"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    fx.yman(&fx.b).args(["rm", "-f", "1"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();

    // d.md edited by hand on A: m.yml stays put, so only d.md conflicts.
    let ydir = fx.a.join(".yman");
    let d = "5.1.fix-login/d.md";
    fx.write(
        &ydir.join(d),
        "## 2026-10-05T10:00:00Z — Test A\n\nkeep me\n\n",
    );
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    fx.yman(&fx.a).args(["git", "add", d]).assert().success();

    let out = fx
        .yman(&fx.a)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(
            "error: 5.1.fix-login holds file(s) that are in no commit or that you staged \
             by hand; delete 5.1.fix-login to let the removal of task 1 win, then: \
             yman sync --continue  (or: yman sync --abort)"
        ),
        "{}",
        stderr(&out)
    );
    assert!(fx.read(&ydir.join(d)).contains("keep me"));
}

/// Sets up a stopped merge: task 1 removed on B, its `d.md` conflicting on A.
fn stopped_on_removed_task_d_md(fx: &Fx) -> std::path::PathBuf {
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "first"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    fx.yman(&fx.b).args(["rm", "-f", "1"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    let ydir = fx.a.join(".yman");
    fx.write(
        &ydir.join("5.1.fix-login/d.md"),
        "## 2026-10-05T10:00:00Z — Test A\n\nkeep me\n\n",
    );
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    ydir
}

const HOLDS_FILES: &str = "error: 5.1.fix-login holds file(s) that are in no commit or that you \
     staged by hand; delete 5.1.fix-login to let the removal of task 1 win, then: \
     yman sync --continue  (or: yman sync --abort)";

/// An edit made after `git add` is in no commit and not in the index, so the
/// drop under `--continue` must stop instead of discarding it.
#[test]
fn continue_does_not_drop_an_unstaged_edit_in_the_leftover() {
    let fx = Fx::new();
    let ydir = stopped_on_removed_task_d_md(&fx);
    let d = "5.1.fix-login/d.md";
    fx.yman(&fx.a).args(["git", "add", d]).assert().success();
    fx.write(
        &ydir.join(d),
        "## 2026-10-05T10:00:00Z — Test A\n\nlater\n\n",
    );

    let out = fx
        .yman(&fx.a)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(stderr(&out).contains(HOLDS_FILES), "{}", stderr(&out));
    assert!(fx.read(&ydir.join(d)).contains("later"));
}

/// A blob the user staged that is in neither side's tree is theirs to keep.
#[test]
fn continue_does_not_drop_a_blob_staged_by_hand() {
    let fx = Fx::new();
    let ydir = stopped_on_removed_task_d_md(&fx);
    let d = "5.1.fix-login/d.md";
    let note = "5.1.fix-login/note.txt";
    fx.write(&ydir.join(note), "mine\n");
    fx.yman(&fx.a)
        .args(["git", "add", d, note])
        .assert()
        .success();

    let out = fx
        .yman(&fx.a)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(stderr(&out).contains(HOLDS_FILES), "{}", stderr(&out));
    assert_eq!(fx.read(&ydir.join(note)), "mine\n");
}

/// `ls-files` quotes a path holding `"` unless told `-z`; a normal sync must
/// still recognise the other side's attachment as merged in and drop it.
#[test]
fn a_remnant_holding_a_quoted_attachment_name_is_dropped() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);
    fx.yman(&fx.b).args(["rm", "-f", "1"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    let ydir = fx.a.join(".yman");
    fx.write(&ydir.join("5.1.fix-login/f/a\"b.png"), "x");
    fx.git(&ydir, &["add", "-A"]);
    fx.git(&ydir, &["commit", "-q", "-m", "attach"]);

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!ydir.join("5.1.fix-login").exists());
}

/// A remnant under `--continue` that holds only the other side's plain new
/// file is still dropped, as it is in a clean merge.
#[test]
fn continue_still_drops_a_plain_remnant() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login", "Other"]);
    fx.yman(&fx.b).args(["rm", "-f", "1"]).assert().success();
    let bin = "5.2.other/f/log.bin";
    for (clone, bytes) in [(&fx.a, "from a\0"), (&fx.b, "from b\0")] {
        let ydir = clone.join(".yman");
        fx.write(&ydir.join(bin), bytes);
        fx.git(&ydir, &["add", "--", bin]);
        fx.git(&ydir, &["commit", "-q", "-m", "attach"]);
    }
    fx.write(
        &fx.a.join(".yman/5.1.fix-login/d.md"),
        "## 2026-10-05T10:00:00Z — Test A\n\nhi\n\n",
    );
    fx.yman(&fx.b).arg("sync").assert().success();
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    fx.yman(&fx.a)
        .args(["git", "checkout", "--ours", "--", bin])
        .assert()
        .success();
    fx.yman(&fx.a).args(["git", "add", bin]).assert().success();

    let out = fx
        .yman(&fx.a)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(
            "note: dropped 5.1.fix-login: task 1 was removed on one side; \
             1 file(s) added on the other are gone"
        ),
        "{}",
        stderr(&out)
    );
    assert!(!fx.a.join(".yman/5.1.fix-login").exists());
}

/// The rejoin and the remnant drop are staged into the merge commit, not
/// committed on top of it, so one sync does both and still pushes.
#[test]
fn rejoin_and_drop_in_one_sync_still_push() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login", "Old idea"]);

    fx.yman(&fx.a)
        .args(["set", "1", "--title", "Repair login"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["rm", "-f", "2"]).assert().success();
    let src = fx.b.join("trace.txt");
    fx.write(&src, "trace\n");
    fx.yman(&fx.b)
        .args(["attach", "1", src.to_str().unwrap()])
        .assert()
        .success();
    // A d.md with no m.yml change, as in the test above.
    fx.write(
        &fx.task_dir(&fx.b, "2").join("d.md"),
        "## 2026-10-05T10:00:00Z — Test B\n\nhi\n\n",
    );
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.contains("note: moved 1 file(s) left under 5.1.fix-login into 5.1.repair-login\n"),
        "{err}"
    );
    assert!(
        err.contains(
            "note: dropped 5.2.old-idea: task 2 was removed on one side; \
             1 file(s) added on the other are gone\n"
        ),
        "{err}"
    );
    assert!(stdout(&out).contains("pushed 3,"), "{}", stdout(&out));
    assert_eq!(
        origin_tasks(&fx),
        fx.git(&fx.b, &["rev-parse", "refs/yman/local"])
    );
    let published = fx.git(
        &fx.remote,
        &["ls-tree", "-r", "--name-only", "refs/tasks/main"],
    );
    assert!(
        published.contains("5.1.repair-login/f/trace.txt"),
        "{published}"
    );
    assert!(!published.contains("5.1.fix-login/"), "{published}");
    assert!(!published.contains("5.2."), "{published}");
    assert_eq!(fx.git(&fx.b, &["-C", ".yman", "status", "--porcelain"]), "");

    fx.yman(&fx.a).arg("sync").assert().success();
    for clone in [&fx.a, &fx.b] {
        assert_eq!(
            fx.task_dirs(clone),
            vec![std::path::PathBuf::from("5.1.repair-login")]
        );
    }
}

/// `yman rm` leaves an ignored file where it found one, so the folder
/// outlives the task with nothing tracked in it. The next merge reads it as a
/// remnant, and `git rm` on a folder git knows nothing of fails: there is
/// nothing to drop, and the sync goes through.
#[test]
fn a_removed_task_leaving_only_an_ignored_file_syncs() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login", "Other"]);

    let dir = fx.task_dir(&fx.b, "1");
    let swap = dir.join(".t.md.swp");
    fx.write(&swap, "vim swap\n");
    let out = fx.yman(&fx.b).args(["rm", "-f", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        "warning: 5.1.fix-login still holds what git does not track, so yman ls lists it \
         as broken; move out what you need and delete 5.1.fix-login before the next yman sync\n"
    );
    assert!(swap.exists());
    fx.yman(&fx.a)
        .args(["comment", "2", "-m", "still open"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!stderr(&out).contains("dropped"), "{}", stderr(&out));
    assert_eq!(
        origin_tasks(&fx),
        fx.git(&fx.b, &["rev-parse", "refs/yman/local"])
    );
    let published = fx.git(
        &fx.remote,
        &["ls-tree", "-r", "--name-only", "refs/tasks/main"],
    );
    assert!(!published.contains("5.1."), "{published}");
    assert!(published.contains("5.2.other/d.md"), "{published}");
    // Untracked, so not ours to delete.
    assert_eq!(fx.read(&swap), "vim swap\n");
    assert_eq!(fx.git(&fx.b, &["-C", ".yman", "status", "--porcelain"]), "");
}

/// A conflict git could not mark up — here two different binary attachments
/// under one name — leaves ours on disk with no markers. `--continue` must not
/// read that as resolved and silently drop theirs.
#[test]
fn a_binary_conflict_needs_an_explicit_side() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);
    // Committed by hand, so `m.yml` stays untouched and only the bytes clash.
    let file = "5.1.fix-login/f/log.bin";
    for (clone, bytes) in [(&fx.a, "from a\0"), (&fx.b, "from b\0")] {
        let ydir = clone.join(".yman");
        fx.write(&ydir.join(file), bytes);
        fx.git(&ydir, &["add", "--", file]);
        fx.git(&ydir, &["commit", "-q", "-m", "attach"]);
    }
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(&format!(
            "  {file}  (no conflict markers: binary, modify/delete, or the merge driver failed)"
        )),
        "{}",
        stderr(&out)
    );

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        format!(
            "error: still unmerged: {file}; no markers to remove in {file}, stage the version to keep: yman git checkout --ours|--theirs -- <file> && yman git add <file>"
        )
    );

    fx.yman(&fx.b)
        .args(["git", "checkout", "--ours", "--", file])
        .assert()
        .success();
    fx.yman(&fx.b).args(["git", "add", file]).assert().success();
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.read(&fx.b.join(".yman").join(file)), "from b\0");
}

/// A merge driver path that no longer exists — the binary moved after an
/// upgrade — fails the `m.yml` merge without writing a marker. git's own
/// complaint has to reach the user, and the file must not pass as resolved.
#[test]
fn a_stale_merge_driver_is_reported_and_not_taken_as_resolved() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);
    fx.git(
        &fx.b,
        &[
            "config",
            "merge.ymanmeta.driver",
            "\"/nonexistent/yman\" merge-driver %O %A %B",
        ],
    );
    fx.yman(&fx.a)
        .args(["set", "1", "--assignee", "Ann"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["set", "1", "--tag", "ui"])
        .assert()
        .success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("/nonexistent/yman"),
        "{}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("no conflict markers"),
        "{}",
        stderr(&out)
    );

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("still unmerged: 5.1.fix-login/m.yml"),
        "{}",
        stderr(&out)
    );

    // Settled by hand: keep both edits, stage, continue.
    let mpath = fx.b.join(".yman/5.1.fix-login/m.yml");
    let merged = fx.read(&mpath).replace("assignee: null", "assignee: Ann");
    fx.write(&mpath, &merged);
    fx.yman(&fx.b)
        .args(["git", "add", "5.1.fix-login/m.yml"])
        .assert()
        .success();
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));

    // The result is a settled, pushed merge that kept both edits.
    let settled = fx.read(&mpath);
    assert!(settled.contains("assignee: Ann"), "{settled}");
    assert!(
        settled.lines().any(|l| l.trim() == "- ui"),
        "no `- ui` tag in\n{settled}"
    );
    assert!(!settled.contains("<<<<<<<"), "{settled}");
    let ydir = fx.b.join(".yman");
    assert_eq!(fx.git(&ydir, &["status", "--porcelain"]), "");
    let (merging, _, _) = fx.git_try(&ydir, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]);
    assert!(!merging, "MERGE_HEAD still set");
    let parents = fx.git(
        &fx.b,
        &["rev-list", "--parents", "-n", "1", "refs/yman/local"],
    );
    assert_eq!(
        parents.split_whitespace().count(),
        3,
        "not a merge commit: {parents}"
    );
    assert_eq!(
        origin_tasks(&fx),
        fx.git(&fx.b, &["rev-parse", "refs/yman/local"])
    );
}

#[test]
fn conflict_abort() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v1_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });

    fx.yman(&fx.a)
        .args(["set", "1", "--status", "doing"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["set", "1", "--status", "done"])
        .assert()
        .success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3));

    let out = fx.yman(&fx.b).args(["sync", "--abort"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim_end(), "merge aborted");
    assert_eq!(fx.status(&fx.b, "1"), "done");
    assert!(
        !fx.read(&fx.b.join(".yman/5.1.fix-login/m.yml"))
            .contains("<<<<<<<")
    );

    // With no merge outstanding, both flags say so plainly.
    let out = fx.yman(&fx.b).args(["sync", "--abort"]).output().unwrap();
    assert!(!out.status.success());
    assert_eq!(stderr(&out).trim(), "error: no merge in progress");
}

/// Two clones change the same `config.toml` line and B's sync conflicts on
/// it. The marked-up config does not parse, and that must not lock out the
/// commands that settle the merge, nor turn exit 3 into exit 1.
fn conflict_in_config_toml(fx: &Fx) {
    fx.shared_titles(&[]);
    let config = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(&fx.a, &config.replace("random_len = 4", "random_len = 5"));
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.set_config(&fx.b, &config.replace("random_len = 4", "random_len = 6"));

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(stderr(&out).contains("config.toml"), "{}", stderr(&out));
}

#[test]
fn a_conflicted_config_toml_keeps_exit_3_and_abort() {
    let fx = Fx::new();
    conflict_in_config_toml(&fx);

    let out = fx.yman(&fx.b).args(["add", "Nope"]).output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert_eq!(stderr(&out), MERGE_PENDING);
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(stderr(&out).contains("still unmerged"), "{}", stderr(&out));

    let out = fx.yman(&fx.b).args(["sync", "--abort"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        fx.read(&fx.b.join(".yman/config.toml"))
            .contains("random_len = 6")
    );
    fx.yman(&fx.b).arg("ls").assert().success();
}

#[test]
fn a_v2_opt_in_arriving_by_fetch_applies_at_once() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v1_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.git(&fx.b, &["fetch", "origin"]);

    fx.yman(&fx.b).args(["done", "1"]).assert().success();
    let rel = fx.task_rel(&fx.b, "1");
    assert!(rel.starts_with("done/"), "{rel}");
}

#[test]
fn a_v2_opt_in_moving_a_closed_task_merges_with_an_edit_from_a_v1_clone() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v1_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
        fx.yman(&fx.a).args(["done", "1"]).assert().success();
    });
    assert!(!fx.task_rel(&fx.a, "1").contains('/'));

    fx.v2_config(&fx.a);
    fx.yman(&fx.a)
        .args(["set", "1", "--priority", "2"])
        .assert()
        .success();
    assert_eq!(fx.task_rel(&fx.a, "1"), "done/2.1.fix-login");
    fx.yman(&fx.a).arg("sync").assert().success();

    fx.yman(&fx.b)
        .args(["comment", "1", "-m", "from b"])
        .assert()
        .success();
    fx.yman(&fx.b)
        .args(["set", "1", "--tag", "late"])
        .assert()
        .success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    fx.yman(&fx.a).arg("sync").assert().success();

    for clone in [&fx.b, &fx.a] {
        assert_eq!(fx.task_rel(clone, "1"), "done/2.1.fix-login");
        let dirs = fx.task_dirs(clone);
        let names: Vec<String> = dirs
            .iter()
            .map(|d| d.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names.iter().filter(|n| n.ends_with(".1.fix-login")).count(),
            1,
            "{names:?}"
        );
        let out = fx
            .yman(clone)
            .args(["ls", "-a", "--json"])
            .output()
            .unwrap();
        assert_eq!(
            stdout(&out).matches("\"id\":\"1\"").count(),
            1,
            "{}",
            stdout(&out)
        );
        let out = fx.yman(clone).args(["show", "1"]).output().unwrap();
        let text = stdout(&out);
        assert!(text.contains("from b"), "{text}");
        assert!(text.contains("late"), "{text}");
        assert!(text.contains("priority: 2 "), "{text}");
    }
}

const CONFIG_AT_HEAD: &str =
    "note: sync merge in progress; using config.toml as committed at HEAD\n";

/// `conflict_in_config_toml`, with a task and a state summary already in
/// the shared history, so the readers have something to print.
fn conflict_in_config_toml_with_a_task(fx: &Fx) {
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Shared task", "-t", "epic", "-t", "shared"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["state", "set", "-m", "now: S7"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args([
            "decide",
            "1",
            "-m",
            "Shared decision",
            "--why",
            "w",
            "--evidence",
            "guess: g",
        ])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    let config = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(&fx.a, &config.replace("random_len = 4", "random_len = 5"));
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.set_config(&fx.b, &config.replace("random_len = 4", "random_len = 6"));

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
}

#[test]
fn status_reports_a_merge_that_conflicted_in_config_toml() {
    let fx = Fx::new();
    conflict_in_config_toml(&fx);

    let out = fx.yman(&fx.b).arg("status").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("unmerged file(s): config.toml"),
        "{}",
        stdout(&out)
    );
    assert_eq!(stderr(&out), CONFIG_AT_HEAD);

    let out = fx.yman(&fx.b).args(["status", "--json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("\"in_progress\":true"),
        "{}",
        stdout(&out)
    );
    assert!(
        stdout(&out).contains("\"unmerged\":[\"config.toml\"]"),
        "{}",
        stdout(&out)
    );

    let out = fx.yman(&fx.b).args(["sync", "--abort"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
}

#[test]
fn readers_work_during_a_config_toml_conflict() {
    let fx = Fx::new();
    conflict_in_config_toml_with_a_task(&fx);

    let readers: [(&[&str], &str); 11] = [
        (&["ls"], "Shared task"),
        (&["ls", "--json"], "\"title\":\"Shared task\""),
        (&["show", "1"], "Shared task"),
        (&["show", "1", "--json"], "\"title\":\"Shared task\""),
        (&["state"], "now: S7"),
        (&["plan", "1"], "Shared task"),
        (&["log"], "task(1): add"),
        (&["tags"], "shared"),
        (&["path", "1"], "shared-task"),
        (&["decisions"], "Shared decision"),
        (&["decisions", "--json"], "\"decision\":\"Shared decision\""),
    ];
    for (args, want) in readers {
        let out = fx.yman(&fx.b).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{args:?}: {}", stderr(&out));
        assert_eq!(stderr(&out), CONFIG_AT_HEAD, "{args:?}");
        let text = stdout(&out);
        assert!(text.contains(want), "{args:?}: {text}");
        assert!(!text.contains("note:"), "{args:?}: {text}");
        if args.contains(&"--json") {
            let (open, close) = if args[0] == "ls" || args[0] == "decisions" {
                ('[', "]\n")
            } else {
                ('{', "}\n")
            };
            assert!(text.starts_with(open), "{args:?}: {text}");
            assert!(text.ends_with(close), "{args:?}: {text}");
        }
    }

    // A command that writes still stops at the merge check.
    let out = fx.yman(&fx.b).args(["add", "Nope"]).output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert_eq!(stderr(&out), MERGE_PENDING);
}

#[test]
fn an_unknown_config_key_is_warned() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(&fx.a, &text.replace("start = ", "strat = "));

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        "warning: .yman/config.toml: unknown key statuses.strat ignored\n"
    );
    let out = fx
        .yman(&fx.a)
        .args(["refresh", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
}

/// Make `a`'s `config.toml` a tombstone pointing at `moved_to`, and publish
/// it as origin's tasks.
fn push_tombstone(fx: &Fx, moved_to: &str) {
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    assert!(text.contains("version = 2\n"), "{text}");
    fx.set_config(
        &fx.a,
        &text.replacen(
            "version = 2\n",
            &format!("version = 0\nmoved_to = \"{moved_to}\"\n"),
            1,
        ),
    );
    fx.git(
        &fx.a,
        &["push", "origin", "refs/yman/local:refs/tasks/main"],
    );
}

/// The first `error: ` line on stderr; the whole stderr when there is none.
fn error_line(out: &std::process::Output) -> String {
    let err = stderr(out);
    err.lines()
        .find(|l| l.starts_with("error: "))
        .unwrap_or_else(|| panic!("no error line in stderr:\n{err}"))
        .to_string()
}

#[test]
fn a_tombstone_stops_a_plain_command() {
    let fx = Fx::new();
    fx.shared_titles(&["T"]);
    push_tombstone(&fx, "https://ymc.example.test#LGT");

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let hint = "error: this tracker moved to https://ymc.example.test (project LGT); \
                pull the repository to get .yman.toml";
    assert_eq!(error_line(&out), hint);
    assert_eq!(stderr(&out), format!("{hint}\n"));
    assert_eq!(stdout(&out), "");
}

#[test]
fn a_tombstone_stops_a_clean_sync_with_exit_1() {
    let fx = Fx::new();
    fx.shared_titles(&[]);
    push_tombstone(&fx, "https://ymc.example.test#LGT");

    // B has no commits of its own, so sync fast-forwards to the tombstone
    // and then cannot load the config it just brought in.
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let hint = "error: this tracker moved to https://ymc.example.test (project LGT); \
                pull the repository to get .yman.toml";
    assert_eq!(error_line(&out), hint);
    assert_eq!(stderr(&out), format!("{hint}\n"));
    assert!(!stdout(&out).contains("synced"), "{}", stdout(&out));
    let pushed = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);
    assert_eq!(fx.git(&fx.b, &["rev-parse", "refs/yman/local"]), pushed);
    assert_eq!(
        fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"]),
        pushed
    );

    // The next command's preflight reads the same config.
    let out = fx.yman(&fx.b).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(error_line(&out), hint);
    assert_eq!(stdout(&out), "");
}

#[test]
fn a_tombstone_stops_a_sync_merge_with_exit_3() {
    let fx = Fx::new();
    fx.shared_titles(&[]);
    fx.yman(&fx.b).args(["add", "B local"]).assert().success();
    push_tombstone(&fx, "https://ymc.example.test#LGT");
    let pushed = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let hint = "error: this tracker moved to https://ymc.example.test (project LGT); \
                pull the repository to get .yman.toml";
    assert!(
        error_line(&out).starts_with(&format!("{hint}; the merge is still in progress")),
        "{}",
        stderr(&out)
    );
    let (ok, _, _) = fx.git_try(
        &fx.b.join(".yman"),
        &["rev-parse", "-q", "--verify", "MERGE_HEAD"],
    );
    assert!(ok, "MERGE_HEAD is gone");
    assert_eq!(
        fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"]),
        pushed
    );

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        error_line(&out).starts_with("error: this tracker moved to"),
        "{}",
        stderr(&out)
    );

    let out = fx.yman(&fx.b).args(["sync", "--abort"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
}

#[test]
fn a_tombstone_stops_init_of_a_fresh_clone() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    push_tombstone(&fx, "https://ymc.example.test#LGT");

    let out = fx.yman(&fx.b).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        error_line(&out),
        "error: this tracker moved to https://ymc.example.test (project LGT); \
         pull the repository to get .yman.toml"
    );
    assert!(
        !stderr(&out).contains("is not a yman history"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn a_fetched_tombstone_stops_the_next_ls() {
    let fx = Fx::new();
    fx.shared_titles(&[]);
    push_tombstone(&fx, "https://ymc.example.test/x#y#LGT");

    // The refspec `init` configured brings origin's tracker in as
    // refs/yman/remote; the next command's lazy refresh fast-forwards to it.
    fx.git(&fx.b, &["fetch", "origin"]);
    let out = fx.yman(&fx.b).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        error_line(&out),
        "error: this tracker moved to https://ymc.example.test/x#y (project LGT); \
         pull the repository to get .yman.toml"
    );
}

#[test]
fn a_v2_config_with_a_stray_moved_to_still_loads() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(
        &fx.a,
        &text.replacen(
            "version = 2\n",
            "version = 2\nmoved_to = \"https://ymc.example.test#LGT\"\n",
            1,
        ),
    );

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        "warning: .yman/config.toml: unknown key moved_to ignored\n"
    );
}

/// The cloud refusal of a build without cloud support (cloud §2.4).
#[cfg(not(feature = "cloud"))]
fn unsupported_line(url: &str, project: &str) -> String {
    format!(
        "error: this repository keeps its tasks at {url} (project {project}), and this yman was \
         built without cloud support; reinstall without --no-default-features: cargo install \
         yman-tracker"
    )
}

#[cfg(not(feature = "cloud"))]
const LEFTOVER_LINE: &str = "warning: .yman.toml selects the cloud backend; .yman is left over \
                             from git mode, remove it with: git worktree remove --force .yman";

#[test]
fn backend_unknown_backend_is_refused() {
    let fx = Fx::new();
    fx.write(&fx.a.join(".yman.toml"), "backend = \"svn\"\n");
    let cfg = fx.a.join(".yman.toml");

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: invalid {}: unknown backend \"svn\"; allowed: git, cloud\n",
            cfg.display()
        )
    );
}

#[test]
fn backend_file_without_a_backend_is_refused() {
    let fx = Fx::new();
    fx.write(
        &fx.a.join(".yman.toml"),
        "url = \"https://tracker.example.test\"\n",
    );
    let cfg = fx.a.join(".yman.toml");

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: invalid {}: no backend; allowed: git, cloud\n",
            cfg.display()
        )
    );
}

#[test]
fn backend_non_string_value_is_refused() {
    let fx = Fx::new();
    fx.write(&fx.a.join(".yman.toml"), "backend = 1\n");
    let cfg = fx.a.join(".yman.toml");

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: invalid {}: backend must be a string\n",
            cfg.display()
        )
    );
}

#[test]
fn backend_cloud_file_without_project_is_refused() {
    let fx = Fx::new();
    fx.write(
        &fx.a.join(".yman.toml"),
        "backend = \"cloud\"\nurl = \"https://tracker.example.test\"\n",
    );
    let cfg = fx.a.join(".yman.toml");

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: invalid {}: backend \"cloud\" needs project\n",
            cfg.display()
        )
    );
}

#[test]
fn backend_bad_file_url_is_refused() {
    let fx = Fx::new();
    fx.write(
        &fx.a.join(".yman.toml"),
        "backend = \"cloud\"\nurl = \"http://tracker.example.test\"\nproject = \"LGT\"\n",
    );
    let cfg = fx.a.join(".yman.toml");

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: invalid {}: url \"http://tracker.example.test\" is not \
             https://<host>[:<port>] (http is allowed only for localhost and 127.0.0.1)\n",
            cfg.display()
        )
    );
}

#[test]
fn backend_bad_environment_url_is_refused() {
    let fx = Fx::new();
    fx.write(
        &fx.a.join(".yman.toml"),
        "backend = \"cloud\"\nurl = \"https://tracker.example.test\"\nproject = \"LGT\"\n",
    );

    let out = fx
        .yman(&fx.a)
        .env("YMAN_URL", "http://tracker.example.test")
        .arg("ls")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: invalid YMAN_URL: url \"http://tracker.example.test\" is not \
         https://<host>[:<port>] (http is allowed only for localhost and 127.0.0.1)\n"
    );
}

#[test]
fn backend_invalid_toml_is_one_line() {
    let fx = Fx::new();
    fx.write(&fx.a.join(".yman.toml"), "backend = \"cloud\n");

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let err = stderr(&out);
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(err.starts_with("error: invalid "), "{err}");
    assert!(err.contains("TOML parse error at line"), "{err}");
}

#[test]
fn backend_unreadable_toml_is_refused() {
    let fx = Fx::new();
    let cfg = fx.a.join(".yman.toml");
    std::fs::write(&cfg, b"\xff").unwrap();

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "error: cannot read {}: stream did not contain valid UTF-8\n",
            cfg.display()
        )
    );
}

#[test]
fn backend_git_file_with_unknown_key_warns() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Kept"]).assert().success();
    fx.write(&fx.a.join(".yman.toml"), "backend = \"git\"\ncolor = 1\n");

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(stdout(&out).contains("Kept"), "{}", stdout(&out));
    assert_eq!(
        stderr(&out),
        "warning: .yman.toml: unknown key color ignored\n"
    );
}

#[test]
#[cfg(not(feature = "cloud"))]
fn backend_cloud_file_refuses_commands_in_a_plain_directory() {
    let fx = Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    fx.write(
        &plain.join(".yman.toml"),
        "backend = \"cloud\"\nurl = \"https://tracker.example.test\"\nproject = \"LGT\"\n",
    );
    let refusal = unsupported_line("https://tracker.example.test", "LGT");

    for args in [&["init"][..], &["ls"][..], &["refresh"][..]] {
        let out = fx.yman(&plain).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{args:?}");
        assert_eq!(stderr(&out), format!("{refusal}\n"), "{args:?}");
    }
}

#[test]
fn backend_environment_inside_a_tracker_is_refused() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    let out = fx
        .yman(&fx.a)
        .env("YMAN_URL", "https://tracker.example.test")
        .env("YMAN_PROJECT", "LGT")
        .arg("ls")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: YMAN_URL and YMAN_PROJECT select the cloud backend, but this repository keeps \
         its tasks in git (.yman); unset them, or add a .yman.toml\n"
    );
}

#[test]
#[cfg(not(feature = "cloud"))]
fn backend_leftover_warning_precedes_the_refusal() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.write(
        &fx.a.join(".yman.toml"),
        "backend = \"cloud\"\nurl = \"https://tracker.example.test\"\nproject = \"LGT\"\n",
    );

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "{LEFTOVER_LINE}\n{}\n",
            unsupported_line("https://tracker.example.test", "LGT")
        )
    );
}

#[test]
#[cfg(not(feature = "cloud"))]
fn backend_missing_variable_notes_name_the_missing_one() {
    let fx = Fx::new();
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let url_only = "note: YMAN_URL is set but YMAN_PROJECT is not; the cloud backend needs both";
    let project_only =
        "note: YMAN_PROJECT is set but YMAN_URL is not; the cloud backend needs both";

    let out = fx
        .yman(&plain)
        .env("YMAN_URL", "https://tracker.example.test")
        .arg("ls")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with("error: not inside a git repository"),
        "{}",
        stderr(&out)
    );
    assert_eq!(stderr(&out).lines().last(), Some(url_only));

    let out = fx
        .yman(&plain)
        .env("YMAN_PROJECT", "LGT")
        .arg("ls")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with("error: not inside a git repository"),
        "{}",
        stderr(&out)
    );
    assert_eq!(stderr(&out).lines().last(), Some(project_only));

    let out = fx.yman(&plain).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(!stderr(&out).contains("note:"), "{}", stderr(&out));

    let out = fx
        .yman(&plain)
        .env("YMAN_URL", "https://tracker.example.test")
        .env("YMAN_PROJECT", "LGT")
        .arg("ls")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        format!(
            "{}\n",
            unsupported_line("https://tracker.example.test", "LGT")
        )
    );
}

/// The walk reads the `.yman.toml` of a linked work tree's main checkout, which
/// the work tree itself does not hold.
#[test]
#[cfg(not(feature = "cloud"))]
fn backend_matrix_linked_worktree_reads_the_main_checkout_file() {
    let fx = Fx::new();
    let wt = fx.tmp.path().join("wt");
    fx.git(
        &fx.a,
        &["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()],
    );
    fx.write(
        &fx.a.join(".yman.toml"),
        "backend = \"cloud\"\nurl = \"https://tracker.example.test\"\nproject = \"LGT\"\n",
    );
    assert!(!wt.join(".yman.toml").exists());

    let out = fx.yman(&wt).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "{}\n",
            unsupported_line("https://tracker.example.test", "LGT")
        )
    );
}

/// Both variables inside a git tracker are refused and change nothing; the
/// linked work tree sees the main checkout's `.yman` and refuses too.
#[test]
fn backend_matrix_environment_inside_a_tracker_changes_nothing() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Kept"]).assert().success();
    let ref_before = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);
    let refusal = "error: YMAN_URL and YMAN_PROJECT select the cloud backend, but this repository \
                   keeps its tasks in git (.yman); unset them, or add a .yman.toml\n";

    for args in [&["ls"][..], &["add", "X"][..]] {
        let out = fx
            .yman(&fx.a)
            .env("YMAN_URL", "https://tracker.example.test")
            .env("YMAN_PROJECT", "LGT")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{args:?}");
        assert_eq!(stderr(&out), refusal, "{args:?}");
    }
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), ref_before);

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out).lines().count(), 1, "{}", stdout(&out));
    assert!(stdout(&out).contains("Kept"), "{}", stdout(&out));
    assert_eq!(stderr(&out), "");

    let wt = fx.tmp.path().join("wt");
    fx.git(
        &fx.a,
        &["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()],
    );
    let out = fx
        .yman(&wt)
        .env("YMAN_URL", "https://tracker.example.test")
        .env("YMAN_PROJECT", "LGT")
        .arg("ls")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), refusal);
}

/// One variable alone, and a `backend = "git"` file beside both variables, stay
/// in git mode.
#[test]
fn backend_matrix_a_single_variable_stays_in_git_mode() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Kept"]).assert().success();

    let base = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(base.status.code(), Some(0), "{}", stderr(&base));

    for (key, value) in [
        ("YMAN_URL", "https://tracker.example.test"),
        ("YMAN_PROJECT", "LGT"),
    ] {
        let out = fx.yman(&fx.a).env(key, value).arg("ls").output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{key}: {}", stderr(&out));
        assert_eq!(stdout(&out), stdout(&base), "{key}");
        assert_eq!(stderr(&out), stderr(&base), "{key}");
    }

    fx.write(&fx.a.join(".yman.toml"), "backend = \"git\"\n");
    let out = fx
        .yman(&fx.a)
        .env("YMAN_URL", "https://tracker.example.test")
        .env("YMAN_PROJECT", "LGT")
        .arg("ls")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), stdout(&base));
}

/// A file above the repository is never seen: the walk stops at the first
/// `.git`, so a repository below it keeps running git mode.
#[test]
#[cfg(not(feature = "cloud"))]
fn backend_matrix_the_walk_stops_at_the_first_repository() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Kept"]).assert().success();
    fx.write(
        &fx.tmp.path().join(".yman.toml"),
        "backend = \"cloud\"\nurl = \"https://tracker.example.test\"\nproject = \"LGT\"\n",
    );

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(stdout(&out).contains("Kept"), "{}", stdout(&out));
    assert_eq!(stderr(&out), "");

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let out = fx.yman(&plain).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "{}\n",
            unsupported_line("https://tracker.example.test", "LGT")
        )
    );
}

/// `refresh --quiet` runs no git process and prints nothing, a detection error
/// included; without it, the left-over warning comes before the refusal.
#[test]
#[cfg(not(feature = "cloud"))]
fn backend_matrix_quiet_refresh_is_silent() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let cfg = fx.a.join(".yman.toml");

    fx.write(
        &cfg,
        "backend = \"cloud\"\nurl = \"https://tracker.example.test\"\nproject = \"LGT\"\n",
    );
    let spawns = fx.git_spawn_log(&fx.a, &["refresh", "--quiet"]);
    assert!(spawns.is_empty(), "{spawns:?}");
    let out = fx
        .yman(&fx.a)
        .args(["refresh", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");

    let out = fx.yman(&fx.a).arg("refresh").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        format!(
            "{LEFTOVER_LINE}\n{}\n",
            unsupported_line("https://tracker.example.test", "LGT")
        )
    );

    fx.write(&cfg, "backend = \"svn\"\n");
    let spawns = fx.git_spawn_log(&fx.a, &["refresh", "--quiet"]);
    assert!(spawns.is_empty(), "{spawns:?}");
    let out = fx
        .yman(&fx.a)
        .args(["refresh", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");
}

#[test]
fn a_mirror_poke_url_is_not_warned() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    let with_mirror = format!(
        "{}\n[mirror]\npoke_url = \"http://127.0.0.1:9/api/mirror/poke/k\"\n",
        text
    );
    fx.set_config(&fx.a, &with_mirror);

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");

    // The table is known, its sub-keys are not: another one still warns.
    fx.set_config(&fx.a, &format!("{with_mirror}poke = 1\n"));
    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        "warning: .yman/config.toml: unknown key mirror.poke ignored\n"
    );
}

#[test]
fn a_clean_sync_merge_that_breaks_config_toml_stops_with_exit_3() {
    let fx = Fx::new();
    fx.shared_titles(&[]);
    fx.yman(&fx.b).args(["add", "B local"]).assert().success();
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(&fx.a, &text.replace("version = 2", "version = 3"));
    fx.git(
        &fx.a,
        &["push", "origin", "refs/yman/local:refs/tasks/main"],
    );

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("invalid .yman/config.toml: unsupported version 3"),
        "{}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("the merge is still in progress"),
        "{}",
        stderr(&out)
    );
    let (ok, _, _) = fx.git_try(
        &fx.b.join(".yman"),
        &["rev-parse", "-q", "--verify", "MERGE_HEAD"],
    );
    assert!(ok, "MERGE_HEAD is gone");

    let out = fx.yman(&fx.b).args(["sync", "--abort"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    fx.yman(&fx.b).arg("ls").assert().success();
}

#[test]
fn a_sync_fast_forward_loads_the_config_it_brings() {
    let fx = Fx::new();
    fx.shared_titles(&[]);
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(&fx.a, &text.replace("version = 2", "version = 3"));
    fx.git(
        &fx.a,
        &["push", "origin", "refs/yman/local:refs/tasks/main"],
    );

    // B has no commits of its own, so sync fast-forwards. The run goes on
    // with the new config.toml, so the one it cannot load stops it here.
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("invalid .yman/config.toml: unsupported version 3"),
        "{}",
        stderr(&out)
    );
    let origin = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);
    assert_eq!(fx.git(&fx.b, &["rev-parse", "refs/yman/local"]), origin);
    assert!(!stdout(&out).contains("synced"), "{}", stdout(&out));
}

#[test]
fn a_lazy_refresh_that_brings_an_unloadable_config_fails_the_command() {
    let fx = Fx::new();
    fx.shared_titles(&[]);
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(&fx.a, &text.replace("version = 2", "version = 3"));
    fx.git(
        &fx.a,
        &["push", "origin", "refs/yman/local:refs/tasks/main"],
    );

    // The refspec `init` configured brings origin's tracker in as
    // refs/yman/remote; the next command's lazy refresh fast-forwards to it.
    fx.git(&fx.b, &["fetch", "origin"]);
    let out = fx.yman(&fx.b).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("invalid .yman/config.toml: unsupported version 3"),
        "{}",
        stderr(&out)
    );
}

/// A version 1 tracker whose version line is raised to 2 archives into the
/// last status. If that is not a directory name the config is refused before
/// `done` moves anything, instead of hiding the task.
#[test]
fn raising_the_version_with_an_unusable_last_status_is_refused() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v1_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    let raised = text.replace("version = 1", "version = 2").replace(
        "list = [\"todo\", \"doing\", \"done\"]",
        "list = [\"todo\", \"doing\", \"готово\"]",
    );
    fx.set_config(&fx.a, &raised);

    let out = fx.yman(&fx.a).args(["done", "1"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("is not a usable directory name"),
        "{}",
        stderr(&out)
    );
    assert!(!fx.a.join(".yman/готово").exists(), "task was archived");
}

#[test]
fn every_mutating_command_exits_3_during_a_merge() {
    let fx = Fx::new();
    conflict_in_config_toml(&fx);
    let wt = fx.b.join(".yman");
    let head = fx.git(&wt, &["rev-parse", "HEAD"]);

    let table: [&[&str]; 17] = [
        &["add", "Nope"],
        &["claim", "1"],
        &["edit", "1"],
        &["set", "1", "--title", "X"],
        &["start", "1"],
        &["done", "1"],
        &["move", "1", "doing"],
        &["cancel", "1"],
        &["reopen", "1"],
        &["prio", "1", "2"],
        &["rm", "-f", "1"],
        &["attach", "1", "x.txt"],
        &["detach", "1", "x.txt"],
        &["comment", "1", "-m", "x"],
        &["tags", "rename", "a", "b"],
        &["tags", "rm", "-f", "a"],
        &["state", "set", "-m", "x"],
    ];
    for argv in table {
        let out = fx.yman(&fx.b).args(argv).output().unwrap();
        assert_eq!(out.status.code(), Some(3), "{argv:?}: {}", stderr(&out));
        assert_eq!(stderr(&out), MERGE_PENDING, "{argv:?}");
        assert_eq!(stdout(&out), "", "{argv:?}");
    }
    assert_eq!(fx.git(&wt, &["rev-parse", "HEAD"]), head);
}

#[test]
fn a_conflicted_config_toml_can_be_continued() {
    let fx = Fx::new();
    conflict_in_config_toml(&fx);
    let path = fx.b.join(".yman/config.toml");
    let marked = fx.read(&path);

    // A resolution that still does not parse is refused, not committed.
    let resolved: String = marked
        .lines()
        .filter(|l| {
            !l.starts_with("<<<<<<<") && !l.starts_with("=======") && !l.starts_with(">>>>>>>")
        })
        .filter(|l| !l.starts_with("random_len = 6"))
        .map(|l| format!("{l}\n"))
        .collect();
    fx.write(&path, &resolved.replace("version = ", "version = x"));
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("invalid .yman/config.toml"),
        "{}",
        stderr(&out)
    );

    fx.write(&path, &resolved);
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(fx.read(&path).contains("random_len = 5"));
    fx.yman(&fx.b)
        .args(["add", "Works again"])
        .assert()
        .success();
}

#[test]
fn field_wise_merge_settles_disjoint_edits() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);

    // Same task, two different fields. These land on adjacent lines in m.yml,
    // which is exactly what the text merge cannot handle.
    fx.yman(&fx.a)
        .args(["set", "1", "--status", "doing"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["set", "1", "--tag", "urgent"])
        .assert()
        .success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));

    let meta = fx.read(&fx.b.join(".yman/5.1.fix-login/m.yml"));
    assert!(!meta.contains("<<<<<<<"), "{meta}");
    assert_eq!(fx.status(&fx.b, "1"), "doing");
    assert!(meta.contains("urgent"), "{meta}");

    // And A sees both halves once it syncs back.
    fx.yman(&fx.a).arg("sync").assert().success();
    let meta = fx.read(&fx.a.join(".yman/5.1.fix-login/m.yml"));
    assert_eq!(fx.status(&fx.a, "1"), "doing");
    assert!(meta.contains("urgent"), "{meta}");
}

#[test]
fn a_tag_added_on_each_clone_merges() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);

    fx.yman(&fx.a)
        .args(["set", "1", "--tag", "zeta"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["set", "1", "--tag", "alpha"])
        .assert()
        .success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));

    // Both tags, and the order does not depend on which clone merged.
    let meta = fx.read(&fx.b.join(".yman/5.1.fix-login/m.yml"));
    assert!(!meta.contains("<<<<<<<"), "{meta}");
    let tags: Vec<&str> = meta
        .lines()
        .skip_while(|l| *l != "tags:")
        .skip(1)
        .take_while(|l| l.starts_with("- "))
        .map(|l| &l[2..])
        .collect();
    // Neither tag was in the base, so both are new and sort by key.
    assert_eq!(tags, ["alpha", "zeta"]);

    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(
        fx.read(&fx.a.join(".yman/5.1.fix-login/m.yml")),
        fx.read(&fx.b.join(".yman/5.1.fix-login/m.yml"))
    );
}

/// The driver is all-or-nothing on purpose: an m.yml it cannot parse has to
/// end up looking exactly like it did before the driver existed.
#[test]
fn an_unparseable_m_yml_falls_back_to_the_text_merge() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);

    fx.yman(&fx.a)
        .args(["set", "1", "--status", "doing"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();

    // B hand-edits the same line into something no YAML reader accepts.
    let mpath = fx.b.join(".yman/5.1.fix-login/m.yml");
    let broken = fx.read(&mpath).replace("status: todo", "status: ['a,b']");
    fx.write(&mpath, &broken);

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(fx.read(&mpath).contains("<<<<<<<"), "{}", fx.read(&mpath));
}

#[test]
fn concurrent_comments_union() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "from A first"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();

    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "only A"])
        .assert()
        .success();
    fx.yman(&fx.b)
        .args(["comment", "1", "-m", "only B"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    fx.yman(&fx.a).arg("sync").assert().success();

    for clone in [&fx.a, &fx.b] {
        let d = fx.read(&clone.join(".yman/5.1.fix-login/d.md"));
        assert!(d.contains("only A"), "{d}");
        assert!(d.contains("only B"), "{d}");
        assert!(!d.contains("<<<<<<<"), "{d}");
    }
}

/// A union merge can leave two concurrent comments out of time order in
/// `d.md`; `show` prints them by timestamp, and `-n` keeps the latest.
#[test]
fn show_orders_the_discussion_by_time() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.write(
        &fx.a.join(".yman/5.1.fix-login/d.md"),
        "## 2026-09-16T10:07:00Z — A\n\nlater\n\n\
         ## 2026-09-16T10:05:00Z — B\n\nearlier\n\n",
    );

    let out = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    let earlier = out.find("earlier").expect(&out);
    let later = out.find("later\n").expect(&out);
    assert!(earlier < later, "{out}");

    let json = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "--json", "-n", "1"])
            .output()
            .unwrap(),
    );
    assert!(json.contains(r#""author":"A""#), "{json}");
    assert!(!json.contains(r#""author":"B""#), "{json}");
}

#[test]
fn remote_deleted_ref() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();

    // Someone wipes refs/tasks/main on the server.
    fx.git(&fx.remote, &["update-ref", "-d", "refs/tasks/main"]);

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("refs/tasks/main disappeared from origin; will recreate it"),
        "{}",
        stderr(&out)
    );
    assert_eq!(
        fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"]),
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"])
    );
}

// The push race: origin's refs/tasks/main moves after this clone's fetch.
// `sync` fetches at the top of every attempt, so two clones taking turns never
// race; these scenarios move the ref from inside the push itself.

/// Moves origin's refs/tasks/main to B's parked commit, the first time only.
const ADVANCE_TO_B_ONCE: &str = r#"[ -e "$MARK" ] || { touch "$MARK"; git --git-dir="$R" update-ref refs/tasks/main refs/race/b; }"#;

/// Puts a new commit on top of origin's refs/tasks/main, every time.
const ADVANCE_ALWAYS: &str = r#"tip=$(git --git-dir="$R" rev-parse refs/tasks/main)
c=$(env $ID git --git-dir="$R" commit-tree -p "$tip" -m "yman: race" "$tip^{tree}")
git --git-dir="$R" update-ref refs/tasks/main "$c""#;

/// A publishes "A one". B joins, adds "B two" and parks it on origin as
/// refs/race/b, leaving refs/tasks/main alone. A adds "A two". Whatever moves
/// refs/tasks/main to refs/race/b during A's next push plays the clone that
/// published in between.
fn race_setup(fx: &Fx) {
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.git(
        &fx.b,
        &["push", "-q", "origin", "refs/yman/local:refs/race/b"],
    );
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
}

/// After a race, A's sync landed both sides on origin.
fn assert_race_settled(fx: &Fx) {
    assert_eq!(fx.title(&fx.a, "2"), "B two");
    assert_eq!(fx.title(&fx.a, "3"), "A two");
    let theirs = fx.git(&fx.remote, &["rev-parse", "refs/race/b"]);
    let (contains, _, _) = fx.git_try(
        &fx.remote,
        &["merge-base", "--is-ancestor", &theirs, "refs/tasks/main"],
    );
    assert!(contains, "origin lost B's commit");
    assert_eq!(
        origin_tasks(fx),
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"])
    );
}

/// Origin moves between the fetch and the push: the push is rejected with
/// `fetch first`, and sync fetches, renumbers and pushes again.
#[test]
fn push_race_fetch_first_is_retried() {
    let fx = Fx::new();
    race_setup(&fx);
    let pushes = fx.wrap_origin_program(&fx.a, "receive-pack", ADVANCE_TO_B_ONCE);

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.runs(&pushes), 2, "one rejected push, then the retry");
    let text = stdout(&out);
    assert!(text.contains("renumbered 2 -> 3"), "{text}");
    assert_race_settled(&fx);
}

/// Origin moves before every push: three attempts, then give up.
#[test]
fn push_race_gives_up_after_three_attempts() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "A one"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    let pushes = fx.wrap_origin_program(&fx.a, "receive-pack", ADVANCE_ALWAYS);

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(fx.runs(&pushes), 3);
    let err = stderr(&out);
    assert!(
        err.contains("origin keeps moving; retry yman sync"),
        "{err}"
    );
    assert!(!err.contains("push failed"), "{err}");
}

/// The reason this machine's git gives when a `pre-receive` hook moves the
/// ref being pushed — or, with `create`, creates the ref the push meant to
/// create. receive-pack's ref update then fails its compare-and-swap. Recent
/// git (2.55 when this was written) names that failure (`incorrect old value provided`,
/// `reference already exists`); older git reports a generic
/// `failed to update ref`, which yman cannot tell from a server-side fault.
/// Probed with plain git in a fixture of its own, so a scenario can expect the
/// path the classifier gives that wording instead of pinning a git version.
fn server_reason_for_moved_ref(create: bool) -> String {
    let fx = Fx::new();
    let base = fx.git(&fx.a, &["rev-parse", "HEAD"]);
    fx.git(&fx.a, &["commit", "-q", "--allow-empty", "-m", "theirs"]);
    fx.git(&fx.a, &["push", "-q", "origin", "HEAD:refs/race/theirs"]);
    fx.git(&fx.a, &["reset", "-q", "--hard", &base]);
    fx.git(&fx.a, &["commit", "-q", "--allow-empty", "-m", "ours"]);
    if !create {
        fx.git(
            &fx.a,
            &["push", "-q", "origin", &format!("{base}:refs/probe/t")],
        );
    }
    fx.pre_receive_hook(&move_once("refs/probe/t", "refs/race/theirs"));
    let (_, out, _) = fx.git_try(
        &fx.a,
        &["push", "--porcelain", "origin", "HEAD:refs/probe/t"],
    );
    let line = out
        .lines()
        .find(|l| l.starts_with("!\t"))
        .unwrap_or_else(|| panic!("probe push was not rejected:\n{out}"));
    let reason = line.rsplit_once(" (").map(|(_, r)| r).unwrap_or(line);
    reason.trim_end_matches(')').to_string()
}

/// Origin moves between the server's ref advertisement and its ref update:
/// receive-pack's own old-value check fails. Where git names that failure
/// (`incorrect old value provided`) it is the same race, and sync retries it.
/// Where git only says `failed to update ref`, the reason is ambiguous and
/// sync must not retry: one attempt, `push failed`, git's reason shown.
#[test]
fn push_race_incorrect_old_value_is_retried() {
    let reason = server_reason_for_moved_ref(false);
    let fx = Fx::new();
    race_setup(&fx);
    let hooks = fx.pre_receive_hook(&move_once("refs/tasks/main", "refs/race/b"));

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    if reason == "incorrect old value provided" {
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(fx.runs(&hooks), 2, "one rejected push, then the retry");
        assert_race_settled(&fx);
    } else {
        assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
        assert_eq!(fx.runs(&hooks), 1, "{reason}: not a race, not retried");
        let err = stderr(&out);
        assert!(err.contains(&format!("({reason})")), "{err}");
        assert!(err.contains("push failed"), "{err}");
    }
}

/// A push origin refuses for any other reason is not a race: one attempt,
/// git's reason on stderr, `push failed`.
#[test]
fn push_declined_by_hook_is_not_retried() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "A one"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    let before = origin_tasks(&fx);
    let hooks = fx.pre_receive_hook("echo 'policy: tasks are read-only here' >&2\nexit 1");

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(fx.runs(&hooks), 1);
    let err = stderr(&out);
    assert!(err.contains("policy: tasks are read-only here"), "{err}");
    assert!(
        err.contains(
            "\n  ! [remote rejected] refs/yman/local -> refs/tasks/main (pre-receive hook declined)\n"
        ),
        "{err}"
    );
    assert!(err.ends_with("error: push failed\n"), "{err}");
    assert!(!err.contains("origin keeps moving"), "{err}");
    assert_eq!(origin_tasks(&fx), before);
}

/// Autosync reports a declined push as a failure, not as origin having moved.
#[test]
fn autosync_declined_push_is_not_reported_as_moved() {
    let fx = Fx::new();
    fx.yman(&fx.a)
        .args(["init", "--autosync", "push"])
        .assert()
        .success();
    let hooks = fx.pre_receive_hook("exit 1");

    let out = fx.yman(&fx.a).args(["add", "From A"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.runs(&hooks), 1);
    let err = stderr(&out);
    assert!(err.contains("(pre-receive hook declined)"), "{err}");
    assert!(
        err.contains("warning: autosync failed: push failed; run: yman sync"),
        "{err}"
    );
    assert!(!err.contains("origin has new task commits"), "{err}");
}

/// Two clones creating the tracker at once: the one whose push is rejected
/// adopts the other's history.
#[test]
fn init_race_adopts_remote_history() {
    let fx = Fx::new();
    fx.yman(&fx.b)
        .args(["init", "--offline"])
        .assert()
        .success();
    fx.yman(&fx.b).args(["add", "From B"]).assert().success();
    fx.git(
        &fx.b,
        &["push", "-q", "origin", "refs/yman/local:refs/race/b"],
    );
    let pushes = fx.wrap_origin_program(&fx.a, "receive-pack", ADVANCE_TO_B_ONCE);

    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.runs(&pushes), 1);
    let err = stderr(&out);
    assert!(
        err.contains("warning: remote already had tasks; adopted remote state"),
        "{err}"
    );
    assert_eq!(fx.title(&fx.a, "1"), "From B");
    assert_eq!(
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"]),
        fx.git(&fx.remote, &["rev-parse", "refs/race/b"])
    );
}

/// The other clone's push creates refs/tasks/main between the server's
/// advertisement and `init`'s own ref creation: receive-pack's create fails.
/// Where git names it (`reference already exists`) `init` adopts the other
/// history; where it only says `failed to update ref`, `init` succeeds with
/// a `not published` warning and keeps its local tracker.
#[test]
fn init_race_ref_created_under_us_adopts() {
    let reason = server_reason_for_moved_ref(true);
    let fx = Fx::new();
    fx.yman(&fx.b)
        .args(["init", "--offline"])
        .assert()
        .success();
    fx.yman(&fx.b).args(["add", "From B"]).assert().success();
    fx.git(
        &fx.b,
        &["push", "-q", "origin", "refs/yman/local:refs/race/b"],
    );
    let hooks = fx.pre_receive_hook(&move_once("refs/tasks/main", "refs/race/b"));

    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert_eq!(fx.runs(&hooks), 1);
    let err = stderr(&out);
    if reason == "reference already exists" {
        assert!(out.status.success(), "{err}");
        assert!(
            err.contains("warning: remote already had tasks; adopted remote state"),
            "{err}"
        );
        assert_eq!(fx.title(&fx.a, "1"), "From B");
        assert_eq!(
            fx.git(&fx.a, &["rev-parse", "refs/yman/local"]),
            fx.git(&fx.remote, &["rev-parse", "refs/race/b"])
        );
    } else {
        assert_eq!(out.status.code(), Some(0), "{err}");
        assert!(err.contains(&format!("({reason})")), "{err}");
        assert!(
            err.contains("warning: not published to origin (push failed); run: yman sync"),
            "{err}"
        );
    }
}

/// A fresh `init` whose push fails outright still installs hooks and prints
/// its summary: the tracker exists locally, and `sync` publishes it later.
#[test]
fn init_push_failure_still_finishes() {
    let fx = Fx::new();
    fx.wrap_origin_program(&fx.a, "receive-pack", "exit 1");
    let out = fx.yman(&fx.a).args(["init", "--hooks"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("initialized .yman"), "{text}");
    assert!(text.contains("hooks:    installed"), "{text}");
    assert!(
        stderr(&out).contains("warning: not published to origin (push failed); run: yman sync"),
        "{}",
        stderr(&out)
    );
    fx.git(&fx.a, &["config", "--unset", "remote.origin.receivepack"]);
    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(
        origin_tasks(&fx),
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"])
    );
}

/// A broken local history is named as such, not blamed on origin.
#[test]
fn init_names_the_broken_history() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.write(&fx.a.join(".yman/config.toml"), "version = 9\n");
    fx.git(&fx.a.join(".yman"), &["commit", "-qam", "break"]);
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains(
            "error: refs/yman/local is not a yman history (missing or invalid config.toml)"
        ),
        "{}",
        stderr(&out)
    );
}

#[test]
fn init_keeps_a_non_utf8_info_exclude() {
    let fx = Fx::new();
    let before: &[u8] = b"*.log\n# caf\xe9\n";
    let path = fx.a.join(".git/info/exclude");
    std::fs::write(&path, before).unwrap();
    fx.write(&fx.a.join("build.log"), "x\n");
    fx.yman(&fx.a).arg("init").assert().success();
    let mut want = before.to_vec();
    want.extend_from_slice(b".yman/\n");
    assert_eq!(std::fs::read(&path).unwrap(), want);
    assert_eq!(fx.git(&fx.a, &["status", "--porcelain"]), "");
    fx.yman(&fx.a).arg("init").assert().success();
    assert_eq!(std::fs::read(&path).unwrap(), want);
}

#[test]
fn init_names_an_info_exclude_it_cannot_read() {
    let fx = Fx::new();
    let path = fx.a.join(".git/info/exclude");
    std::fs::remove_file(&path).ok();
    std::fs::create_dir_all(&path).unwrap();
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with(&format!("error: cannot read {}: ", path.display())),
        "{}",
        stderr(&out)
    );
}

#[cfg(unix)]
#[test]
fn init_names_an_info_exclude_it_cannot_write() {
    use std::os::unix::fs::PermissionsExt;

    let fx = Fx::new();
    let path = fx.a.join(".git/info/exclude");
    std::fs::write(&path, "*.log\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    if std::fs::OpenOptions::new().append(true).open(&path).is_ok() {
        skip("running as root, read-only files are writable");
        return;
    }
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with(&format!("error: cannot write {}: ", path.display())),
        "{}",
        stderr(&out)
    );
}

#[test]
fn init_finishes_after_worktree_add_failed() {
    let fx = Fx::new();
    let out = fx
        .yman_shimmed(
            &fx.a,
            r#"[ "$sub" = worktree ] && case " $* " in *" add "*) exit 1;; esac"#,
        )
        .arg("init")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("git worktree add failed"),
        "{}",
        stderr(&out)
    );
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("note: finishing an interrupted yman init"),
        "{}",
        stderr(&out)
    );
    assert!(
        stdout(&out).starts_with("initialized .yman"),
        "{}",
        stdout(&out)
    );
    fx.yman(&fx.a).args(["add", "After"]).assert().success();
    let ls = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert!(stdout(&ls).contains("After"), "{}", stdout(&ls));
    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(
        fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"]),
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"])
    );
}

#[test]
fn init_finishes_after_its_commit_failed() {
    let fx = Fx::new();
    let out = fx
        .yman_shimmed(&fx.a, r#"[ "$sub" = commit ] && exit 1"#)
        .arg("init")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(fx.a.join(".yman").exists());
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("note: finishing an interrupted yman init"),
        "{}",
        stderr(&out)
    );
    assert!(
        stdout(&out).starts_with("initialized .yman"),
        "{}",
        stdout(&out)
    );
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
    fx.git(&fx.a.join(".yman"), &["cat-file", "-e", "HEAD:config.toml"]);
    fx.yman(&fx.a).args(["add", "After"]).assert().success();
}

/// `set` prints its change lines only once the commit has landed, so a failed
/// commit leaves stdout empty instead of reporting a change that is not there.
#[test]
fn set_prints_no_change_line_when_its_commit_fails() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    let out = fx
        .yman_shimmed(&fx.a, r#"[ "$sub" = commit ] && exit 1"#)
        .args(["set", "1", "--priority", "1"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "", "{}", stderr(&out));
}

#[test]
fn init_hooks_with_a_foreign_hook_still_finishes() {
    let fx = Fx::new();
    let hook = fx.a.join(".git/hooks/post-merge");
    std::fs::write(&hook, "#!/bin/sh\necho mine\n").unwrap();
    for (n, first) in [(0, "initialized .yman"), (1, "already initialized .yman")] {
        let out = fx.yman(&fx.a).args(["init", "--hooks"]).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "run {n}: {}", stderr(&out));
        assert!(
            stdout(&out).lines().any(|l| l.starts_with(first)),
            "run {n}: {}",
            stdout(&out)
        );
        assert!(
            stdout(&out).contains("  hooks:    not installed"),
            "run {n}: {}",
            stdout(&out)
        );
        let e = stderr(&out);
        assert!(
            e.contains(
                "note: hook post-merge exists; add this line to it:\n    yman refresh --quiet"
            ),
            "run {n}: {e}"
        );
        assert!(
            e.contains("warning: 1 hook(s) not installed: post-merge"),
            "run {n}: {e}"
        );
        assert!(!e.contains("error:"), "run {n}: {e}");
        assert_eq!(std::fs::read(&hook).unwrap(), b"#!/bin/sh\necho mine\n");
    }
    fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"]);
}

/// The refetch after a lost race fails: `init` still finishes, with a warning
/// that it is unpublished, hooks and summary done, and exit 0.
#[test]
fn init_refetch_failure_still_finishes() {
    let fx = Fx::new();
    fx.yman(&fx.b)
        .args(["init", "--offline"])
        .assert()
        .success();
    fx.git(
        &fx.b,
        &["push", "-q", "origin", "refs/yman/local:refs/race/b"],
    );
    let pushes = fx.wrap_origin_program(
        &fx.a,
        "receive-pack",
        r#"git --git-dir="$R" update-ref refs/tasks/main refs/race/b"#,
    );
    // The first fetch passes, the refetch after the lost race fails.
    fx.wrap_origin_program(
        &fx.a,
        "upload-pack",
        r#"[ -e "$MARK" ] && exit 1; touch "$MARK""#,
    );

    let out = fx.yman(&fx.a).args(["init", "--hooks"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(fx.runs(&pushes), 1);
    let (so, err) = (stdout(&out), stderr(&out));
    assert!(so.contains("initialized .yman"), "{so}");
    assert!(so.contains("hooks:    installed"), "{so}");
    assert!(
        err.contains("warning: not published to origin (fetch failed); run: yman sync"),
        "{err}"
    );
    fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);
}

/// `init`'s push is rejected, but by the time it refetches the ref is gone
/// again: there is nothing to adopt, so it pushes again rather than resetting
/// to a refs/yman/remote that does not exist, and gives up after as many
/// attempts as sync, keeping the local tracker and saying it is unpublished.
#[test]
fn init_race_with_vanishing_ref_does_not_reset() {
    let fx = Fx::new();
    fx.yman(&fx.b)
        .args(["init", "--offline"])
        .assert()
        .success();
    fx.git(
        &fx.b,
        &["push", "-q", "origin", "refs/yman/local:refs/race/b"],
    );
    let pushes = fx.wrap_origin_program(
        &fx.a,
        "receive-pack",
        r#"git --git-dir="$R" update-ref refs/tasks/main refs/race/b"#,
    );
    fx.wrap_origin_program(
        &fx.a,
        "upload-pack",
        r#"git --git-dir="$R" update-ref -d refs/tasks/main 2>/dev/null || true"#,
    );

    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(fx.runs(&pushes), 3);
    let err = stderr(&out);
    assert!(
        err.contains("warning: not published to origin (origin keeps moving); run: yman sync"),
        "{err}"
    );
    assert!(
        stdout(&out).contains("initialized .yman"),
        "{}",
        stdout(&out)
    );
    assert!(!err.contains("reset"), "{err}");

    // The local tracker stands; once origin settles, sync publishes it.
    fx.git(&fx.a, &["config", "--unset", "remote.origin.receivepack"]);
    fx.git(&fx.a, &["config", "--unset", "remote.origin.uploadpack"]);
    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(
        origin_tasks(&fx),
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"])
    );
}

#[test]
fn sync_snapshots_hand_edits() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.write(
        &fx.a.join(".yman/5.1.fix-login/t.md"),
        "# Fix login\n\nedited by hand\n",
    );

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("snapshotted 1 local change(s)"),
        "{}",
        stdout(&out)
    );
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

// ------------------------------------------------- refresh, hooks and status

#[test]
fn fresh_on_fetch() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);

    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();

    // A does nothing but a plain git fetch; the task shows up anyway.
    fx.git(&fx.a, &["fetch", "origin"]);
    let text = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());
    assert!(text.contains("B two"), "{text}");
    assert_eq!(
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"]),
        fx.git(&fx.a, &["rev-parse", "refs/yman/remote"])
    );
}

#[test]
fn refresh_manual() {
    let fx = Fx::new();
    fx.yman(&fx.a)
        .args(["init", "--refresh", "manual"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "A one"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();

    fx.git(&fx.a, &["fetch", "origin"]);
    let text = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());
    assert!(
        !text.contains("B two"),
        "manual policy must not refresh: {text}"
    );

    // An explicit refresh still works, and says what it did.
    let out = fx.yman(&fx.a).arg("refresh").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("note: refreshed 1 new commit(s)"),
        "{}",
        stderr(&out)
    );
    let text = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());
    assert!(text.contains("B two"), "{text}");

    let out = fx.yman(&fx.a).arg("refresh").output().unwrap();
    assert_eq!(stdout(&out).trim_end(), "up to date");
}

#[test]
fn refresh_skips_dirty() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();

    fx.git(&fx.a, &["fetch", "origin"]);
    fx.write(&fx.a.join(".yman/5.1.a-one/t.md"), "# A one\n\nmid-edit\n");

    let out = fx.yman(&fx.a).arg("refresh").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(".yman has uncommitted changes, refresh skipped"),
        "{}",
        stderr(&out)
    );
    assert_eq!(
        stderr(&out).matches("note:").count(),
        1,
        "one event, one note: {}",
        stderr(&out)
    );
    assert!(!fx.has_task(&fx.a, "2"));
    // The hand edit survives untouched.
    assert!(
        fx.read(&fx.a.join(".yman/5.1.a-one/t.md"))
            .contains("mid-edit")
    );
}

#[test]
fn refresh_skips_diverged() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();

    // A has its own unpushed commit, so a fast-forward is not available.
    fx.yman(&fx.a).args(["add", "A three"]).assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);

    let out = fx.yman(&fx.a).arg("refresh").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("local has unpushed commits; run: yman sync"),
        "{}",
        stderr(&out)
    );
    // A's own offline task kept id 2; B's task is still only on the remote.
    assert_eq!(fx.title(&fx.a, "2"), "A three");
    let text = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());
    assert!(!text.contains("B two"), "{text}");

    // A lazy refresh on an ordinary command stays quiet about it.
    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert!(out.status.success());
    assert_eq!(stderr(&out), "");
}

#[test]
fn hooks_install_remove_status() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    let text = stdout(&fx.yman(&fx.a).args(["hooks", "status"]).output().unwrap());
    assert!(text.contains("hook post-merge: absent"), "{text}");

    let out = fx.yman(&fx.a).args(["hooks", "install"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let hook = fx.a.join(".git/hooks/post-merge");
    assert!(hook.is_file());
    assert!(fx.read(&hook).contains("yman refresh --quiet"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&hook).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "hook must be executable");
    }

    let text = stdout(&fx.yman(&fx.a).args(["hooks", "status"]).output().unwrap());
    assert!(text.contains("hook post-merge: installed"), "{text}");
    assert!(text.contains("hook post-checkout: installed"), "{text}");

    // Installing twice is a no-op.
    let out = fx.yman(&fx.a).args(["hooks", "install"]).output().unwrap();
    assert!(out.status.success());
    assert!(
        stdout(&out).contains("already installed"),
        "{}",
        stdout(&out)
    );

    fx.yman(&fx.a).args(["hooks", "remove"]).assert().success();
    assert!(!hook.exists());

    // Someone else's hook is reported, never overwritten.
    fx.write(&hook, "#!/bin/sh\necho mine\n");
    let out = fx.yman(&fx.a).args(["hooks", "install"]).output().unwrap();
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains(
            "note: hook post-merge exists; add this line to it:\n    yman refresh --quiet"
        ),
        "{}",
        stderr(&out)
    );
    assert_eq!(fx.read(&hook), "#!/bin/sh\necho mine\n");
    let text = stdout(&fx.yman(&fx.a).args(["hooks", "status"]).output().unwrap());
    assert!(text.contains("hook post-merge: foreign"), "{text}");
    // ...and `hooks remove` leaves it alone too.
    fx.yman(&fx.a).args(["hooks", "remove"]).assert().success();
    assert_eq!(fx.read(&hook), "#!/bin/sh\necho mine\n");
}

#[test]
fn hooks_count_a_foreign_hook_that_runs_yman_refresh() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let hook = fx.a.join(".git/hooks/post-merge");
    let chained = "#!/bin/sh\necho mine\nyman refresh --quiet\n";
    fx.write(&hook, chained);

    let out = fx.yman(&fx.a).args(["hooks", "install"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("hook post-merge: already runs yman refresh"),
        "{text}"
    );
    assert!(text.contains("hook post-checkout: installed"), "{text}");
    assert!(
        !stderr(&out).contains("note: hook post-merge exists"),
        "{}",
        stderr(&out)
    );

    let text = stdout(&fx.yman(&fx.a).args(["hooks", "status"]).output().unwrap());
    assert!(text.contains("hook post-merge: chained"), "{text}");
    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(text.contains("hooks: installed)"), "{text}");

    let out = fx.yman(&fx.a).args(["hooks", "remove"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("hook post-merge: not ours, left alone"),
        "{}",
        stdout(&out)
    );
    assert_eq!(fx.read(&hook), chained);

    // A comment that mentions the command does not count.
    fx.write(&hook, "#!/bin/sh\n# yman refresh --quiet\n");
    let out = fx.yman(&fx.a).args(["hooks", "install"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("1 hook(s) not installed: post-merge"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn hooks_remove_keeps_an_edited_marked_hook() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["hooks", "install"]).assert().success();
    let hook = fx.a.join(".git/hooks/post-merge");
    let edited = format!("{}echo mine\n", fx.read(&hook));
    fx.write(&hook, &edited);

    let out = fx.yman(&fx.a).args(["hooks", "remove"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("hook post-merge: edited, left alone"),
        "{text}"
    );
    assert!(text.contains("hook post-checkout: removed"), "{text}");
    let note = format!(
        "note: hook post-merge carries the yman marker but was edited; delete it by hand: {}",
        hook.display()
    );
    assert!(stderr(&out).contains(&note), "{}", stderr(&out));
    assert_eq!(fx.read(&hook), edited);
    assert!(!fx.a.join(".git/hooks/post-checkout").exists());

    let text = stdout(&fx.yman(&fx.a).args(["hooks", "status"]).output().unwrap());
    assert!(text.contains("hook post-merge: installed"), "{text}");
}

#[test]
fn hooks_refresh_on_pull() {
    let fx = Fx::new();
    fx.yman(&fx.a).args(["init", "--hooks"]).assert().success();
    fx.yman(&fx.a).args(["add", "A one"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();

    // B pushes both code and tasks.
    fx.write(&fx.b.join("NOTES.md"), "notes\n");
    fx.git(&fx.b, &["add", "-A"]);
    fx.git(&fx.b, &["commit", "-m", "notes"]);
    fx.git(&fx.b, &["push", "origin", "main"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();

    // A's plain `git pull` fires post-merge, which refreshes .yman.
    // A plain pull, so the configured refs/tasks/main refspec applies.
    let out = git_with_yman_on_path(&fx, &fx.a, &["pull", "--no-rebase"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    assert!(
        fx.has_task(&fx.a, "2"),
        "post-merge hook should have refreshed .yman"
    );
}

/// Install a hook in a clone's own hooks dir (`.git/hooks`, which `.yman`
/// shares) that drops `hook-ran` into whatever directory it runs in and
/// appends its name to a log outside every repository.
#[cfg(unix)]
fn noisy_hook(fx: &Fx, clone: &std::path::Path, name: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let log = fx.tmp.path().join(format!("{name}.log"));
    let hook = clone.join(".git/hooks").join(name);
    fx.write(
        &hook,
        &format!(
            "#!/bin/sh\ntouch hook-ran\nprintf '%s\\n' \"{name} $(pwd)\" >> '{}'\n",
            log.display()
        ),
    );
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    log
}

/// `.yman` is clean and no hook dropped its file there.
#[cfg(unix)]
fn assert_yman_untouched(fx: &Fx, clone: &std::path::Path, log: &std::path::Path) {
    let ydir = clone.join(".yman");
    assert!(
        !ydir.join("hook-ran").exists(),
        "a user hook ran inside .yman: {}",
        std::fs::read_to_string(log).unwrap_or_default()
    );
    assert_eq!(fx.git(&ydir, &["status", "--porcelain"]), "");
    assert_eq!(fx.runs(log), 0, "{}", fx.read(log));
}

#[test]
#[cfg(unix)]
fn user_post_commit_hook_does_not_run_in_yman() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let log = noisy_hook(&fx, &fx.a, "post-commit");

    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "looked at it"])
        .assert()
        .success();
    assert_yman_untouched(&fx, &fx.a, &log);

    // The hook itself works: the user's own commit in the code repo fires it.
    fx.git(&fx.a, &["commit", "-q", "--allow-empty", "-m", "code"]);
    assert!(fx.a.join("hook-ran").exists());
}

#[test]
#[cfg(unix)]
fn user_post_checkout_hook_does_not_run_on_init() {
    let fx = Fx::new();
    let log = noisy_hook(&fx, &fx.a, "post-checkout");

    fx.yman(&fx.a).arg("init").assert().success();
    assert_yman_untouched(&fx, &fx.a, &log);
}

#[test]
#[cfg(unix)]
fn user_post_merge_hook_does_not_run_on_sync() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    let log = noisy_hook(&fx, &fx.b, "post-merge");

    // Incoming commits only: B's sync fast-forwards `.yman`.
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    assert!(fx.has_task(&fx.b, "2"));
    assert_yman_untouched(&fx, &fx.b, &log);

    // Both sides moved: B's sync makes a real merge commit in `.yman`.
    fx.yman(&fx.a).args(["add", "A three"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).args(["add", "B four"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    assert!(fx.has_task(&fx.b, "3"));
    assert_yman_untouched(&fx, &fx.b, &log);
}

#[test]
fn survives_clean() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.a).args(["add", "Unpushed"]).assert().success();

    // The equivalent of `git clean -fdx` eating .yman.
    std::fs::remove_dir_all(fx.a.join(".yman")).unwrap();

    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());
    assert!(text.contains("Fix login"), "{text}");
    assert!(text.contains("Unpushed"), "history must survive: {text}");

    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(text.contains("ahead 1"), "{text}");
}

#[test]
fn status_reports_ahead_behind() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(text.contains(".yman  refs/yman/local @ "), "{text}");
    assert!(
        text.contains("(refresh: lazy, hooks: not installed)"),
        "{text}"
    );
    assert!(text.contains("worktree: clean"), "{text}");
    assert!(text.contains("tasks:   todo 0, doing 0, done 0"), "{text}");
    assert!(!text.contains("merge:"), "{text}");

    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(text.contains("ahead 1, behind 0"), "{text}");
    assert!(text.contains("→ run: yman sync"), "{text}");

    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);

    // Status reports, it does not refresh.
    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(text.contains("ahead 0, behind 1"), "{text}");
    assert!(!fx.has_task(&fx.a, "2"));

    // A dirty worktree is called out too.
    fx.write(
        &fx.a.join(".yman/5.1.fix-login/t.md"),
        "# Fix login\n\nedit\n",
    );
    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(
        text.contains("worktree: 1 uncommitted change(s) (will be snapshotted by next sync)"),
        "{text}"
    );
}

#[test]
fn status_reports_merge_in_progress() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v1_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });
    fx.yman(&fx.a)
        .args(["set", "1", "--status", "doing"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["set", "1", "--status", "done"])
        .assert()
        .success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3));

    let text = stdout(&fx.yman(&fx.b).arg("status").output().unwrap());
    assert!(
        text.contains("merge:   in progress, 1 unmerged file(s)"),
        "{text}"
    );
    assert!(text.contains("5.1.fix-login/m.yml"), "{text}");

    let json = stdout(&fx.yman(&fx.b).args(["status", "--json"]).output().unwrap());
    assert!(json.contains("\"in_progress\":true"), "{json}");
    assert!(
        json.contains("\"unmerged\":[\"5.1.fix-login/m.yml\"]"),
        "{json}"
    );
}

#[test]
fn yman_git_passthrough() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let out = fx
        .yman(&fx.a)
        .args(["git", "--", "log", "--oneline", "-1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("task(1): add"), "{}", stdout(&out));

    // Exit codes come straight from git.
    let out = fx
        .yman(&fx.a)
        .args(["git", "--", "cat-file", "-e", "deadbeef"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let out = fx
        .yman(&fx.a)
        .args(["git", "--", "rev-parse", "--verify", "-q", "nope"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let out = fx
        .yman(&fx.a)
        .args(["git", "--", "frobnicate"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let out = fx
        .yman(&fx.a)
        .args([
            "git",
            "--",
            "rev-parse",
            "--resolve-git-dir",
            "/nonexistent",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(128));
}

/// Run from inside a hook or alias, yman inherits the variables git exports
/// for the main repository. Neither yman's own calls nor `yman git` may act
/// on that repository instead of `.yman`.
#[test]
fn hook_environment_does_not_leak() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let leaky = |cmd: &mut assert_cmd::Command| {
        cmd.env("GIT_DIR", fx.a.join(".git"))
            .env("GIT_WORK_TREE", &fx.a)
            .env("GIT_NAMESPACE", "elsewhere")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "core.bare")
            .env("GIT_CONFIG_VALUE_0", "true")
            .env("GIT_CONFIG_PARAMETERS", "'core.bare'='true'")
            .env("GIT_INDEX_FILE", fx.tmp.path().join("stray-index"))
            .env("GIT_OBJECT_DIRECTORY", fx.tmp.path().join("stray-objects"));
    };

    let mut ls = fx.yman(&fx.a);
    leaky(&mut ls);
    let out = ls.arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("Fix login"), "{}", stdout(&out));

    let mut add = fx.yman(&fx.a);
    leaky(&mut add);
    let out = add.args(["add", "Second"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(fx.has_task(&fx.a, "2"));
    let refs = fx.git(
        &fx.a,
        &["for-each-ref", "--format=%(refname)", "refs/namespaces"],
    );
    assert_eq!(refs, "", "GIT_NAMESPACE leaked");
    assert!(
        !fx.tmp.path().join("stray-index").exists(),
        "GIT_INDEX_FILE leaked"
    );
    assert!(
        !fx.tmp.path().join("stray-objects").exists(),
        "GIT_OBJECT_DIRECTORY leaked"
    );

    let mut top = fx.yman(&fx.a);
    leaky(&mut top);
    let out = top
        .args(["git", "--", "rev-parse", "--show-toplevel"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).trim_end().ends_with("/.yman"),
        "{}",
        stdout(&out)
    );
}

/// A git killed by a signal exits the way a shell reports it, `128 + signal`.
#[cfg(unix)]
#[test]
fn yman_git_reports_signal_death() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let out = fx
        .yman(&fx.a)
        .args(["git", "--", "-c", "alias.die=!kill -9 $PPID", "die"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(137), "{}", stderr(&out));
}

#[cfg(unix)]
#[test]
fn configured_hooks_never_fire_for_yman() {
    let fx = Fx::new();
    let log = fx.tmp.path().join("hook.log");
    fx.git(
        &fx.a,
        &[
            "config",
            "hook.yman-probe.command",
            &format!("echo fired >> '{}'", log.display()),
        ],
    );
    for event in [
        "post-commit",
        "post-merge",
        "post-checkout",
        "reference-transaction",
    ] {
        fx.git(&fx.a, &["config", "--add", "hook.yman-probe.event", event]);
    }
    fx.git(&fx.a, &["commit", "--allow-empty", "-qm", "probe"]);
    if !log.exists() {
        skip("this git has no config-defined hooks");
        return;
    }
    std::fs::remove_file(&log).unwrap();

    for args in [
        vec!["init"],
        vec!["add", "One"],
        vec!["sync"],
        vec!["done", "1"],
        vec!["sync"],
    ] {
        let out = fx.yman(&fx.a).args(&args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
    }
    assert!(
        !log.exists(),
        "a configured hook fired for yman: {}",
        fx.read(&log)
    );
}

#[cfg(unix)]
#[test]
fn reference_transaction_hook_never_sees_yman_refs() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    let log = fx.tmp.path().join("ref.log");
    let hook = fx.a.join(".git/hooks/reference-transaction");
    fx.write(&hook, &format!("#!/bin/sh\ncat >> '{}'\n", log.display()));
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Positive control: a plain git ref update must reach the hook, or the
    // absence of yman refs below proves nothing.
    fx.git(&fx.a, &["update-ref", "refs/heads/yman-probe", "HEAD"]);
    assert!(
        fx.read(&log).contains("refs/heads/yman-probe"),
        "the hook never fired; the test would prove nothing"
    );
    fx.write(&log, "");

    for args in [vec!["init"], vec!["add", "One"], vec!["sync"]] {
        let out = fx.yman(&fx.a).args(&args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
    }
    let text = fx.read(&log);
    for line in text.lines() {
        assert!(
            !line.contains("refs/yman/") && !line.contains("refs/tasks/"),
            "hook saw {line}"
        );
    }
}

#[test]
fn hooks_install_refuses_an_empty_hooks_path_and_honours_a_blank_one() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.git(&fx.a, &["config", "core.hooksPath", ""]);
    for sub in ["install", "status", "remove"] {
        let out = fx.yman(&fx.a).args(["hooks", sub]).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{sub}");
        assert_eq!(
            stderr(&out),
            "error: core.hooksPath is empty, which turns git hooks off; unset it or point it at a directory\n",
            "{sub}"
        );
    }
    assert!(!fx.a.join(".git/hooks/post-merge").exists());
    let out = fx.yman(&fx.a).arg("status").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("not installed"), "{}", stdout(&out));

    fx.git(&fx.a, &["config", "core.hooksPath", "  "]);
    let out = fx.yman(&fx.a).args(["hooks", "install"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("warning: installing into core.hooksPath="),
        "{}",
        stderr(&out)
    );
    assert!(fx.a.join("  ").join("post-merge").exists());
}

#[cfg(unix)]
#[test]
fn hooks_warn_when_yman_is_not_on_path() {
    const WARN: &str = "warning: yman is not on PATH, so the installed hooks do nothing";
    let fx = Fx::new();
    fx.yman(&fx.a).args(["init", "--hooks"]).assert().success();
    let only_git = fx.tmp.path().join("only-git");
    std::fs::create_dir_all(&only_git).unwrap();
    let real_git = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|d| d.join("git"))
        .find(|p| p.is_file())
        .unwrap();
    std::os::unix::fs::symlink(real_git, only_git.join("git")).unwrap();

    let out = fx
        .yman(&fx.a)
        .env("PATH", &only_git)
        .args(["hooks", "status"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("hook post-merge: installed"),
        "{}",
        stdout(&out)
    );
    assert!(stderr(&out).contains(WARN), "{}", stderr(&out));
    for args in [&["status"][..], &["hooks", "install"][..]] {
        let out = fx
            .yman(&fx.a)
            .env("PATH", &only_git)
            .args(args)
            .output()
            .unwrap();
        assert!(stderr(&out).contains(WARN), "{args:?}: {}", stderr(&out));
    }
    for args in [
        &["status"][..],
        &["hooks", "status"][..],
        &["hooks", "install"][..],
    ] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert!(!stderr(&out).contains(WARN), "{args:?}: {}", stderr(&out));
    }
}

#[test]
fn hooks_honour_core_hooks_path() {
    let fx = Fx::new();
    fx.git(&fx.a, &["config", "core.hooksPath", "githooks"]);
    fx.yman(&fx.a).arg("init").assert().success();

    let out = fx.yman(&fx.a).args(["hooks", "install"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        format!(
            "warning: installing into core.hooksPath={}",
            fx.a.join("githooks").display()
        )
    );
    assert!(fx.a.join("githooks/post-merge").is_file());
    assert!(!fx.a.join(".git/hooks/post-merge").exists());

    let text = stdout(&fx.yman(&fx.a).args(["hooks", "status"]).output().unwrap());
    assert!(text.contains("hook post-merge: installed"), "{text}");

    fx.yman(&fx.a).args(["hooks", "remove"]).assert().success();
    assert!(!fx.a.join("githooks/post-merge").exists());
}

#[test]
fn hooks_core_hooks_path_expands_tilde() {
    let fx = Fx::new();
    fx.git(&fx.a, &["config", "core.hooksPath", "~/githooks"]);
    fx.yman(&fx.a).arg("init").assert().success();

    let out = fx.yman(&fx.a).args(["hooks", "install"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let dir = fx.home().join("githooks");
    assert_eq!(
        stderr(&out).trim(),
        format!("warning: installing into core.hooksPath={}", dir.display())
    );
    assert!(fx.read(&dir.join("post-merge")).contains("# yman-hook v1"));
    assert!(dir.join("post-checkout").is_file());
    assert!(!fx.a.join("~").exists(), "installed under a literal ~");

    let text = stdout(&fx.yman(&fx.a).args(["hooks", "status"]).output().unwrap());
    assert!(text.contains("hook post-merge: installed"), "{text}");
    fx.yman(&fx.a).args(["hooks", "remove"]).assert().success();
    assert!(!dir.join("post-merge").exists());
}

/// `hooks install`, `status` and `remove` against a `post-merge` hook yman
/// cannot read: install refuses it naming `why`, status reports it as
/// `unreadable`, remove leaves it, and the file is byte-for-byte untouched
/// throughout. `post-checkout` is installed and removed as usual.
fn assert_unreadable_hook_refused(fx: &Fx, why: &str, check: &dyn Fn()) {
    let hook = fx.a.join(".git/hooks/post-merge");
    let out = fx.yman(&fx.a).args(["hooks", "install"]).output().unwrap();
    assert!(!out.status.success(), "{}", stdout(&out));
    let err = stderr(&out);
    assert!(
        err.contains(&format!(
            "warning: hook post-merge: cannot read {}: {why}; not replacing it",
            hook.display()
        )),
        "{err}"
    );
    assert!(
        err.contains("error: 1 hook(s) not installed: post-merge"),
        "{err}"
    );
    assert!(stdout(&out).contains("hook post-checkout: installed"));
    check();

    let out = fx.yman(&fx.a).args(["hooks", "status"]).output().unwrap();
    assert!(out.status.success());
    assert!(
        stdout(&out).contains("hook post-merge: unreadable\n"),
        "{}",
        stdout(&out)
    );
    assert!(
        stderr(&out).contains(&format!("warning: cannot read {}: {why}", hook.display())),
        "{}",
        stderr(&out)
    );
    check();

    let out = fx.yman(&fx.a).args(["hooks", "remove"]).output().unwrap();
    assert!(out.status.success());
    assert!(
        stdout(&out).contains("hook post-merge: unreadable, left alone"),
        "{}",
        stdout(&out)
    );
    assert!(stdout(&out).contains("hook post-checkout: removed"));
    check();
}

#[cfg(unix)]
#[test]
fn hooks_refuse_unreadable_hook() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let hook = fx.a.join(".git/hooks/post-merge");
    fx.write(&hook, "#!/bin/sh\necho mine\n");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&hook).is_ok() {
        // Running as root: mode 000 does not stop the read.
        skip(&format!("{} is still readable", hook.display()));
        return;
    }
    let check = || {
        let mode = std::fs::metadata(&hook).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0, "mode changed");
    };
    assert_unreadable_hook_refused(&fx, "Permission denied (os error 13)", &check);
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(fx.read(&hook), "#!/bin/sh\necho mine\n");
}

#[test]
fn hooks_refuse_non_utf8_hook() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let hook = fx.a.join(".git/hooks/post-merge");
    let bytes: &[u8] = b"#!/bin/sh\n# caf\xe9\necho mine\n";
    std::fs::write(&hook, bytes).unwrap();
    let check = || assert_eq!(std::fs::read(&hook).unwrap(), bytes);
    assert_unreadable_hook_refused(&fx, "not valid UTF-8", &check);
}

#[cfg(unix)]
#[test]
fn hooks_refuse_dangling_symlink() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let hook = fx.a.join(".git/hooks/post-merge");
    // The directory exists, so a write through the link would succeed.
    let shared = fx.tmp.path().join("shared-hooks");
    std::fs::create_dir_all(&shared).unwrap();
    let target = shared.join("post-merge");
    std::os::unix::fs::symlink(&target, &hook).unwrap();
    let check = || {
        assert_eq!(std::fs::read_link(&hook).unwrap(), target);
        assert!(!target.exists(), "wrote through the symlink");
    };
    assert_unreadable_hook_refused(&fx, "dangling symlink", &check);
}

// ------------------------------------------------------------- editor paths

#[test]
fn edit_rewrites_title_and_renames_folder() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let editor = fx.editor_writing("ed-title", "# Fix logout\n\nnow with a body\n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["edit", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("edited 1  5.1.fix-logout"),
        "{}",
        stdout(&out)
    );

    assert!(fx.a.join(".yman/5.1.fix-logout").is_dir());
    assert!(!fx.a.join(".yman/5.1.fix-login").exists());
    assert_eq!(fx.title(&fx.a, "1"), "Fix logout");

    let subject = fx.git(&fx.a.join(".yman"), &["log", "--oneline", "-1"]);
    assert!(subject.contains("task(1): edit"), "{subject}");
    // The rename is a git rename, so `log <id>` still reaches the add commit.
    let log = stdout(&fx.yman(&fx.a).args(["log", "1"]).output().unwrap());
    assert!(log.contains("task(1): add \"Fix login\""), "{log}");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

/// Retitling a closed task re-slugs it inside its status directory instead of
/// lifting it back to the top of `.yman`.
#[test]
fn edit_retitle_keeps_a_closed_task_in_its_status_folder() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).args(["done", "1"]).assert().success();

    let editor = fx.editor_writing("ed-closed", "# Fix logout\n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["edit", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("edited 1  done/5.1.fix-logout"),
        "{}",
        stdout(&out)
    );

    assert_eq!(fx.task_rel(&fx.a, "1"), "done/5.1.fix-logout");
    assert!(!fx.a.join(".yman/5.1.fix-logout").exists());
    assert!(!fx.a.join(".yman/done/5.1.fix-login").exists());
    assert_eq!(fx.title(&fx.a, "1"), "Fix logout");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

#[test]
fn edit_body_only_keeps_the_folder() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let editor = fx.editor_writing("ed-body", "# Fix login\n\njust a new body\n");
    fx.yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["edit", "1"])
        .assert()
        .success();

    assert!(fx.a.join(".yman/5.1.fix-login").is_dir());
    assert!(
        fx.read(&fx.a.join(".yman/5.1.fix-login/t.md"))
            .contains("just a new body")
    );
}

#[test]
fn edit_without_changes_commits_nothing() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let before = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);

    // The fixture's default EDITOR is `true`: it touches nothing.
    let out = fx.yman(&fx.a).args(["edit", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim_end(), "no changes");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), before);
}

#[test]
fn edit_rejects_a_file_without_a_title() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let editor = fx.editor_writing("ed-broken", "no heading at all\n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["edit", "1"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("t.md invalid after edit"), "{err}");
    assert!(err.contains("fix the file then run: yman edit 1"), "{err}");

    // The user's text is left exactly as they wrote it, not reverted.
    assert_eq!(
        fx.read(&fx.a.join(".yman/5.1.fix-login/t.md")),
        "no heading at all\n"
    );
    // ...and the next sync snapshots it rather than losing it.
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("snapshotted 1 local change(s)"),
        "{}",
        stdout(&out)
    );
}

#[test]
fn edit_reports_an_editor_that_fails() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let editor = fx.editor_failing("ed-fail", 3);
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["edit", "1"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: editor exited with status 3; file left as is"
    );
    assert_eq!(fx.title(&fx.a, "1"), "Fix login");
}

/// An editor that interrupts both yman (its parent) and itself, as a Ctrl-C
/// in a terminal does to the whole foreground process group.
#[cfg(unix)]
const SIGINT_EDITOR: &str = "sleep 0.2\nkill -INT $PPID\nkill -INT $$\n";

#[cfg(unix)]
#[test]
fn add_e_survives_sigint_and_removes_its_folder() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let editor = fx.script("ed-sigint", SIGINT_EDITOR);
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["add", "-e", "Fix login"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "error: editor was killed by a signal; task not added"
    );
    assert!(fx.task_dirs(&fx.a).is_empty());
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

#[cfg(unix)]
#[test]
fn comment_e_survives_sigint_and_removes_its_temp_file() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let tmpdir = fx.tmp.path().join("scratch");
    std::fs::create_dir(&tmpdir).unwrap();
    let editor = fx.script("ed-sigint", SIGINT_EDITOR);
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["comment", "1", "-e"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "error: editor was killed by a signal; comment not added"
    );
    assert_eq!(std::fs::read_dir(&tmpdir).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn edit_with_an_editor_killed_by_a_signal_leaves_the_file() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let editor = fx.script("ed-kill", "kill -KILL $$\n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["edit", "1"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "error: editor was killed by a signal; file left as is"
    );
    assert_eq!(fx.title(&fx.a, "1"), "Fix login");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

#[test]
fn visual_wins_over_editor() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let visual = fx.editor_writing("ed-visual", "# From VISUAL\n");
    let editor = fx.editor_writing("ed-editor", "# From EDITOR\n");
    fx.yman(&fx.a)
        .env("VISUAL", &visual)
        .env("EDITOR", &editor)
        .args(["edit", "1"])
        .assert()
        .success();
    assert_eq!(fx.title(&fx.a, "1"), "From VISUAL");
}

#[test]
fn add_with_editor_retitles_inside_the_archive_dir() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);

    let editor = fx.editor_writing("ed-retitle-archive", "# Real title\n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["add", "Placeholder", "-s", "done", "-e"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.task_rel(&fx.a, "1"), "done/5.1.real-title");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

#[test]
fn add_with_editor_uses_the_edited_title() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    let editor = fx.editor_writing("ed-add", "# Real title\n\nwritten in the editor\n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["add", "Placeholder", "-e", "-p", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("added 1  1.1.real-title"),
        "{}",
        stdout(&out)
    );

    assert!(fx.a.join(".yman/1.1.real-title").is_dir());
    assert!(!fx.a.join(".yman/1.1.placeholder").exists());
    assert!(
        fx.read(&fx.a.join(".yman/1.1.real-title/t.md"))
            .contains("written in the editor")
    );

    // One commit, under the final title; the placeholder never existed.
    let log = fx.git(&fx.a.join(".yman"), &["log", "--oneline"]);
    assert!(log.contains("task(1): add \"Real title\""), "{log}");
    assert!(!log.contains("Placeholder"), "{log}");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

/// An aborted `add -e` leaves nothing behind: no folder for `ls` to list, no
/// dirt to block the lazy refresh, nothing for the next `sync` to publish.
#[test]
fn add_with_a_failing_editor_leaves_no_task() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let head = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);

    let out = fx
        .yman(&fx.a)
        .env("EDITOR", "false")
        .args(["add", "Placeholder", "-e"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "error: editor exited with status 1; task not added"
    );
    assert_eq!(stdout(&out), "");

    assert!(fx.task_dirs(&fx.a).is_empty(), "{:?}", fx.task_dirs(&fx.a));
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), head);
    let ls = stdout(&fx.yman(&fx.a).args(["ls", "-a"]).output().unwrap());
    assert!(!ls.contains("Placeholder"), "{ls}");
    // The id was never committed, so it is not spent.
    let out = fx.yman(&fx.a).args(["add", "Real"]).output().unwrap();
    assert!(
        stdout(&out).contains("added 1  5.1.real"),
        "{}",
        stdout(&out)
    );
}

/// Same when the editor exits 0 but leaves a `t.md` that does not parse.
#[test]
fn add_with_an_unparsable_edit_leaves_no_task() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let head = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);

    let editor = fx.editor_writing("ed-add-broken", "no heading at all\n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .env("TMPDIR", fx.tmp.path())
        .args(["add", "Placeholder", "-e"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let error = kept_text(&fx, &stderr(&out), "no heading at all\n");
    assert_eq!(
        error,
        "error: t.md invalid after edit: t.md must start with \"# Title\"; task not added\n"
    );

    assert!(fx.task_dirs(&fx.a).is_empty(), "{:?}", fx.task_dirs(&fx.a));
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), head);
    let ls = stdout(&fx.yman(&fx.a).args(["ls", "-a"]).output().unwrap());
    assert!(!ls.contains("Placeholder"), "{ls}");
}

/// A failed commit of `add` into a closed status also removes the archive
/// directory it had to create. Git ignores an empty directory, so the tree
/// read clean while the directory stayed on disk. The stray file makes the
/// tree dirty, so only `add`'s own cleanup can take the folder back.
#[cfg(unix)]
#[test]
fn add_with_a_failing_commit_removes_the_archive_dir_it_made() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    let done = fx.a.join(".yman").join("done");
    assert!(!done.exists());
    fx.write(&fx.a.join(".yman/stray.txt"), "x");
    let add = || {
        let out = fx
            .yman_shimmed(&fx.a, "[ \"$sub\" = commit ] && exit 1\n")
            .args(["add", "Placeholder", "-s", "done"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
        assert_eq!(
            fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]),
            "?? stray.txt"
        );
    };

    add();
    assert!(!done.exists(), "{} left behind", done.display());

    // A directory that was already there stays, empty or not.
    std::fs::create_dir(&done).unwrap();
    add();
    assert!(done.is_dir());
    assert_eq!(std::fs::read_dir(&done).unwrap().count(), 0);
}

#[test]
fn comment_from_editor_and_from_stdin() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let editor = fx.editor_writing("ed-comment", "written in the editor\n");
    fx.yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["comment", "1", "-e"])
        .assert()
        .success();

    fx.yman(&fx.a)
        .args(["comment", "1"])
        .write_stdin("piped from stdin\n")
        .assert()
        .success();

    let d = fx.read(&fx.a.join(".yman/5.1.fix-login/d.md"));
    assert!(d.contains("written in the editor"), "{d}");
    assert!(d.contains("piped from stdin"), "{d}");
    assert_eq!(d.matches("— Test A").count(), 2, "{d}");

    // An editor session the user left empty is not a comment.
    let empty = fx.editor_writing("ed-empty", "   \n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &empty)
        .args(["comment", "1", "-e"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(stderr(&out).trim(), "error: empty comment");
}

/// `comment -e` hands the editor a private temp file: a fresh name in
/// `$TMPDIR`, created without following a link planted at a predictable path,
/// and gone afterwards on every path — success, a failing editor, an empty
/// comment, and an editor refused before it ever ran.
#[cfg(unix)]
#[test]
fn comment_editor_temp_file_is_private_and_always_removed() {
    use std::os::unix::fs::PermissionsExt;

    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let wt = fx.a.join(".yman");

    let tmpdir = fx.tmp.path().join("tmpdir");
    std::fs::create_dir(&tmpdir).unwrap();
    let leftovers = || -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&tmpdir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("yman-comment-"))
            .collect();
        names.sort();
        names
    };

    // The path the old code always used, planted as a link to someone
    // else's file.
    let victim = fx.tmp.path().join("victim");
    fx.write(&victim, "precious\n");
    let link = tmpdir.join("yman-comment-1.md");
    std::os::unix::fs::symlink(&victim, &link).unwrap();
    let planted = ["yman-comment-1.md".to_string()];

    // An editor that records the path and mode it was handed, then writes.
    let log = fx.tmp.path().join("editor.log");
    let editor = fx.tmp.path().join("ed-log");
    fx.write(
        &editor,
        &format!(
            "#!/bin/sh\necho \"$1\" >> '{log}'\nls -l \"$1\" >> '{log}'\necho 'from the editor' > \"$1\"\n",
            log = log.display()
        ),
    );
    std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o755)).unwrap();

    fx.yman(&fx.a)
        .env("TMPDIR", &tmpdir)
        .env("EDITOR", &editor)
        .args(["comment", "1", "-e"])
        .assert()
        .success();
    assert_eq!(fx.read(&victim), "precious\n");
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(leftovers(), planted);
    let logged = fx.read(&log);
    let handed = logged.lines().next().unwrap();
    assert!(
        handed.starts_with(&format!("{}/yman-comment-", tmpdir.display())),
        "{logged}"
    );
    assert_ne!(handed, link.to_str().unwrap(), "{logged}");
    assert!(
        logged.lines().nth(1).unwrap().starts_with("-rw-------"),
        "{logged}"
    );
    let d = fx.read(&fx.a.join(".yman/5.1.fix-login/d.md"));
    assert!(d.contains("from the editor"), "{d}");

    // Every failure below leaves no temp file and no commit.
    std::fs::remove_file(&link).unwrap();
    let head = fx.git(&wt, &["rev-parse", "HEAD"]);

    let out = fx
        .yman(&fx.a)
        .env("TMPDIR", &tmpdir)
        .env("EDITOR", "false")
        .args(["comment", "1", "-e"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "error: editor exited with status 1; comment not added"
    );
    assert_eq!(stdout(&out), "");
    assert_eq!(leftovers(), Vec::<String>::new());

    let empty = fx.editor_writing("ed-empty", "   \n");
    let out = fx
        .yman(&fx.a)
        .env("TMPDIR", &tmpdir)
        .env("EDITOR", &empty)
        .args(["comment", "1", "-e"])
        .output()
        .unwrap();
    assert_eq!(stderr(&out).trim(), "error: empty comment");
    assert_eq!(leftovers(), Vec::<String>::new());

    let out = fx
        .yman(&fx.a)
        .env("TMPDIR", &tmpdir)
        .env("EDITOR", "")
        .args(["comment", "1", "-e"])
        .output()
        .unwrap();
    assert_eq!(
        stderr(&out).trim(),
        "error: no terminal for vi; set $EDITOR, or use -m"
    );
    assert_eq!(leftovers(), Vec::<String>::new());

    assert_eq!(fx.git(&wt, &["rev-parse", "HEAD"]), head);
    assert_eq!(fx.git(&wt, &["status", "--porcelain"]), "");
}

// -------------------------------------------- init variants and id schemes

/// Environment that makes git speak German, or `None` when this machine
/// cannot. The system locale is tried first, then one built with `localedef`
/// into the fixture's tempdir and found through `LOCPATH`.
fn german_git(fx: &Fx) -> Option<Vec<(&'static str, String)>> {
    let speaks = |env: &[(&str, String)]| {
        let mut cmd = std::process::Command::new("git");
        fx.sandbox(&mut cmd);
        cmd.current_dir(fx.tmp.path())
            .args(["rev-parse"])
            .env("GIT_CEILING_DIRECTORIES", fx.tmp.path());
        for (k, v) in env {
            cmd.env(k, v);
        }
        let err = stderr(&cmd.output().ok()?);
        Some(!err.is_empty() && !err.contains("not a git repository"))
    };
    let mut env = vec![
        ("LC_ALL", "de_DE.UTF-8".to_string()),
        ("LANG", "de_DE.UTF-8".to_string()),
    ];
    if speaks(&env) == Some(true) {
        return Some(env);
    }
    let dir = fx.tmp.path().join("locale");
    std::fs::create_dir_all(&dir).ok()?;
    std::process::Command::new("localedef")
        .args(["-i", "de_DE", "-f", "UTF-8"])
        .arg(dir.join("de_DE.UTF-8"))
        .output()
        .ok()?;
    env.push(("LOCPATH", dir.to_string_lossy().into_owned()));
    (speaks(&env) == Some(true)).then_some(env)
}

/// Several decisions read git's English messages. Under a German git, init
/// against an origin with no tasks must still treat `couldn't find remote ref`
/// as "nothing yet", and an identical re-attach must stay a no-op.
#[test]
fn a_localized_git_does_not_change_behaviour() {
    let fx = Fx::new();
    let Some(env) = german_git(&fx) else {
        skip("git cannot be made to speak German here");
        return;
    };
    let yman = |args: &[&str]| {
        let mut cmd = fx.yman(&fx.a);
        cmd.args(args);
        for (k, v) in &env {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    };

    let out = yman(&["init"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let out = yman(&["add", "Fix login"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let src = fx.tmp.path().join("log.txt");
    fx.write(&src, "same bytes\n");
    let src = src.to_str().unwrap();
    assert!(yman(&["attach", "1", src]).status.success());
    // Two identical re-attaches inside one second: the second stages nothing
    // and must still succeed under a localized git. Wait for a second
    // boundary so both land in the same second, retrying if a slow run
    // straddles the next one.
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
    };
    let mut hit = false;
    for _ in 0..5 {
        let into_second = now().subsec_nanos() as u64;
        std::thread::sleep(std::time::Duration::from_nanos(
            1_000_000_000 - into_second + 10_000_000,
        ));
        let start = now().as_secs();
        let out = yman(&["attach", "1", src, "--force"]);
        assert!(out.status.success(), "{}", stderr(&out));
        let n = fx.git(&fx.a.join(".yman"), &["rev-list", "--count", "HEAD"]);
        let out = yman(&["attach", "1", src, "--force"]);
        assert!(out.status.success(), "{}", stderr(&out));
        let end = now().as_secs();
        if start == end {
            assert_eq!(
                fx.git(&fx.a.join(".yman"), &["rev-list", "--count", "HEAD"]),
                n,
                "an identical re-attach in the same second must commit nothing"
            );
            hit = true;
            break;
        }
    }
    assert!(hit, "five attempts never fit two attaches into one second");
    let out = yman(&["sync"]);
    assert!(out.status.success(), "{}", stderr(&out));
}

/// User settings that reshape git's output or make a yman operation fail.
const HOSTILE_GIT_CONFIG: &str = "[color]\n\tdiff = always\n\tstatus = always\n\
    [log]\n\tdecorate = full\n\tshowSignature = true\n\
    [status]\n\tshowUntrackedFiles = no\n\
    [merge]\n\tff = only\n\tverifySignatures = true\n";

#[test]
fn user_git_config_does_not_change_what_yman_does() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);

    let log = |args: &[&str]| {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        stdout(&out)
    };
    let plain = log(&["log"]);
    let plain_task = log(&["log", "1"]);
    assert!(!plain_task.is_empty());

    fx.global_config(HOSTILE_GIT_CONFIG);
    assert_eq!(log(&["log"]), plain);
    assert_eq!(log(&["log", "1"]), plain_task);
    let out = fx
        .yman(&fx.a)
        .env("GIT_LITERAL_PATHSPECS", "1")
        .args(["log", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), plain_task);

    for (clone, args) in [
        (&fx.a, vec!["state", "set", "-m", "from A"]),
        (&fx.a, vec!["sync"]),
        (&fx.b, vec!["comment", "1", "-m", "from B"]),
    ] {
        let out = fx.yman(clone).args(args).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
    }

    // A hand-made folder still counts as a local change.
    let scratch = fx.b.join(".yman/scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    fx.write(&scratch.join("notes.txt"), "hand-made\n");
    let out = fx.yman(&fx.b).args(["status", "--json"]).output().unwrap();
    assert!(
        stdout(&out).contains("\"worktree\":{\"dirty\":1}"),
        "{}",
        stdout(&out)
    );

    // A diverged sync merges despite merge.ff=only.
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("snapshotted 1 local change(s)"),
        "{}",
        stdout(&out)
    );
    let state = stdout(&fx.yman(&fx.b).arg("state").output().unwrap());
    assert!(state.contains("from A"), "{state}");
    let parents = fx.git(
        &fx.b,
        &["rev-list", "--parents", "-n", "1", "refs/yman/local"],
    );
    assert_eq!(parents.split_whitespace().count(), 3, "{parents}");
}

#[test]
fn user_diff3_base_section_keeps_continue_pending() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v1_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });
    fx.global_config("[merge]\n\tconflictStyle = diff3\n");

    let ta = fx.task_dir(&fx.a, "1").join("t.md");
    fx.write(&ta, "# Fix login\n\nA body\n");
    fx.yman(&fx.a).arg("sync").assert().success();
    let tb = fx.task_dir(&fx.b, "1").join("t.md");
    fx.write(&tb, "# Fix login\n\nB body\n");
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let conflicted = fx.read(&tb);
    assert!(
        conflicted.lines().any(|l| l.starts_with("|||||||")),
        "{conflicted}"
    );

    // Drop the three usual markers but leave the diff3 base line behind.
    let resolved: String = conflicted
        .lines()
        .filter(|l| !(l.starts_with("<<<<<<<") || *l == "=======" || l.starts_with(">>>>>>>")))
        .map(|l| format!("{l}\n"))
        .collect();
    fx.write(&tb, &resolved);
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("still unmerged: 5.1.fix-login/t.md"),
        "{}",
        stderr(&out)
    );

    fx.write(&tb, "# Fix login\n\nB body\n");
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
}

#[test]
fn init_offline_touches_no_remote() {
    let fx = Fx::new();
    // An origin that could not be reached even if we tried.
    fx.git(
        &fx.a,
        &["remote", "set-url", "origin", "/nonexistent/remote.git"],
    );

    let out = fx.yman(&fx.a).args(["init", "--offline"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("initialized .yman"),
        "{}",
        stdout(&out)
    );

    // Local history exists; nothing was fetched or pushed.
    assert!(fx.a.join(".yman/config.toml").is_file());
    let (ok, _, _) = fx.git_try(&fx.a, &["rev-parse", "--verify", "refs/yman/remote"]);
    assert!(!ok, "refs/yman/remote must not exist after an offline init");
    fx.yman(&fx.a)
        .args(["add", "Offline task"])
        .assert()
        .success();
    assert_eq!(fx.title(&fx.a, "1"), "Offline task");

    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(
        text.contains("remote: refs/tasks/main not fetched yet"),
        "{text}"
    );

    // Once a reachable origin is back, a plain sync publishes everything.
    fx.git(
        &fx.a,
        &["remote", "set-url", "origin", fx.remote.to_str().unwrap()],
    );
    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"]),
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"])
    );
}

/// With no origin, `init` sets up a local-only tracker instead of refusing:
/// every command but `sync` works, and `init --remote` connects it later.
#[test]
fn init_without_an_origin_stays_local() {
    let fx = Fx::new();
    fx.git(&fx.a, &["remote", "remove", "origin"]);

    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "note: no \"origin\" remote; tasks stay local until you run: yman init --remote <url>"
    );
    assert!(
        stdout(&out).contains("  remote:   none (local only)\n"),
        "{}",
        stdout(&out)
    );
    // No origin to hang the fetch refspec on.
    let config = fx.read(&fx.a.join(".git/config"));
    assert!(!config.contains("refs/tasks/main"), "{config}");

    fx.yman(&fx.a).args(["add", "A task"]).assert().success();
    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(
        text.contains("remote: none (no \"origin\"; tasks are local only)\n"),
        "{text}"
    );
    let json = stdout(&fx.yman(&fx.a).args(["status", "--json"]).output().unwrap());
    assert!(json.contains("\"behind\":0,\"origin\":false}"), "{json}");

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "error: no \"origin\" remote; tasks are local only. Connect one: yman init --remote <url>"
    );

    // Connecting it later: init takes the repair path, creates origin and
    // the refspec, and the first sync publishes the local history.
    let out = fx
        .yman(&fx.a)
        .args(["init", "--remote", fx.remote.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).starts_with("already initialized .yman"));
    assert_eq!(
        fx.git(&fx.a, &["config", "--get", "remote.origin.url"]),
        fx.remote.to_string_lossy()
    );
    assert!(
        fx.git(&fx.a, &["config", "--get-all", "remote.origin.fetch"])
            .contains("+refs/tasks/main:refs/yman/remote")
    );
    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(
        fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"]),
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"])
    );
}

#[test]
fn init_refuses_a_foreign_yman_directory() {
    let fx = Fx::new();
    fx.write(&fx.a.join(".yman/notes.txt"), "someone else's directory\n");
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: .yman exists and is not a yman worktree; move it aside and rerun"
    );

    // A standalone repo there is called out separately, and left alone.
    std::fs::remove_dir_all(fx.a.join(".yman")).unwrap();
    fx.git(&fx.a, &["init", "-q", ".yman"]);
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: .yman is a standalone git repository, not a worktree; move it aside and rerun"
    );
    assert!(fx.a.join(".yman/.git").is_dir());
}

/// `cd $(yman path <id>)` lands inside `.yman`, whose toplevel is `.yman`
/// itself. Discovery has to climb back out to the project, or every command
/// asks for an `init` that would nest a second worktree inside the first.
#[test]
fn commands_work_from_inside_a_task_folder() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let dir = stdout(&fx.yman(&fx.a).args(["path", "1"]).output().unwrap());
    let dir = std::path::PathBuf::from(dir.trim());

    let out = fx.yman(&dir).args(["show", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("Fix login"), "{}", stdout(&out));
    fx.yman(&dir)
        .args(["add", "From inside"])
        .assert()
        .success();
    assert!(fx.has_task(&fx.a, "2"));

    let out = fx.yman(&dir).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).starts_with("already initialized .yman"),
        "{}",
        stdout(&out)
    );
    assert!(!fx.a.join(".yman/.yman").exists());
    assert!(!dir.join(".yman").exists());
}

/// Run raw `git <args>` in `dir` with the built `yman` first on `PATH`, so
/// the hooks yman installed find it.
fn git_with_yman_on_path(fx: &Fx, dir: &std::path::Path, args: &[&str]) -> std::process::Output {
    let yman_dir = std::path::Path::new(env!("CARGO_BIN_EXE_yman"))
        .parent()
        .unwrap()
        .to_path_buf();
    let path = format!(
        "{}:{}",
        yman_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut cmd = std::process::Command::new("git");
    fx.sandbox(&mut cmd)
        .current_dir(dir)
        .args(args)
        .env("PATH", path)
        .output()
        .unwrap()
}

/// `ROOT` is the main toplevel, so a linked worktree of the project finds the
/// main clone's `.yman` instead of asking for an `init` that cannot work.
#[test]
fn commands_in_a_linked_worktree_use_the_main_yman() {
    let fx = Fx::new();
    fx.yman(&fx.a).args(["init", "--hooks"]).assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let wt = fx.tmp.path().join("wt");
    fx.git(
        &fx.a,
        &["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()],
    );

    let out = fx.yman(&wt).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("Fix login"), "{}", stdout(&out));

    fx.yman(&wt).args(["add", "From wt"]).assert().success();
    assert!(fx.has_task(&fx.a, "2"));

    let out = fx.yman(&wt).args(["path", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let printed = std::path::PathBuf::from(stdout(&out).trim())
        .canonicalize()
        .unwrap();
    assert!(
        printed.starts_with(fx.a.join(".yman").canonicalize().unwrap()),
        "{}",
        printed.display()
    );

    let out = fx.yman(&wt).args(["refresh", "--quiet"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");
    assert!(!wt.join(".yman").exists());

    // yman's hooks fire on checkout and must add nothing to git's own output.
    let out = git_with_yman_on_path(&fx, &wt, &["checkout", "-q", "-b", "x"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
}

/// v0.9.0 let `init` run inside a linked worktree, so a tracker can sit at
/// `wt/.yman` while the main checkout has none. It must keep working.
#[test]
fn a_tracker_inside_a_linked_worktree_without_a_main_one_keeps_working() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let wt = fx.tmp.path().join("wt");
    fx.git(
        &fx.a,
        &["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()],
    );
    // Move the checkout of refs/yman/local from the main clone to `wt`.
    fx.git(&fx.a, &["worktree", "remove", "--force", ".yman"]);
    let ydir = wt.join(".yman");
    fx.git(
        &wt,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            ydir.to_str().unwrap(),
            "refs/yman/local",
        ],
    );
    fx.git(&ydir, &["symbolic-ref", "HEAD", "refs/yman/local"]);
    assert!(!fx.a.join(".yman").exists());

    let out = fx.yman(&wt).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("Fix login"), "{}", stdout(&out));

    fx.yman(&wt).args(["add", "From wt"]).assert().success();
    assert!(fx.has_task(&wt, "2"));

    let out = fx.yman(&wt).args(["refresh", "--quiet"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");

    let out = fx.yman(&wt).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).starts_with("already initialized .yman"),
        "{}",
        stdout(&out)
    );
    assert!(!fx.a.join(".yman").exists());
}

/// From a linked worktree `init` sees the main `.yman` and repairs it; it must
/// never make a second one.
#[test]
fn init_from_a_linked_worktree_repairs_the_main_yman() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let wt = fx.tmp.path().join("wt");
    fx.git(
        &fx.a,
        &["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()],
    );

    let out = fx.yman(&wt).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).starts_with("already initialized .yman"),
        "{}",
        stdout(&out)
    );
    assert!(!wt.join(".yman").exists());
}

/// git guards only branches against a second checkout, and `.yman` is added
/// with `--detach`, so `init` itself has to refuse when some other worktree
/// already holds `refs/yman/local`.
#[test]
fn init_refuses_when_another_worktree_holds_the_ref() {
    let fx = Fx::new();
    fx.git(&fx.b, &["update-ref", "refs/yman/local", "HEAD"]);
    let other = fx.tmp.path().join("other");
    fx.git(
        &fx.b,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            other.to_str().unwrap(),
            "refs/yman/local",
        ],
    );
    fx.git(&other, &["symbolic-ref", "HEAD", "refs/yman/local"]);

    let out = fx.yman(&fx.b).args(["init", "--offline"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "error: refs/yman/local is already checked out in another worktree of this repo; only one .yman per clone is supported"
    );
    assert!(!fx.b.join(".yman").exists());
}

/// The hooks run `refresh --quiet` in every checkout, including repos with no
/// tracker; `--quiet` promises silence there. Plain `refresh` still reports.
#[test]
fn refresh_quiet_without_a_tracker_says_nothing() {
    let fx = Fx::new();
    let out = fx
        .yman(&fx.b)
        .args(["refresh", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");

    let out = fx.yman(&fx.b).arg("refresh").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out).trim(),
        "error: .yman is not initialized; run: yman init"
    );

    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let out = fx
        .yman(&plain)
        .args(["refresh", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");

    // A global core.hooksPath fires yman's hook in a repo without a tracker.
    fx.global_config(&format!(
        "[core]\n\thooksPath = {}\n",
        fx.home().join("hooks").display()
    ));
    fx.yman(&fx.a).args(["hooks", "install"]).assert().success();
    assert!(fx.home().join("hooks/post-checkout").exists());
    let out = git_with_yman_on_path(&fx, &fx.b, &["checkout", "-q", "-b", "y"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
}

/// Preflight tells the user to run `init` when `.yman` lost its symbolic
/// HEAD, so `init` has to be what puts it back.
#[test]
fn init_reattaches_a_detached_yman_head() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    fx.yman(&fx.a).args(["add", "Two"]).assert().success();
    let ydir = fx.a.join(".yman");

    fx.git(&ydir, &["checkout", "-q", "--detach"]);
    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(
        stderr(&out).trim(),
        "error: .yman worktree is not on refs/yman/local; run: yman init"
    );
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("note: re-attached .yman HEAD to refs/yman/local"),
        "{}",
        stderr(&out)
    );
    assert_eq!(fx.git(&ydir, &["symbolic-ref", "HEAD"]), "refs/yman/local");

    // Behind the ref, with nothing of its own: moved forward, then attached.
    fx.git(&ydir, &["checkout", "-q", "--detach", "HEAD~1"]);
    fx.yman(&fx.a).arg("init").assert().success();
    assert_eq!(fx.git(&ydir, &["symbolic-ref", "HEAD"]), "refs/yman/local");
    assert!(fx.has_task(&fx.a, "2"));
    assert_eq!(fx.git(&ydir, &["status", "--porcelain"]), "");
    fx.yman(&fx.a).args(["add", "Three"]).assert().success();
}

/// A detached HEAD that carries a commit the ref does not have is left for
/// the user: attaching it would let the next snapshot revert the ref.
#[test]
fn init_refuses_to_reattach_over_stray_commits() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    let ydir = fx.a.join(".yman");

    fx.git(&ydir, &["checkout", "-q", "--detach"]);
    fx.git(&ydir, &["commit", "-q", "--allow-empty", "-m", "stray"]);
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out).trim(),
        "error: .yman HEAD has commits or changes not on refs/yman/local; resolve them with yman git, then rerun: yman init"
    );
    assert!(!fx.git_try(&ydir, &["symbolic-ref", "-q", "HEAD"]).0);
}

#[test]
fn random_scheme_round_trip() {
    let fx = Fx::new();
    fx.yman(&fx.a)
        .args(["init", "--id-scheme", "random"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "A one"]).assert().success();
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();

    let ids = ids_in(&fx.a);
    assert_eq!(ids.len(), 2, "{ids:?}");
    for id in &ids {
        assert!(id.starts_with("t-"), "{id}");
        assert_eq!(id.len(), 6, "{id}");
        assert!(id[2..].bytes().all(|b| b.is_ascii_hexdigit()), "{id}");
    }
    assert_ne!(ids[0], ids[1], "random ids must not repeat");

    // Random ids do not collide across clones, so a sync never renumbers.
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    fx.yman(&fx.b).args(["add", "B three"]).assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("renumbered 0"), "{}", stdout(&out));
    assert_eq!(ids_in(&fx.b).len(), 3);

    // The scheme travels in config.toml, so B mints random ids too.
    for id in ids_in(&fx.b) {
        assert!(id.starts_with("t-"), "{id}");
    }
}

#[test]
fn author_scheme_derives_a_prefix_from_the_committer() {
    let fx = Fx::new();
    // No --author: the prefix comes from the initials of user.name ("Test A").
    fx.yman(&fx.a)
        .args(["init", "--id-scheme", "author"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "A one"]).assert().success();
    assert_eq!(ids_in(&fx.a), vec!["ta-1".to_string()]);

    // An explicit prefix wins over the derived one.
    fx.yman(&fx.a)
        .args(["init", "--author", "iv"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    assert!(fx.has_task(&fx.a, "iv-1"));

    // A blank setting means "unset", not "invalid": it falls through to the
    // next source, which here is the initials again.
    fx.git(&fx.a, &["config", "yman.author", "   "]);
    fx.yman(&fx.a).args(["add", "A three"]).assert().success();
    assert!(fx.has_task(&fx.a, "ta-2"));
}

/// A prefix that would break the folder-name grammar is refused at `add`,
/// before anything is written. `init` stores it without complaint, so this is
/// where the user finds out.
#[test]
fn a_dotted_author_prefix_is_rejected() {
    let fx = Fx::new();
    fx.yman(&fx.a)
        .args(["init", "--id-scheme", "author", "--author", "v.i"])
        .assert()
        .success();

    let out = fx.yman(&fx.a).args(["add", "Fix login"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out).trim(),
        "error: author prefix \"v.i\" from yman.author must be letters, digits, \"_\" or \"-\""
    );
    // The id is minted before the folder, so nothing was created.
    assert!(fx.task_dirs(&fx.a).is_empty());
}

#[test]
fn a_bad_author_prefix_names_its_source() {
    let fx = Fx::new();
    fx.yman(&fx.a)
        .args(["init", "--id-scheme", "author"])
        .assert()
        .success();

    // The fixture removes YMAN_AUTHOR; a later `.env` puts it back.
    let out = fx
        .yman(&fx.a)
        .args(["add", "Fix login"])
        .env("YMAN_AUTHOR", "ivan p")
        .output()
        .unwrap();
    assert_eq!(
        stderr(&out).trim(),
        "error: author prefix \"ivan p\" from $YMAN_AUTHOR must be letters, digits, \"_\" or \"-\""
    );

    // Config wins over the environment, and reports itself as the source.
    fx.git(&fx.a, &["config", "yman.author", "a/b"]);
    let out = fx
        .yman(&fx.a)
        .args(["add", "Fix login"])
        .env("YMAN_AUTHOR", "ivan p")
        .output()
        .unwrap();
    assert_eq!(
        stderr(&out).trim(),
        "error: author prefix \"a/b\" from yman.author must be letters, digits, \"_\" or \"-\""
    );
}

/// Task ids present in a clone, in folder-name order.
fn ids_in(clone: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(clone.join(".yman"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.split('.').count() >= 3)
        .collect();
    names.sort();
    names
        .iter()
        .filter_map(|n| n.split('.').nth(1).map(String::from))
        .collect()
}

/// A directory name with a byte that is not UTF-8, inside the fixture's
/// tempdir. `None` when the filesystem refuses such a name.
#[cfg(target_os = "linux")]
fn non_utf8_dir(fx: &Fx) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let dir = fx
        .tmp
        .path()
        .join(std::ffi::OsStr::from_bytes(b"repo-\xff"));
    std::fs::create_dir(&dir).ok()?;
    Some(dir)
}

#[cfg(target_os = "linux")]
#[test]
fn utf8_repository_path_is_refused() {
    let fx = Fx::new();
    let Some(dir) = non_utf8_dir(&fx) else {
        skip("the filesystem refuses a non-UTF-8 directory name");
        return;
    };
    fx.git(&dir, &["init", "-q"]);
    let before = std::fs::read_dir(fx.tmp.path()).unwrap().count();
    for args in [&["ls"][..], &["init"][..]] {
        let out = fx.yman(&dir).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert!(
            stderr(&out).starts_with("error: repository path is not valid UTF-8: "),
            "{args:?}: {}",
            stderr(&out)
        );
    }
    assert_eq!(std::fs::read_dir(fx.tmp.path()).unwrap().count(), before);
    assert!(!dir.join(".yman").exists());
}

/// Characterization: the lossy name does not exist on disk, and `ls` still
/// lists the folder, as broken, instead of skipping it.
#[cfg(target_os = "linux")]
#[test]
fn utf8_task_folder_name_is_listed_as_broken() {
    use std::os::unix::ffi::OsStrExt;
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Cafe"]).assert().success();
    let src = fx.task_dir(&fx.a, "1");
    let dst =
        fx.a.join(".yman")
            .join(std::ffi::OsStr::from_bytes(b"5.9.caf\xff"));
    if std::fs::create_dir(&dst).is_err() {
        skip("the filesystem refuses a non-UTF-8 directory name");
        return;
    }
    for f in ["t.md", "m.yml"] {
        std::fs::copy(src.join(f), dst.join(f)).unwrap();
    }
    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("5.9.caf\u{FFFD}  broken"),
        "{}",
        stdout(&out)
    );
}

/// The id prefix resolves config before the environment; the comment author
/// resolves `$YMAN_ACTOR` first, and the two never leak into each other.
#[test]
fn author_prefix_prefers_config_and_actor_prefers_env() {
    let fx = Fx::new();
    fx.yman(&fx.a)
        .args(["init", "--id-scheme", "author", "--author", "iv"])
        .assert()
        .success();

    fx.yman(&fx.a)
        .args(["add", "A"])
        .env("YMAN_AUTHOR", "ag")
        .env("YMAN_ACTOR", "bot")
        .assert()
        .success();
    assert!(fx.has_task(&fx.a, "iv-1"));

    fx.yman(&fx.a)
        .args(["comment", "iv-1", "-m", "hi"])
        .env("YMAN_AUTHOR", "ag")
        .assert()
        .success();
    let d = std::fs::read_to_string(fx.task_dir(&fx.a, "iv-1").join("d.md")).unwrap();
    assert!(d.contains(" — Test A\n"), "{d}");
    fx.yman(&fx.a)
        .args(["comment", "iv-1", "-m", "again"])
        .env("YMAN_ACTOR", "bot")
        .assert()
        .success();
    let d = std::fs::read_to_string(fx.task_dir(&fx.a, "iv-1").join("d.md")).unwrap();
    assert!(d.contains(" — bot\n"), "{d}");

    fx.git(&fx.a, &["config", "--unset", "yman.author"]);
    fx.yman(&fx.a)
        .args(["add", "B"])
        .env("YMAN_AUTHOR", "ag")
        .assert()
        .success();
    assert!(fx.has_task(&fx.a, "ag-1"));
    fx.yman(&fx.a).args(["add", "C"]).assert().success();
    assert!(fx.has_task(&fx.a, "ta-1"));
}

// --------------------- set, show, ls, tags, plan, autosync and value checks

#[test]
fn set_assignee_links_and_related() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();

    let out = fx
        .yman(&fx.a)
        .args([
            "set",
            "1",
            "--assignee",
            "Ivan",
            "--link",
            "https://example.invalid/issues/12",
            "--relate",
            "2",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("1: assignee - -> Ivan"), "{text}");
    assert!(
        text.contains("1: links +https://example.invalid/issues/12"),
        "{text}"
    );
    assert!(text.contains("1: related +2"), "{text}");

    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(shown.contains("assignee: Ivan"), "{shown}");
    assert!(
        shown.contains("links:    https://example.invalid/issues/12"),
        "{shown}"
    );
    assert!(shown.contains("related:  2"), "{shown}");

    // Removing works, and removing something absent is quietly fine.
    let out = fx
        .yman(&fx.a)
        .args([
            "set",
            "1",
            "--no-assignee",
            "--unlink",
            "https://example.invalid/issues/12",
            "--unrelate",
            "2",
            "--unrelate",
            "999",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("1: assignee Ivan -> -"), "{text}");
    assert!(text.contains("1: related -2"), "{text}");
    assert!(
        !text.contains("999"),
        "removing an absent value is not a change: {text}"
    );

    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(shown.contains("assignee: -"), "{shown}");
    assert!(!shown.contains("links:"), "{shown}");
    assert!(!shown.contains("related:"), "{shown}");
}

/// `set -a` trims like `add -a`, and a blank value means unassigned.
#[test]
fn set_assignee_is_trimmed_and_blank_clears() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let assignee = |fx: &Fx| {
        let yml = fx.read(&fx.task_dir(&fx.a, "1").join("m.yml"));
        yml.lines()
            .find_map(|l| l.strip_prefix("assignee:"))
            .map(|v| v.trim().to_string())
            .filter(|v| v != "null")
    };

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "-a", " bob "])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("1: assignee - -> bob\n"),
        "{}",
        stdout(&out)
    );
    assert_eq!(assignee(&fx).as_deref(), Some("bob"));

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "-a", "  "])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("1: assignee bob -> -"),
        "{}",
        stdout(&out)
    );
    assert_eq!(assignee(&fx), None);

    fx.yman(&fx.a)
        .args(["set", "1", "-a", "bob"])
        .assert()
        .success();
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "-a", "-"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("1: assignee bob -> -"),
        "{}",
        stdout(&out)
    );
    assert_eq!(assignee(&fx), None);

    let out = fx
        .yman(&fx.a)
        .args(["add", "Other", "-a", "-"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let yml = fx.read(&fx.task_dir(&fx.a, "2").join("m.yml"));
    assert!(yml.contains("assignee: null"), "{yml}");
}

/// A blank or `-` `assignee` in `m.yml`, from a hand edit or an older
/// `set -a -`, reads as unassigned.
#[test]
fn a_blank_or_dash_assignee_on_disk_reads_as_unassigned() {
    for raw in ["''", "'   '", "'-'", "-"] {
        let fx = Fx::new();
        fx.yman(&fx.a).arg("init").assert().success();
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
        let path = fx.task_dir(&fx.a, "1").join("m.yml");
        let yml = fx.read(&path);
        assert!(yml.contains("assignee: null"), "{yml}");
        std::fs::write(
            &path,
            yml.replace("assignee: null", &format!("assignee: {raw}")),
        )
        .unwrap();
        fx.git(&fx.a.join(".yman"), &["commit", "-qam", "hand edit"]);

        let out = fx
            .yman(&fx.a)
            .args(["ls", "--assignee", "-"])
            .output()
            .unwrap();
        assert!(
            stdout(&out).contains("Fix login"),
            "{raw}: {}",
            stdout(&out)
        );
        let out = fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap();
        assert!(
            stdout(&out).contains("\"assignee\":null"),
            "{raw}: {}",
            stdout(&out)
        );
        let out = fx.yman(&fx.a).args(["show", "1"]).output().unwrap();
        assert!(
            stdout(&out).contains("assignee: -"),
            "{raw}: {}",
            stdout(&out)
        );
    }
}

/// `--relate` values are trimmed; a blank one or the task's own id is
/// refused before anything is written.
#[test]
fn relate_values_are_trimmed_and_checked() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    fx.yman(&fx.a).args(["add", "Two"]).assert().success();
    let head = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);

    let out = fx
        .yman(&fx.a)
        .args(["add", "Three", "--relate", " "])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("error: related id must not be empty"),
        "{}",
        stderr(&out)
    );
    for flag in ["--relate", "--waits-on"] {
        let out = fx
            .yman(&fx.a)
            .args(["set", "1", flag, "1"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(
            stderr(&out).contains("error: task 1 cannot relate to itself"),
            "{}",
            stderr(&out)
        );
    }
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), head);

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--relate", " 2 "])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("1: related +2\n"), "{}", stdout(&out));
    assert!(!stderr(&out).contains("does not exist"), "{}", stderr(&out));
}

/// Relating to an id nobody here has warns and commits anyway — the other
/// clone that owns it may not have synced yet.
#[test]
fn relating_to_an_unknown_id_warns_but_commits() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--relate", "99"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "warning: task 99 does not exist here; relating anyway"
    );
    assert!(stdout(&out).contains("1: related +99"), "{}", stdout(&out));

    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(shown.contains("related:  99"), "{shown}");

    // An id that is on disk is not warned about, and neither is re-adding one
    // the task already carries.
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--relate", "2", "--relate", "99"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out).trim(), "", "{}", stderr(&out));

    // `add --relate` says the same thing, once per id however often it repeats.
    let out = fx
        .yman(&fx.a)
        .args(["add", "Third", "--relate", "98", "--relate", "98"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "warning: task 98 does not exist here; relating anyway"
    );
}

/// Removing a task takes the references to it with it, in the same commit.
#[test]
fn rm_drops_references_to_the_removed_task() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();
    fx.yman(&fx.a).args(["add", "Third"]).assert().success();

    fx.yman(&fx.a)
        .args(["set", "2", "--relate", "1", "--relate", "3"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["set", "3", "--relate", "1"])
        .assert()
        .success();

    let out = fx.yman(&fx.a).args(["rm", "1", "-f"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "removed 1");
    assert_eq!(
        stderr(&out).trim(),
        "note: dropped 2 reference(s) to 1",
        "{}",
        stderr(&out)
    );

    let two = stdout(&fx.yman(&fx.a).args(["show", "2"]).output().unwrap());
    assert!(two.contains("related:  3"), "{two}");
    assert!(!two.contains(" 1"), "reference to 1 survived: {two}");
    let three = stdout(&fx.yman(&fx.a).args(["show", "3"]).output().unwrap());
    assert!(!three.contains("related:"), "{three}");

    // One commit: the removal and the rewrites are never two observable states.
    let log = fx.git(
        &fx.a.join(".yman"),
        &["log", "--oneline", "-1", "--name-only"],
    );
    assert!(log.contains("task(1): remove"), "{log}");
    assert!(log.contains("5.2.other/m.yml"), "{log}");
    assert!(log.contains("5.3.third/m.yml"), "{log}");

    // Nothing to drop is silent: no task relates to 2.
    let out = fx.yman(&fx.a).args(["rm", "2", "-f"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out).trim(), "", "{}", stderr(&out));
}

/// Removing an open task a blocked task was waiting on frees it exactly as
/// closing it would: the same note, nothing moved. A second open blocker keeps
/// a waiter quiet, and removing an epic frees nothing.
#[test]
fn rm_notes_what_the_removal_freed() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    for args in [
        &["add", "Blocker"][..],                                         // 1
        &["add", "Other blocker"],                                       // 2
        &["add", "Waits on 1", "--waits-on", "1"],                       // 3
        &["add", "Waits on both", "--waits-on", "1", "--waits-on", "2"], // 4
        &["add", "Epic", "-t", "epic"],                                  // 5
        &["add", "Step", "--relate", "5", "-s", "blocked"],              // 6
    ] {
        fx.yman(&fx.a).args(args).assert().success();
    }

    let out = fx.yman(&fx.a).args(["rm", "1", "-f"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "removed 1\n", "stdout stays data");
    assert_eq!(
        stderr(&out),
        "note: dropped 2 reference(s) to 1\n\
         note: 3 no longer waits on anything open: yman move 3 todo\n"
    );
    assert_eq!(fx.status(&fx.a, "3"), "blocked", "a note, not a move");
    assert_eq!(fx.status(&fx.a, "4"), "blocked");

    // An epic is a container: removing it frees its blocked step of nothing.
    let out = fx.yman(&fx.a).args(["rm", "5", "-f"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "note: dropped 1 reference(s) to 5\n");
}

/// `rm` leaves ignored and untracked files where they are and names the
/// folder that outlives the task instead of counting it as unreadable; an
/// empty `f/` or nothing extra leaves no folder and no warning.
#[test]
fn rm_names_what_it_leaves_behind() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    for title in ["One", "Two", "Three", "Four"] {
        fx.yman(&fx.a).args(["add", title]).assert().success();
    }
    let swap = fx.task_dir(&fx.a, "1").join(".t.md.swp");
    fx.write(&swap, "unsaved\n");
    let note = fx.task_dir(&fx.a, "2").join("f/note.txt");
    fx.write(&note, "keep me\n");
    let empty_f = fx.task_dir(&fx.a, "3").join("f");
    std::fs::create_dir_all(&empty_f).unwrap();

    // 4 and 3 leave nothing behind: no warning, no folder.
    for (id, rel) in [("4", "5.4.four"), ("3", "5.3.three")] {
        let out = fx.yman(&fx.a).args(["rm", "-f", id]).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(stdout(&out), format!("removed {id}\n"));
        assert_eq!(stderr(&out), "", "{id}: {}", stderr(&out));
        assert!(!fx.a.join(".yman").join(rel).exists(), "{rel} stayed");
    }

    // 1 and 2 keep their untracked file; the warning names the leftover.
    for (id, rel, path, content) in [
        ("2", "5.2.two", &note, "keep me\n"),
        ("1", "5.1.one", &swap, "unsaved\n"),
    ] {
        let out = fx.yman(&fx.a).args(["rm", "-f", id]).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(stdout(&out), format!("removed {id}\n"));
        let want = format!(
            "warning: {rel} still holds what git does not track, so yman ls lists it as broken; \
             move out what you need and delete {rel} before the next yman sync"
        );
        let err = stderr(&out);
        let lines: Vec<&str> = err.lines().filter(|l| l.contains(rel)).collect();
        assert_eq!(lines, [want.as_str()], "{err}");
        assert_eq!(fx.read(path), content);
        assert!(fx.a.join(".yman").join(rel).exists(), "{rel} did not stay");
    }
}

#[test]
fn set_tags_keep_their_order_and_dedupe() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "auth", "-t", "auth", "-t", "bug"])
        .assert()
        .success();
    let text = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(text.contains("\"tags\":[\"auth\",\"bug\"]"), "{text}");

    // Adding a tag that is already there changes nothing at all.
    let before = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--tag", "auth"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(stdout(&out).trim_end(), "no changes");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), before);

    fx.yman(&fx.a)
        .args(["set", "1", "--tag", "ui", "--untag", "auth"])
        .assert()
        .success();
    let text = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(text.contains("\"tags\":[\"bug\",\"ui\"]"), "{text}");

    let subject = fx.git(&fx.a.join(".yman"), &["log", "--oneline", "-1"]);
    assert!(subject.contains("tags=+ui,-auth"), "{subject}");
}

#[test]
fn set_rejects_an_unknown_status_and_an_empty_title() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--status", "wip"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: unknown status \"wip\"; allowed: todo, doing, done, cancelled"
    );

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--title", "   "])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(stderr(&out).trim(), "error: title must not be empty");

    // A priority outside 0..=9 is a usage error, caught by the parser.
    let out = fx.yman(&fx.a).args(["prio", "1", "10"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));

    // Nothing above touched the task.
    assert_eq!(fx.status(&fx.a, "1"), "todo");
    assert_eq!(fx.title(&fx.a, "1"), "Fix login");
    assert!(fx.a.join(".yman/5.1.fix-login").is_dir());
}

#[test]
fn assignee_flags_conflict() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--assignee", "Ivan", "--no-assignee"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn awkward_field_values_survive_a_rewrite() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    // Values that a naive YAML writer would lose: a colon, a leading `#`, a
    // quote and something that reads as a number. Edge whitespace cannot get
    // here (`-a` is trimmed); `yml::round_trips_awkward_values` covers it.
    fx.yman(&fx.a)
        .args([
            "set",
            "1",
            "--assignee",
            "O'Brien: lead",
            "--tag",
            "5",
            "--tag",
            "#urgent",
            "--link",
            "https://example.com/a#b",
            "--relate",
            "0x1f",
        ])
        .assert()
        .success();

    let json = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(json.contains("O'Brien: lead\""), "{json}");

    // Reading the folder back is what proves the file round-tripped: every
    // command loads `m.yml` before it does anything else.
    let out = fx.yman(&fx.a).args(["show", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    for expected in [
        "O'Brien: lead",
        "5",
        "#urgent",
        "https://example.com/a#b",
        "0x1f",
    ] {
        assert!(text.contains(expected), "{expected} missing from\n{text}");
    }

    // A second write must not drift. It is a real write (the status changes,
    // so a commit lands) and only `status` and `updated` may differ.
    let mpath = fx.a.join(".yman/5.1.fix-login/m.yml");
    let commits = || fx.git(&fx.a.join(".yman"), &["rev-list", "--count", "HEAD"]);
    let before = fx.read(&mpath);
    let count = commits();
    fx.yman(&fx.a)
        .args(["set", "1", "--status", "doing"])
        .assert()
        .success();
    let after = fx.read(&mpath);
    assert_eq!(
        commits().parse::<u32>().unwrap(),
        count.parse::<u32>().unwrap() + 1,
        "the second write did not commit"
    );
    assert!(
        after.lines().any(|l| l == "status: doing"),
        "no `status: doing` in\n{after}"
    );
    let stable = |t: &str| -> Vec<String> {
        t.lines()
            .filter(|l| !l.starts_with("status:") && !l.starts_with("updated:"))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(
        stable(&before),
        stable(&after),
        "an unrelated write drifted m.yml"
    );
}

/// A key this yman does not know — a newer version's field, or one someone
/// added by hand — is carried through a rewrite instead of being eaten.
#[test]
fn hand_added_m_yml_keys_survive_a_rewrite() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    // Spliced in the middle, where an older yman used to drop it.
    let path = fx.a.join(".yman/5.1.fix-login/m.yml");
    let text = fx.read(&path);
    let (head, tail) = text.split_once("links: []\n").unwrap();
    fx.write(&path, &format!("{head}due: 2026-12-01\nlinks: []\n{tail}"));

    fx.yman(&fx.a)
        .args(["set", "1", "--tag", "x"])
        .assert()
        .success();

    let text = fx.read(&path);
    assert!(text.contains("due: 2026-12-01"), "{text}");
    assert!(text.ends_with("due: 2026-12-01\n"), "{text}");

    // And the task is still a task, not a broken folder.
    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    let listing = stdout(&out);
    assert!(listing.contains("Fix login"), "{listing}");
    assert!(!listing.contains('!'), "{listing}");

    // A second rewrite neither drops it nor emits it twice.
    fx.yman(&fx.a)
        .args(["set", "1", "--tag", "y"])
        .assert()
        .success();
    let text = fx.read(&path);
    assert_eq!(text.matches("due: 2026-12-01").count(), 1, "{text}");
    assert!(text.ends_with("due: 2026-12-01\n"), "{text}");
}

/// Every closed status is hidden, not just the last one in the list.
#[test]
fn ls_hides_the_whole_terminal_set() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    for title in ["open one", "closed one", "dropped one"] {
        fx.yman(&fx.a).args(["add", title]).assert().success();
    }
    fx.yman(&fx.a)
        .args(["set", "2", "--status", "done"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["set", "3", "--status", "cancelled"])
        .assert()
        .success();

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    let text = stdout(&out);
    assert!(text.contains("open one"), "{text}");
    assert!(!text.contains("closed one"), "{text}");
    assert!(!text.contains("dropped one"), "{text}");

    let text = stdout(&fx.yman(&fx.a).args(["ls", "-a"]).output().unwrap());
    assert!(
        text.contains("closed one") && text.contains("dropped one"),
        "{text}"
    );

    // Naming a terminal status still includes it, and only it.
    let text = stdout(
        &fx.yman(&fx.a)
            .args(["ls", "-s", "cancelled"])
            .output()
            .unwrap(),
    );
    assert!(text.contains("dropped one"), "{text}");
    assert!(
        !text.contains("closed one") && !text.contains("open one"),
        "{text}"
    );
}

/// A folder one level down is a task like any other, and a broken one is
/// reported with the path that tells you where to look.
#[test]
fn a_broken_folder_in_a_status_dir_is_listed_with_its_path() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "real one"]).assert().success();

    let ydir = fx.a.join(".yman");
    std::fs::create_dir_all(ydir.join("done").join("5.9.hand-made")).unwrap();
    std::fs::write(
        ydir.join("done").join("5.9.hand-made").join("m.yml"),
        "status: done\n",
    )
    .unwrap();
    // No `m.yml` at all: in a status directory it is still a broken task.
    std::fs::create_dir_all(ydir.join("done").join("5.8.bare")).unwrap();

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("done/5.9.hand-made"), "{text}");
    assert!(text.contains("done/5.8.bare"), "{text}");
    assert!(text.contains("cannot read t.md"), "{text}");

    let text = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(
        text.contains("\"id\":\"9\",\"dir\":\"done/5.9.hand-made\""),
        "{text}"
    );

    // And it is findable by id, not invisible.
    let out = fx.yman(&fx.a).args(["show", "9"]).output().unwrap();
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("task 9 is broken: done/5.9.hand-made"),
        "{}",
        stderr(&out)
    );
}

/// A task closed to a different status on each clone is a rename/rename
/// conflict: git keeps both folders, both load, and neither carries a marker.
/// Without the duplicate-id gate `--continue` commits and pushes a task that
/// no later command can touch.
#[test]
fn a_split_close_cannot_be_continued_into_a_duplicate_id() {
    let fx = Fx::new();
    fx.shared(|| {
        // `done` and `cancelled` are both closed statuses.
        fx.v2_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });

    // Each side files the same task under a different status directory.
    let archive = |clone: &std::path::Path, status: &str| {
        let ydir = clone.join(".yman");
        std::fs::create_dir_all(ydir.join(status)).unwrap();
        fx.git(
            &ydir,
            &["mv", "5.1.fix-login", &format!("{status}/5.1.fix-login")],
        );
        fx.git(&ydir, &["commit", "-q", "--no-verify", "-m", "archive"]);
    };
    archive(&fx.a, "done");
    fx.yman(&fx.a).arg("sync").assert().success();
    archive(&fx.b, "cancelled");

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.contains("was closed to two different statuses"),
        "{err}"
    );
    assert!(err.contains("done/5.1.fix-login"), "{err}");
    assert!(err.contains("cancelled/5.1.fix-login"), "{err}");

    // Both folders are on disk, both load, no file has a marker — every other
    // check passes, so only the gate stands between here and a corrupt push.
    assert!(fx.b.join(".yman/done/5.1.fix-login/t.md").exists());
    assert!(fx.b.join(".yman/cancelled/5.1.fix-login/t.md").exists());

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.contains("duplicate task id 1: cancelled/5.1.fix-login, done/5.1.fix-login"),
        "{err}"
    );
    assert!(err.contains("delete one folder"), "{err}");

    // Resolving as instructed finishes the sync.
    std::fs::remove_dir_all(fx.b.join(".yman/cancelled/5.1.fix-login")).unwrap();
    fx.yman(&fx.b)
        .args(["sync", "--continue"])
        .assert()
        .success();
    assert_eq!(fx.task_rel(&fx.b, "1"), "done/5.1.fix-login");
    assert_eq!(fx.git(&fx.b, &["-C", ".yman", "status", "--porcelain"]), "");
}

/// The same split close, made with real `done` and `cancel`, rewrites `status`
/// and `updated` in `m.yml` on both sides, so the kept `m.yml` also carries
/// conflict markers. Deleting one folder is not enough: the survivor's `m.yml`
/// must be settled by hand before `--continue` goes through.
#[test]
fn a_split_close_through_yman_also_leaves_markers_in_m_yml() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v2_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).args(["cancel", "1"]).assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));

    std::fs::remove_dir_all(fx.b.join(".yman/cancelled/5.1.fix-login")).unwrap();
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(stderr(&out).contains("still unmerged"), "{}", stderr(&out));

    // Settle m.yml: keep the first value of every key, drop the markers.
    let m = fx.b.join(".yman/done/5.1.fix-login/m.yml");
    let text = std::fs::read_to_string(&m).unwrap();
    assert!(text.contains("<<<<<<<"), "{text}");
    let mut seen = std::collections::HashSet::new();
    let mut settled = String::new();
    for line in text.lines() {
        if line.starts_with("<<<<<<<") || line.starts_with(">>>>>>>") {
            continue;
        }
        if line.starts_with("=======") {
            continue;
        }
        let key = line.split(':').next().unwrap().to_string();
        if seen.insert(key) {
            settled.push_str(line);
            settled.push('\n');
        }
    }
    std::fs::write(&m, settled).unwrap();
    fx.yman(&fx.b)
        .args(["sync", "--continue"])
        .assert()
        .success();
    assert_eq!(fx.task_rel(&fx.b, "1"), "done/5.1.fix-login");
    assert_eq!(fx.git(&fx.b, &["-C", ".yman", "status", "--porcelain"]), "");
}

/// Commenting on an existing task is not creating one. Both sides adding a
/// `d.md` to the same folder used to look like two people minting the same id,
/// so syncing second renumbered a task that had been published for weeks.
#[test]
fn commenting_on_both_sides_does_not_renumber() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);

    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "from A"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["comment", "1", "-m", "from B"])
        .assert()
        .success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    // The summary always reports a count; it must be zero.
    assert!(stdout(&out).contains("renumbered 0"), "{}", stdout(&out));
    assert!(
        !stdout(&out).contains("(id taken on origin)"),
        "{}",
        stdout(&out)
    );
    assert!(fx.has_task(&fx.b, "1"), "task 1 was renumbered away");
    assert!(!fx.has_task(&fx.b, "2"));

    // And with no renumber in the way, the union merge does its job.
    let shown = stdout(&fx.yman(&fx.b).args(["show", "1"]).output().unwrap());
    assert!(
        shown.contains("from A") && shown.contains("from B"),
        "{shown}"
    );
}
/// Retitling is not creating. A retitle is a `git mv` plus a rewritten first
/// line of a short file, and git scored that rename below its 50% threshold,
/// so the pair read as a delete plus an add: the task looked newly created,
/// its own published id counted as "taken on origin", and sync renumbered it.
#[test]
fn retitling_does_not_renumber() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);

    // B retitles offline; the folder moves and `t.md`'s first line changes.
    fx.yman(&fx.b)
        .args(["set", "1", "--title", "Repair the login flow"])
        .assert()
        .success();
    // Meanwhile origin moves, so B's sync has to merge rather than fast-forward.
    fx.yman(&fx.a)
        .args(["add", "Ship the release"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("renumbered 0"), "{}", stdout(&out));
    assert!(
        !stdout(&out).contains("(id taken on origin)"),
        "{}",
        stdout(&out)
    );
    assert!(fx.has_task(&fx.b, "1"), "task 1 was renumbered away");
    assert_eq!(fx.title(&fx.b, "1"), "Repair the login flow");
    assert_eq!(fx.task_rel(&fx.b, "1"), "5.1.repair-the-login-flow");
    // The task A added in the meantime keeps the id it was published under.
    assert_eq!(fx.title(&fx.b, "2"), "Ship the release");

    // And the retitle survives the round trip back to A.
    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(fx.title(&fx.a, "1"), "Repair the login flow");
}

/// Closing a task moves its folder into the status directory, in the same
/// commit as the status change.
#[test]
fn closing_a_task_archives_its_folder() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let before = fx.git(&fx.a, &["-C", ".yman", "rev-list", "--count", "HEAD"]);
    let out = fx.yman(&fx.a).args(["done", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("1: status todo -> done"),
        "{}",
        stdout(&out)
    );
    assert!(
        stderr(&out).contains("note: task folder is now done/5.1.fix-login"),
        "{}",
        stderr(&out)
    );

    assert_eq!(fx.task_rel(&fx.a, "1"), "done/5.1.fix-login");
    assert_eq!(fx.status(&fx.a, "1"), "done");
    assert!(!fx.a.join(".yman/5.1.fix-login").exists());
    assert_eq!(fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]), "");

    // One commit for the move and the field change together, and the subject
    // is the one the format already pins.
    let after = fx.git(&fx.a, &["-C", ".yman", "rev-list", "--count", "HEAD"]);
    assert_eq!(
        before.parse::<u32>().unwrap() + 1,
        after.parse::<u32>().unwrap()
    );
    let subject = fx.git(&fx.a, &["-C", ".yman", "log", "-1", "--format=%s"]);
    assert_eq!(subject, "task(1): set status=todo->done");

    // `yman path` follows the task.
    let path = stdout(&fx.yman(&fx.a).args(["path", "1"]).output().unwrap());
    assert!(path.trim().ends_with("/.yman/done/5.1.fix-login"), "{path}");

    // And the history survives the rename.
    let log = stdout(&fx.yman(&fx.a).args(["log", "1"]).output().unwrap());
    assert!(log.contains("add \"Fix login\""), "{log}");
}

/// Reopening moves the folder back out and takes the emptied directory away.
#[test]
fn reopening_moves_the_folder_back_and_prunes_the_directory() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();

    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    fx.yman(&fx.a).args(["done", "2"]).assert().success();
    assert!(fx.a.join(".yman/done").is_dir());

    fx.yman(&fx.a)
        .args(["set", "1", "--status", "todo"])
        .assert()
        .success();
    assert_eq!(fx.task_rel(&fx.a, "1"), "5.1.fix-login");
    // Task 2 is still in there, so the directory stays.
    assert!(fx.a.join(".yman/done").is_dir());

    fx.yman(&fx.a)
        .args(["set", "2", "--status", "todo"])
        .assert()
        .success();
    assert!(
        !fx.a.join(".yman/done").exists(),
        "empty status dir left behind"
    );
    assert_eq!(fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]), "");
}

/// A task added straight into a closed status is born in the right place.
#[test]
fn adding_into_a_closed_status_lands_in_the_archive() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    let out = fx
        .yman(&fx.a)
        .args(["add", "Already done", "-s", "cancelled"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("cancelled/5.1.already-done"),
        "{}",
        stdout(&out)
    );
    assert_eq!(fx.task_rel(&fx.a, "1"), "cancelled/5.1.already-done");
    assert_eq!(fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]), "");
}

/// A version 1 repository never archives, whatever the new binary knows.
#[test]
fn version_one_keeps_every_task_flat() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v1_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let out = fx.yman(&fx.a).args(["done", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!stderr(&out).contains("note:"), "{}", stderr(&out));
    assert_eq!(fx.task_rel(&fx.a, "1"), "5.1.fix-login");
}

/// Discussions on an archived task still union-merge. `*/d.md` does not match
/// a path one level deeper, so the pattern had to become `**/d.md`.
#[test]
fn comments_on_an_archived_task_merge_without_conflict() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v2_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
        fx.yman(&fx.a).args(["done", "1"]).assert().success();
    });

    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "from A"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["comment", "1", "-m", "from B"])
        .assert()
        .success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let shown = stdout(&fx.yman(&fx.b).args(["show", "1"]).output().unwrap());
    assert!(
        shown.contains("from A") && shown.contains("from B"),
        "{shown}"
    );
}

/// A task in the wrong place — a hand edit, a resolved merge, or a repository
/// that opted into version 2 with closed tasks already on disk — is put right
/// by setting its status to what it already is.
#[test]
fn setting_a_status_relocates_a_misplaced_task() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v1_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    // Closed under version 1, so it stayed flat.
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    assert_eq!(fx.task_rel(&fx.a, "1"), "5.1.fix-login");

    fx.v2_config(&fx.a);
    // Still listed correctly: m.yml is the source of truth, not the path.
    let text = stdout(&fx.yman(&fx.a).args(["ls", "-a"]).output().unwrap());
    assert!(text.contains("done"), "{text}");

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--status", "done"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("1: folder 5.1.fix-login -> done/5.1.fix-login"),
        "{}",
        stdout(&out)
    );
    assert_eq!(fx.task_rel(&fx.a, "1"), "done/5.1.fix-login");
    assert_eq!(fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]), "");

    // Nothing left to do the second time.
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--status", "done"])
        .output()
        .unwrap();
    assert_eq!(stdout(&out).trim(), "no changes");
}

/// `move` is `set --status` without the flag, and rejects the same values.
#[test]
fn move_is_a_positional_set_status() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let out = fx
        .yman(&fx.a)
        .args(["move", "1", "blocked"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("1: status todo -> blocked"),
        "{}",
        stdout(&out)
    );
    assert_eq!(fx.status(&fx.a, "1"), "blocked");
    // Not a closed status, so it stays at the top level.
    assert_eq!(fx.task_rel(&fx.a, "1"), "5.1.fix-login");

    let out = fx.yman(&fx.a).args(["move", "1", "nope"]).output().unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: unknown status \"nope\"; allowed: todo, doing, blocked, done, cancelled"
    );
}

/// `cancel` needs the config to say which status it means; `init` writes one.
#[test]
fn cancel_works_on_a_fresh_tracker() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "x"]).assert().success();
    let out = fx
        .yman(&fx.a)
        .args(["cancel", "1", "-m", "why"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.task_rel(&fx.a, "1"), "cancelled/5.1.x");
    assert_eq!(
        stdout(&fx.yman(&fx.a).arg("ls").output().unwrap()).trim(),
        ""
    );
    let all = stdout(&fx.yman(&fx.a).args(["ls", "--all"]).output().unwrap());
    assert!(all.contains("cancelled"), "{all}");
    assert!(
        all.lines()
            .any(|l| l.contains("cancelled") && l.split_whitespace().any(|w| w == "x")),
        "{all}"
    );
    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(shown.contains("status: cancelled"), "{shown}");
    assert!(shown.contains("why"), "{shown}");
}

#[test]
fn cancel_uses_the_configured_status() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    // A fresh tracker (version 2) cancels out of the box.
    let out = fx.yman(&fx.a).args(["cancel", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.status(&fx.a, "1"), "cancelled");
    assert_eq!(fx.task_rel(&fx.a, "1"), "cancelled/5.1.fix-login");

    // Version 1 has no cancel status at all, and the error says how to opt in.
    fx.v1_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();
    let out = fx.yman(&fx.a).args(["cancel", "2"]).output().unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: no cancel status configured; version 1 has none: raise version to 2 and set \
         statuses.cancel (see \"Opting in to version 2\" in docs/storage.md)"
    );

    // Version 2 without the role keeps the plain message.
    fx.set_config(
        &fx.a,
        "version = 2\n[ids]\nscheme = \"seq\"\n\
         [statuses]\nlist = [\"todo\", \"doing\", \"done\"]\ndefault = \"todo\"\n",
    );
    let out = fx.yman(&fx.a).args(["cancel", "2"]).output().unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: no cancel status configured; set statuses.cancel in .yman/config.toml"
    );

    // A configured role on a larger list still works.
    fx.v2_config(&fx.a);
    let out = fx.yman(&fx.a).args(["cancel", "2"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.status(&fx.a, "2"), "cancelled");
    assert_eq!(fx.task_rel(&fx.a, "2"), "cancelled/5.2.other");
}

/// `reopen` only applies to a closed task, and says so when it does not.
#[test]
fn reopen_returns_a_closed_task_to_the_default_status() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let out = fx.yman(&fx.a).args(["reopen", "1"]).output().unwrap();
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out).trim(),
        "error: task 1 is not closed (status \"todo\"); closed statuses: done, cancelled"
    );

    fx.yman(&fx.a).args(["cancel", "1"]).assert().success();
    let out = fx.yman(&fx.a).args(["reopen", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("1: status cancelled -> todo"),
        "{}",
        stdout(&out)
    );
    assert_eq!(fx.task_rel(&fx.a, "1"), "5.1.fix-login");
    assert!(!fx.a.join(".yman/cancelled").exists());
}

/// One `add` can carry everything `set` would otherwise add in a second
/// commit; the values are deduplicated like tags.
#[test]
fn add_sets_assignee_links_and_related_in_one_call() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();
    let before = fx.git(&fx.a, &["rev-list", "--count", "refs/yman/local"]);

    let out = fx
        .yman(&fx.a)
        .args([
            "add",
            "Fix login",
            "-a",
            "claude",
            "--link",
            "https://example.invalid/issues/12",
            "--link",
            "https://example.invalid/issues/12",
            "--relate",
            "1",
            "--relate",
            "1",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));

    let meta = fx.read(&fx.task_dir(&fx.a, "2").join("m.yml"));
    assert!(meta.contains("assignee: claude"), "{meta}");
    assert_eq!(
        meta.matches("https://example.invalid/issues/12").count(),
        1,
        "{meta}"
    );
    let related: Vec<&str> = meta
        .split("related:\n")
        .nth(1)
        .unwrap_or("")
        .lines()
        .take_while(|l| l.starts_with("- "))
        .collect();
    assert_eq!(related.len(), 1, "{meta}");
    assert!(related[0].contains('1'), "{meta}");

    let shown = stdout(&fx.yman(&fx.a).args(["show", "2"]).output().unwrap());
    assert!(shown.contains("assignee: claude"), "{shown}");
    assert!(
        shown.contains("links:    https://example.invalid/issues/12"),
        "{shown}"
    );
    assert!(shown.contains("related:  1"), "{shown}");

    let json = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(json.contains("\"assignee\":\"claude\""), "{json}");

    // Only one commit was made for the whole thing.
    let after = fx.git(&fx.a, &["rev-list", "--count", "refs/yman/local"]);
    assert_eq!(
        after.trim().parse::<u32>().unwrap(),
        before.trim().parse::<u32>().unwrap() + 1
    );
}

/// `YMAN_ACTOR` names who a comment or attachment came from without touching
/// who git says committed it.
#[test]
fn comment_and_attach_record_the_actor() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let file = fx.a.join("notes.txt");
    fx.write(&file, "hello\n");

    fx.yman(&fx.a)
        .env("YMAN_ACTOR", "  claude  ")
        .args(["comment", "1", "-m", "on it"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .env("YMAN_ACTOR", "claude")
        .args(["attach", "1", file.to_str().unwrap()])
        .assert()
        .success();

    let d = fx.read(&fx.task_dir(&fx.a, "1").join("d.md"));
    assert!(d.contains(" — claude\n"), "{d}");
    let m = fx.read(&fx.task_dir(&fx.a, "1").join("m.yml"));
    assert!(m.contains("by: claude"), "{m}");
    let committer = fx.git(&fx.a, &["log", "-1", "--format=%an", "refs/yman/local"]);
    assert_eq!(committer.trim(), "Test A");

    // Blank is the same as unset: back to user.name.
    fx.yman(&fx.a)
        .env("YMAN_ACTOR", "   ")
        .args(["comment", "1", "-m", "again"])
        .assert()
        .success();
    let d = fx.read(&fx.task_dir(&fx.a, "1").join("d.md"));
    assert!(d.contains(" — Test A\n"), "{d}");
}

/// `done -m` closes and explains in one commit; a bare `set -m` is a valid
/// change on its own; an empty message is refused like `comment`.
#[test]
fn done_with_message_comments_in_one_commit() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let before = fx.git(&fx.a, &["rev-list", "--count", "refs/yman/local"]);

    let out = fx
        .yman(&fx.a)
        .args(["done", "1", "-m", "fixed in 3f2a"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("1: status todo -> done"), "{text}");
    assert!(text.contains("1: commented"), "{text}");

    let after = fx.git(&fx.a, &["rev-list", "--count", "refs/yman/local"]);
    assert_eq!(
        after.trim().parse::<u32>().unwrap(),
        before.trim().parse::<u32>().unwrap() + 1
    );
    let subject = fx.git(&fx.a, &["log", "-1", "--format=%s", "refs/yman/local"]);
    assert_eq!(subject.trim(), "task(1): set status=todo->done comment");
    let d = fx.read(&fx.task_dir(&fx.a, "1").join("d.md"));
    assert!(d.contains("fixed in 3f2a"), "{d}");

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "-m", "second note"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "1: commented");
    let subject = fx.git(&fx.a, &["log", "-1", "--format=%s", "refs/yman/local"]);
    assert_eq!(subject.trim(), "task(1): set comment");

    let out = fx
        .yman(&fx.a)
        .args(["prio", "1", "3", "-m", "  "])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(stderr(&out).trim(), "error: empty comment");
    // The priority was not applied either: the bail happens before any write.
    // Task is closed, so it sits in the archive at its old priority.
    assert_eq!(fx.task_rel(&fx.a, "1"), "done/5.1.fix-login");
}

/// `list` is `ls` and `close` is `done`, under the names agents guess first:
/// same flags, same output on both streams, same exit code.
#[test]
fn list_and_close_are_aliases_of_ls_and_done() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    for title in ["One", "Two", "Three"] {
        fx.yman(&fx.a).args(["add", title]).assert().success();
    }
    fx.yman(&fx.a).args(["start", "3"]).assert().success();
    let run = |name: &str, rest: &[&str]| {
        let out = fx.yman(&fx.a).arg(name).args(rest).output().unwrap();
        (out.status.code(), stdout(&out), stderr(&out))
    };

    for (rest, code) in [
        (&[][..], 0),
        (&["-s", "doing"][..], 0),
        (&["-s", "nope"][..], 1),
        (&["-l", "-n", "1", "--json"][..], 0),
        (&["--stat"][..], 2),
    ] {
        let ls = run("ls", rest);
        assert_eq!(ls.0, Some(code), "{rest:?}: {ls:?}");
        assert_eq!(run("list", rest), ls, "{rest:?}");
    }

    let count = || {
        let n = fx.git(&fx.a, &["rev-list", "--count", "refs/yman/local"]);
        n.trim().parse::<u32>().unwrap()
    };
    let done = run("done", &["1", "2", "-m", "batch"]);
    assert_eq!(done.0, Some(0), "{done:?}");
    fx.yman(&fx.a).args(["reopen", "1", "2"]).assert().success();
    let before = count();
    assert_eq!(run("close", &["1", "2", "-m", "batch"]), done);
    assert_eq!(count(), before + 2, "one commit per id");

    let missing = run("done", &["99"]);
    assert_eq!(missing.0, Some(4), "{missing:?}");
    assert_eq!(run("close", &["99"]), missing);

    let help = stdout(&fx.yman(&fx.a).arg("--help").output().unwrap());
    for alias in ["[alias: list]", "[alias: close]"] {
        assert!(help.contains(alias), "{alias}: {help}");
    }
}

/// The verbs take several ids: one commit per task, the first failure stops
/// the run with the earlier tasks already committed.
#[test]
fn done_accepts_several_ids() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    for title in ["One", "Two", "Three"] {
        fx.yman(&fx.a).args(["add", title]).assert().success();
    }
    let before = fx.git(&fx.a, &["rev-list", "--count", "refs/yman/local"]);

    let out = fx
        .yman(&fx.a)
        .args(["done", "1", "2", "3", "-m", "batch"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    for id in ["1", "2", "3"] {
        assert!(
            text.contains(&format!("{id}: status todo -> done")),
            "{text}"
        );
        assert!(text.contains(&format!("{id}: commented")), "{text}");
    }
    let after = fx.git(&fx.a, &["rev-list", "--count", "refs/yman/local"]);
    assert_eq!(
        after.trim().parse::<u32>().unwrap(),
        before.trim().parse::<u32>().unwrap() + 3
    );
    let listed = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());
    assert_eq!(listed.trim(), "", "closed tasks are hidden: {listed}");

    // A missing id in the middle: the ones before it are done, the ones
    // after are untouched.
    fx.yman(&fx.a).args(["reopen", "1", "2"]).assert().success();
    let out = fx
        .yman(&fx.a)
        .args(["done", "1", "99", "2"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(
        stderr(&out).trim(),
        "note: task folder is now done/5.1.one\nerror: task 99 not found"
    );
    assert_eq!(stdout(&out).trim(), "1: status todo -> done");
    assert_eq!(fx.status(&fx.a, "1"), "done");
    assert_eq!(fx.status(&fx.a, "2"), "todo");
}

/// `move` and `prio` keep their value last, so the single-id form reads as
/// it always did and the list form is unambiguous to the parser.
#[test]
fn move_and_prio_take_ids_then_value() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    for title in ["One", "Two"] {
        fx.yman(&fx.a).args(["add", title]).assert().success();
    }

    let out = fx
        .yman(&fx.a)
        .args(["move", "1", "2", "doing"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.status(&fx.a, "1"), "doing");
    assert_eq!(fx.status(&fx.a, "2"), "doing");

    let out = fx
        .yman(&fx.a)
        .args(["prio", "1", "2", "3"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("1: priority 5 -> 3"), "{text}");
    assert!(text.contains("2: priority 5 -> 3"), "{text}");

    // Single-id spelling unchanged.
    let out = fx.yman(&fx.a).args(["move", "1", "todo"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "1: status doing -> todo");
}

/// The `ls` filters compose, `--assignee -` is "nobody", and the limit
/// applies after sorting so `-n 1` is the top of the backlog.
#[test]
fn ls_filters_by_text_assignee_priority_and_limit() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args([
            "add",
            "Fix login",
            "-p",
            "2",
            "-a",
            "claude",
            "-m",
            "The OAuth flow breaks",
        ])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["add", "Write docs", "-p", "5"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["add", "Login page copy", "-p", "5", "-a", "ivan"])
        .assert()
        .success();

    let ls = |args: &[&str]| -> Vec<String> {
        let mut full = vec!["ls"];
        full.extend_from_slice(args);
        stdout(&fx.yman(&fx.a).args(&full).output().unwrap())
            .lines()
            .map(|l| l.split_whitespace().nth(1).unwrap().to_string())
            .collect()
    };

    assert_eq!(ls(&["-q", "LOGIN"]), ["1", "3"], "title match, any case");
    assert_eq!(ls(&["-q", "oauth"]), ["1"], "body match");
    assert_eq!(ls(&["--assignee", "claude"]), ["1"]);
    assert_eq!(ls(&["--assignee", "-"]), ["2"]);
    assert_eq!(ls(&["-p", "5"]), ["2", "3"]);
    assert_eq!(ls(&["-n", "1"]), ["1"], "after sorting: priority 2 first");
    assert_eq!(ls(&["-n", "0"]), Vec::<String>::new());
    assert_eq!(ls(&["-q", "login", "-p", "5", "--assignee", "ivan"]), ["3"]);
    assert_eq!(ls(&["-q", "nothing here"]), Vec::<String>::new());
}

/// `show <id>` prints `related by:` — the tasks whose `related` carries this
/// id, in id order, closed ones included — and omits the line when there are
/// none; `--json` always carries `related_by`.
#[test]
fn show_prints_back_references() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Epic"]).assert().success();
    fx.yman(&fx.a)
        .args(["add", "Step one", "--relate", "1"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["add", "Step two", "--relate", "1", "--relate", "2"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["done", "2"]).assert().success();

    let show = |id: &str| stdout(&fx.yman(&fx.a).args(["show", id]).output().unwrap());
    let epic = show("1");
    assert!(epic.contains("\nrelated by: 2, 3\nfolder:"), "{epic}");
    assert!(!epic.contains("\nrelated:  "), "{epic}");
    let two = show("2");
    assert!(two.contains("\nrelated:  1\nrelated by: 3\n"), "{two}");
    let three = show("3");
    assert!(three.contains("\nrelated:  1, 2\nfolder:"), "{three}");
    assert!(!three.contains("related by:"), "{three}");

    let json = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "--json"])
            .output()
            .unwrap(),
    );
    assert!(
        json.contains(r#""related":[],"related_by":["2","3"]"#),
        "{json}"
    );
}

/// `ls --related <id>` keeps the tasks whose own `related` list carries the
/// id — the steps of a plan — and ANDs with the rest; an unknown id is an
/// empty listing, not a warning.
#[test]
fn ls_filters_by_related() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Epic"]).assert().success();
    fx.yman(&fx.a)
        .args(["add", "Step one", "-p", "2", "--relate", "1"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args([
            "add", "Step two", "-p", "4", "--relate", "1", "--relate", "2",
        ])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "Unrelated"]).assert().success();
    fx.yman(&fx.a).args(["done", "2"]).assert().success();

    let ls = |args: &[&str]| -> (Vec<String>, String) {
        let mut full = vec!["ls"];
        full.extend_from_slice(args);
        let out = fx.yman(&fx.a).args(&full).output().unwrap();
        let ids = stdout(&out)
            .lines()
            .map(|l| l.split_whitespace().nth(1).unwrap().to_string())
            .collect();
        (ids, stderr(&out))
    };

    assert_eq!(ls(&["--related", "1"]).0, ["3"], "closed step hidden");
    assert_eq!(
        ls(&["--related", "1", "-a"]).0,
        ["2", "3"],
        "sorted by priority"
    );
    assert_eq!(ls(&["--related", "2", "-s", "todo"]).0, ["3"]);
    assert_eq!(ls(&["--related", "1", "-a", "-n", "1"]).0, ["2"]);
    assert_eq!(ls(&["--related", "1", "-p", "4"]).0, ["3"], "ANDs with -p");
    let (ids, err) = ls(&["--related", "99"]);
    assert_eq!(ids, Vec::<String>::new());
    assert_eq!(err, "", "an unknown id is not a warning");
    let json = stdout(
        &fx.yman(&fx.a)
            .args(["ls", "--related", "1", "--json"])
            .output()
            .unwrap(),
    );
    assert!(json.contains(r#""related":["1","2"]"#), "{json}");
}

/// `ls --related X`, `plan X` and `show X` share one rule: a task whose own
/// `related` names itself (only a hand edit can write that) is not a step of
/// itself.
#[test]
fn a_self_related_task_is_not_its_own_step() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Epic"]).assert().success();
    fx.yman(&fx.a)
        .args(["add", "Step one", "--relate", "1"])
        .assert()
        .success();
    let meta = fx.task_dir(&fx.a, "1").join("m.yml");
    let text = fx.read(&meta).replace("related: []", "related:\n- 1");
    std::fs::write(&meta, text).unwrap();

    let out = |args: &[&str]| stdout(&fx.yman(&fx.a).args(args).output().unwrap());
    let ids = |s: &str| -> Vec<String> {
        s.split(r#""id":""#)
            .skip(1)
            .map(|p| p.split('"').next().unwrap().to_string())
            .collect()
    };
    let ls = out(&["ls", "--related", "1", "--json"]);
    assert!(ls.contains(r#""id":"2""#), "{ls}");
    assert!(!ls.contains(r#""id":"1""#), "{ls}");
    let plan = out(&["plan", "1", "-a", "--json"]);
    let steps = plan.split(r#""steps":"#).nth(1).unwrap();
    assert!(steps.contains(r#""id":"2""#), "{plan}");
    assert!(!steps.contains(r#""id":"1""#), "{plan}");
    assert_eq!(ids(&ls), ids(steps));
    assert_eq!(ids(&ls), ["2"]);
    let show = out(&["show", "1", "--json"]);
    assert!(show.contains(r#""related_by":["2"]"#), "{show}");
}

/// The six keys every task object starts with, and the key sequence that
/// follows them, are the `--json` wire format of `ls`, `show` and `plan`.
#[test]
fn task_json_key_order_is_pinned() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Plain"]).assert().success();
    let out = |args: &[&str]| stdout(&fx.yman(&fx.a).args(args).output().unwrap());

    let ls = out(&["ls", "--json"]);
    assert!(
        ls.contains(r#""title":"Plain","type":"feature","tags":[],"assignee":null,"links":[],"related":[],"created":""#),
        "{ls}"
    );
    assert!(
        ls.contains(r#"Z","closed_at":null,"attachments":0,"comments":0,"dir":"5.1."#),
        "{ls}"
    );
    let show = out(&["show", "1", "--json"]);
    assert!(
        show.contains(r#""assignee":null,"links":[],"related":[],"related_by":[],"created":""#),
        "{show}"
    );
    assert!(
        show.contains(r#"Z","closed_at":null,"dir":"5.1."#),
        "{show}"
    );
    assert!(
        show.contains(
            r#","body":"","attachments":[],"discussion":[],"discussion_total":0,"decisions":0}"#
        ),
        "{show}"
    );
    assert!(
        show.starts_with(
            r#"{"id":"1","priority":5,"status":"todo","title":"Plain","type":"feature","tags":[]"#
        ),
        "{show}"
    );
    let plan = out(&["plan", "1", "--json"]);
    assert!(plan.contains(r#""steps":[]"#), "{plan}");
    fx.yman(&fx.a)
        .args(["add", "Step", "--relate", "1"])
        .assert()
        .success();
    let plan = out(&["plan", "1", "--json"]);
    assert!(
        plan.contains(
            r#""title":"Step","type":"feature","tags":[],"assignee":null,"waits_on":[],"dir":"5.2."#
        ),
        "{plan}"
    );
}

/// Replace every `format_ts` stamp (`2026-12-20T10:11:12Z`, twenty
/// characters) with `<ts>`, so the exact-output checks below do not depend on
/// the clock. Scanned by hand: the crate has no `regex`.
fn mask_ts(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let rest = bytes.get(i..i + 20);
        let stamp = rest.is_some_and(|b| {
            let digits = [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18];
            digits.iter().all(|&k| b[k].is_ascii_digit())
                && b[4] == b'-'
                && b[7] == b'-'
                && b[10] == b'T'
                && b[13] == b':'
                && b[16] == b':'
                && b[19] == b'Z'
        });
        if stamp {
            out.push_str("<ts>");
            i += 20;
        } else {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// The key check for the view-struct slices: one fixture that exercises every
/// value a builder reads — the comment count from `d.md`, a missing
/// attachment, `closed_at`, `related by`, `waits on`, the body the long forms
/// carry — and the exact git-mode output of every command that prints a view.
/// The expected strings were proven against the pre-slice build.
#[test]
fn view_structs_keep_every_printed_value() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    let add = |args: &[&str]| {
        let mut full = vec!["add"];
        full.extend_from_slice(args);
        fx.yman(&fx.a).args(&full).assert().success();
    };
    add(&["Epic", "-t", "epic", "-m", "body line"]);
    add(&["Step one", "--relate", "1", "-t", "ui"]);
    add(&["Step two", "--relate", "1", "--waits-on", "2"]);
    add(&["Closed one", "-t", "ui"]);
    fx.yman(&fx.a).args(["done", "4"]).assert().success();
    for note in ["first note", "second note"] {
        fx.yman(&fx.a)
            .args(["comment", "1", "-m", note])
            .assert()
            .success();
    }

    let shot = fx.tmp.path().join("screenshot.png");
    fx.write(&shot, "not really a png");
    let notes = fx.tmp.path().join("notes.txt");
    fx.write(&notes, "still here");
    for src in [&shot, &notes] {
        fx.yman(&fx.a)
            .args(["attach", "1", src.to_str().unwrap()])
            .assert()
            .success();
    }
    std::fs::remove_file(fx.task_dir(&fx.a, "1").join("f/screenshot.png")).unwrap();

    let run = |args: &[&str]| -> String {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        assert_eq!(stderr(&out), "", "{args:?}");
        mask_ts(&stdout(&out))
    };

    let ls = run(&["ls"]);
    let ls_long = run(&["ls", "-l"]);
    let ls_json = run(&["ls", "-a", "--json"]);
    let show = run(&["show", "1"]);
    let show_trimmed = run(&["show", "1", "-n", "1"]);
    let show_closed = run(&["show", "4"]);
    let show_json = run(&["show", "1", "--json"]);
    let show_two_json = run(&["show", "1", "4", "--json"]);
    let plan = run(&["plan", "1"]);
    let plan_json = run(&["plan", "1", "--json"]);
    let tags = run(&["tags"]);
    let tags_json = run(&["tags", "--json"]);
    let set = run(&["set", "3", "--tag", "api", "--relate", "4"]);
    let set_again = run(&["set", "3", "--tag", "api"]);

    assert_eq!(
        ls,
        r#"5  1  todo     Epic          2  2
5  2  todo     Step one  ui
5  3  blocked  Step two
"#
    );
    assert_eq!(
        ls_long,
        r#"5  1  todo     Epic          2  2
    body line
5  2  todo     Step one  ui
5  3  blocked  Step two
"#
    );
    assert_eq!(
        ls_json,
        r#"[{"id":"1","priority":5,"status":"todo","title":"Epic","type":"epic","tags":[],"assignee":null,"links":[],"related":[],"created":"<ts>","updated":"<ts>","closed_at":null,"attachments":2,"comments":2,"dir":"5.1.epic"},{"id":"2","priority":5,"status":"todo","title":"Step one","type":"feature","tags":["ui"],"assignee":null,"links":[],"related":["1"],"created":"<ts>","updated":"<ts>","closed_at":null,"attachments":0,"comments":0,"dir":"5.2.step-one"},{"id":"3","priority":5,"status":"blocked","title":"Step two","type":"feature","tags":[],"assignee":null,"links":[],"related":["1","2"],"created":"<ts>","updated":"<ts>","closed_at":null,"attachments":0,"comments":0,"dir":"5.3.step-two"},{"id":"4","priority":5,"status":"done","title":"Closed one","type":"feature","tags":["ui"],"assignee":null,"links":[],"related":[],"created":"<ts>","updated":"<ts>","closed_at":"<ts>","attachments":0,"comments":0,"dir":"done/5.4.closed-one"}]
"#
    );
    assert_eq!(
        show,
        r#"1  Epic
priority: 5   status: todo   type: epic   assignee: -   tags: -
created: <ts>   updated: <ts>
related by: 2, 3
folder:   5.1.epic

body line

attachments:
  screenshot.png   (added <ts> by Test A) (missing)
  notes.txt   (added <ts> by Test A)

discussion:
  <ts> — Test A
    first note
  <ts> — Test A
    second note
"#
    );
    assert_eq!(
        show_trimmed,
        r#"1  Epic
priority: 5   status: todo   type: epic   assignee: -   tags: -
created: <ts>   updated: <ts>
related by: 2, 3
folder:   5.1.epic

body line

attachments:
  screenshot.png   (added <ts> by Test A) (missing)
  notes.txt   (added <ts> by Test A)

discussion (last 1 of 2):
  <ts> — Test A
    second note
"#
    );
    assert_eq!(
        show_closed,
        r#"4  Closed one
priority: 5   status: done   type: feature   assignee: -   tags: ui
created: <ts>   updated: <ts>   closed: <ts>
folder:   done/5.4.closed-one
"#
    );
    assert_eq!(
        show_json,
        r#"{"id":"1","priority":5,"status":"todo","title":"Epic","type":"epic","tags":[],"assignee":null,"links":[],"related":[],"related_by":["2","3"],"created":"<ts>","updated":"<ts>","closed_at":null,"dir":"5.1.epic","body":"body line","attachments":[{"name":"screenshot.png","added":"<ts>","by":"Test A","missing":true},{"name":"notes.txt","added":"<ts>","by":"Test A","missing":false}],"discussion":[{"ts":"<ts>","author":"Test A","text":"first note"},{"ts":"<ts>","author":"Test A","text":"second note"}],"discussion_total":2,"decisions":0}
"#
    );
    assert_eq!(
        show_two_json,
        r#"[{"id":"1","priority":5,"status":"todo","title":"Epic","type":"epic","tags":[],"assignee":null,"links":[],"related":[],"related_by":["2","3"],"created":"<ts>","updated":"<ts>","closed_at":null,"dir":"5.1.epic","body":"body line","attachments":[{"name":"screenshot.png","added":"<ts>","by":"Test A","missing":true},{"name":"notes.txt","added":"<ts>","by":"Test A","missing":false}],"discussion":[{"ts":"<ts>","author":"Test A","text":"first note"},{"ts":"<ts>","author":"Test A","text":"second note"}],"discussion_total":2,"decisions":0},{"id":"4","priority":5,"status":"done","title":"Closed one","type":"feature","tags":["ui"],"assignee":null,"links":[],"related":[],"related_by":[],"created":"<ts>","updated":"<ts>","closed_at":"<ts>","dir":"done/5.4.closed-one","body":"","attachments":[],"discussion":[],"discussion_total":0,"decisions":0}]
"#
    );
    assert_eq!(
        plan,
        r#"1  Epic
status: todo   steps: 2   todo 1, blocked 1
5  2  todo     Step one
5  3  blocked  Step two  waits on 2
"#
    );
    assert_eq!(
        plan_json,
        r#"{"id":"1","priority":5,"status":"todo","title":"Epic","counts":{"todo":1,"blocked":1},"steps":[{"id":"2","priority":5,"status":"todo","title":"Step one","type":"feature","tags":["ui"],"assignee":null,"waits_on":[],"dir":"5.2.step-one"},{"id":"3","priority":5,"status":"blocked","title":"Step two","type":"feature","tags":[],"assignee":null,"waits_on":["2"],"dir":"5.3.step-two"}]}
"#
    );
    assert_eq!(
        tags,
        r#"ui  2
"#
    );
    assert_eq!(
        tags_json,
        r#"[{"tag":"ui","tasks":2}]
"#
    );
    assert_eq!(
        set,
        r#"3: tags +api
3: related +4
"#
    );
    assert_eq!(
        set_again,
        r#"no changes
"#
    );
}

/// `ls -l` prints each body indented under its row, blank lines kept blank,
/// and adds `body` to the JSON; without it neither output changes.
#[test]
fn ls_long_prints_the_body() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args([
            "add",
            "Fix login",
            "-p",
            "1",
            "-m",
            "OAuth breaks.\n\nOn Safari.",
        ])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["add", "Write docs", "-p", "2"])
        .assert()
        .success();

    let long = stdout(&fx.yman(&fx.a).args(["ls", "-l"]).output().unwrap());
    let lines: Vec<&str> = long.lines().collect();
    assert_eq!(lines.len(), 5, "{long}");
    assert!(lines[0].starts_with("1  1  todo  Fix login"), "{long}");
    assert_eq!(lines[1..4], ["    OAuth breaks.", "", "    On Safari."]);
    assert!(lines[4].starts_with("2  2  todo  Write docs"), "{long}");

    let short = stdout(&fx.yman(&fx.a).args(["ls"]).output().unwrap());
    assert_eq!(short.lines().count(), 2, "{short}");

    let json = stdout(
        &fx.yman(&fx.a)
            .args(["ls", "-l", "--json"])
            .output()
            .unwrap(),
    );
    assert!(
        json.contains(r#""body":"OAuth breaks.\n\nOn Safari.""#),
        "{json}"
    );
    assert!(json.contains(r#""body":"""#), "{json}");
    let plain = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(!plain.contains("\"body\""), "{plain}");
}

/// `show -n` keeps the newest entries and says how many it dropped; the
/// default output does not change.
#[test]
fn show_limits_the_discussion() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    for n in 1..=3 {
        fx.yman(&fx.a)
            .args(["comment", "1", "-m", &format!("note {n}")])
            .assert()
            .success();
    }

    let full = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(full.contains("\ndiscussion:\n"), "{full}");
    assert!(full.contains("note 1") && full.contains("note 3"), "{full}");

    let last2 = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "-n", "2"])
            .output()
            .unwrap(),
    );
    assert!(last2.contains("\ndiscussion (last 2 of 3):\n"), "{last2}");
    assert!(!last2.contains("note 1"), "{last2}");
    assert!(
        last2.contains("note 2") && last2.contains("note 3"),
        "{last2}"
    );

    let none = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "-n", "0"])
            .output()
            .unwrap(),
    );
    assert!(!none.contains("discussion"), "{none}");

    let big = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "-n", "9"])
            .output()
            .unwrap(),
    );
    assert_eq!(big, full, "a limit above the count changes nothing");
}

/// A body can come from a file or stdin at creation time.
#[test]
fn add_body_from_file_and_stdin() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let src = fx.a.join("body.md");
    fx.write(&src, "From a file.\n\nSecond paragraph.\n");

    fx.yman(&fx.a)
        .args(["add", "Filed", "--body-file", src.to_str().unwrap()])
        .assert()
        .success();
    let md = fx.read(&fx.task_dir(&fx.a, "1").join("t.md"));
    assert_eq!(md, "# Filed\n\nFrom a file.\n\nSecond paragraph.\n");

    fx.yman(&fx.a)
        .args(["add", "Piped", "--body-file", "-"])
        .write_stdin("from stdin\n")
        .assert()
        .success();
    let md = fx.read(&fx.task_dir(&fx.a, "2").join("t.md"));
    assert_eq!(md, "# Piped\n\nfrom stdin\n");

    // `-m` and `--body-file` exclude each other at the parser.
    let out = fx
        .yman(&fx.a)
        .args(["add", "Both", "-m", "x", "--body-file", "-"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

/// `set --body` rewrites t.md in place: no rename, `no changes` on a repeat,
/// and an empty string clears the body.
#[test]
fn set_body_updates_t_md_without_renaming() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-m", "old body"])
        .assert()
        .success();

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--body", "new body\n"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "1: body updated");
    let subject = fx.git(&fx.a, &["log", "-1", "--format=%s", "refs/yman/local"]);
    assert_eq!(subject.trim(), "task(1): set body");
    assert_eq!(fx.task_rel(&fx.a, "1"), "5.1.fix-login");
    let md = fx.read(&fx.task_dir(&fx.a, "1").join("t.md"));
    assert_eq!(md, "# Fix login\n\nnew body\n");

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--body", "new body"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "no changes");

    let src = fx.a.join("body.md");
    fx.write(&src, "filed body\n");
    let out = fx
        .yman(&fx.a)
        .args([
            "set",
            "1",
            "--body-file",
            src.to_str().unwrap(),
            "-m",
            "rewrote",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("1: body updated") && text.contains("1: commented"),
        "{text}"
    );
    let subject = fx.git(&fx.a, &["log", "-1", "--format=%s", "refs/yman/local"]);
    assert_eq!(subject.trim(), "task(1): set body comment");

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--body", ""])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "1: body updated");
    assert_eq!(
        fx.read(&fx.task_dir(&fx.a, "1").join("t.md")),
        "# Fix login\n"
    );
}

/// An unreadable `--body-file` fails before anything is written.
#[test]
fn set_body_file_missing_is_an_error() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let before = fx.git(&fx.a, &["rev-list", "--count", "refs/yman/local"]);

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--body-file", "nope.md", "--priority", "1"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert!(err.starts_with("error: cannot read nope.md: "), "{err}");
    let after = fx.git(&fx.a, &["rev-list", "--count", "refs/yman/local"]);
    assert_eq!(before, after);
    assert_eq!(fx.task_rel(&fx.a, "1"), "5.1.fix-login");
}

/// With no editor configured and no terminal, `edit` refuses instead of
/// leaving `vi` waiting on a pipe. An explicit `$EDITOR` is still honoured.
#[test]
fn edit_without_editor_or_tty_fails_fast() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    for (args, expected) in [
        (
            vec!["edit", "1"],
            "error: no terminal for vi; set $EDITOR, or use yman set 1 --body / --body-file",
        ),
        (
            vec!["comment", "1", "-e"],
            "error: no terminal for vi; set $EDITOR, or use -m",
        ),
        (
            vec!["add", "Another", "-e"],
            "error: no terminal for vi; set $EDITOR, or use -m / --body-file",
        ),
    ] {
        let out = fx
            .yman(&fx.a)
            .env_remove("EDITOR")
            .env_remove("VISUAL")
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert_eq!(stderr(&out).trim(), expected, "{args:?}");
    }
    assert!(!fx.has_task(&fx.a, "2"), "add -e must not create anything");

    // The fixture's EDITOR=true still works on a pipe.
    let out = fx.yman(&fx.a).args(["edit", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "no changes");
}

/// Every command that looks an id up exits 4 on a missing one; a folder that
/// exists but is broken is a repository problem and stays at 1.
#[test]
fn missing_id_exits_4_broken_folder_exits_1() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    for args in [
        vec!["set", "99", "--priority", "1"],
        vec!["path", "99"],
        vec!["comment", "99", "-m", "x"],
        vec!["rm", "99", "-f"],
    ] {
        let out = fx.yman(&fx.a).args(&args).output().unwrap();
        assert_eq!(out.status.code(), Some(4), "{args:?}");
        assert_eq!(stderr(&out).trim(), "error: task 99 not found", "{args:?}");
    }

    fx.write(&fx.task_dir(&fx.a, "1").join("m.yml"), "status: [\n");
    let out = fx.yman(&fx.a).args(["show", "1"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).starts_with("error: task 1 is broken: "),
        "{}",
        stderr(&out)
    );
}

/// `--help` describes every flag and ends by pointing at the guide.
#[test]
fn help_documents_flags_and_points_at_guide() {
    let fx = Fx::new();
    let top = stdout(&fx.yman(&fx.a).arg("--help").output().unwrap());
    assert!(top.contains("Scripts and agents:  yman guide"), "{top}");
    assert!(top.contains("4 no such task"), "{top}");
    assert!(
        top.contains("4 no such task, 5 cloud server down, 6 task taken."),
        "{top}"
    );

    let set = stdout(&fx.yman(&fx.a).args(["set", "--help"]).output().unwrap());
    for (flag, doc) in [
        ("--status <STATUS>", "New status"),
        ("--title <TITLE>", "New title"),
        ("--unrelate <ID>", "Remove a related task id"),
        ("--body-file <PATH>", "Replace the body with a file"),
    ] {
        let line = set.lines().find(|l| l.trim_start().starts_with(flag));
        assert!(
            line.is_some_and(|l| l.contains(doc)),
            "{flag}: {line:?}\n{set}"
        );
    }
    let ls = stdout(&fx.yman(&fx.a).args(["ls", "--help"]).output().unwrap());
    assert!(ls.contains("Print JSON instead of the table"), "{ls}");
}

/// No colour anywhere: clap's help and usage errors stay plain even when the
/// terminal or `CLICOLOR_FORCE` asks for colour.
#[test]
fn help_and_usage_errors_have_no_colour() {
    let fx = Fx::new();
    let help = fx
        .yman(&fx.a)
        .env("CLICOLOR_FORCE", "1")
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(!stdout(&help).contains('\u{1b}'), "{}", stdout(&help));
    let bad = fx
        .yman(&fx.a)
        .env("CLICOLOR_FORCE", "1")
        .args(["ls", "--stat"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(
        stderr(&bad).starts_with("error: unexpected argument '--stat' found"),
        "{}",
        stderr(&bad)
    );
    assert!(!stderr(&bad).contains('\u{1b}'), "{}", stderr(&bad));
}

/// `guide` prints docs/agents.md byte for byte, from a directory that is
/// not a git repository at all.
#[test]
fn guide_needs_no_repository() {
    let fx = Fx::new();
    let nowhere = tempfile::tempdir().unwrap();
    let out = fx.yman(nowhere.path()).arg("guide").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let expected =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/agents.md")).unwrap();
    assert_eq!(stdout(&out), expected);
    assert_eq!(stderr(&out), "");
    assert!(
        expected.contains("\n    5  cloud only: server unreachable or 5xx; "),
        "{expected}"
    );
    assert!(
        expected.contains("\n    6  claim: the task is taken, "),
        "{expected}"
    );
    assert!(expected.lines().count() <= 84, "agents.md must stay short");
}

/// The README and the skill repeat the exit codes and the advice that goes with
/// them, and the repo CLAUDE.md rule moves an exit code on every agent surface;
/// either file losing exit 5, or the advice, fails.
#[test]
fn agent_surfaces_list_exit_5() {
    let row = "| `5` | cloud mode only: the server could not be reached or answered `5xx` |";
    let surfaces: [(&str, &[&str]); 2] = [
        (
            "README.md",
            &[
                "check with `ls` or `show` whether the first try landed.",
                "Git mode never exits 5.",
            ],
        ),
        (
            "skills/yman/SKILL.md",
            &["check with `ls -q` or `show` that the first try did not land."],
        ),
    ];
    for (name, phrases) in surfaces {
        let text =
            std::fs::read_to_string(format!("{}/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(text.contains(row), "{name}");
        assert!(
            text.contains("| `6` | `claim`: the task is taken"),
            "{name}"
        );
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for phrase in phrases {
            assert!(flat.contains(phrase), "{name}: {phrase}");
        }
    }
}

/// The skill is split into `SKILL.md` and four conditional siblings. The
/// file set is fixed, `SKILL.md` links every sibling, each pointer keeps the
/// condition that sends a reader there, the core stays inline, and the moved
/// rules stay in their sibling.
#[test]
fn skill_files_keep_every_rule_reachable() {
    let files = skill_files();
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "SKILL.md",
            "cloud.md",
            "exit-3.md",
            "first-setup.md",
            "plans.md"
        ]
    );
    let text = |name: &str| {
        files
            .iter()
            .find(|(file, _)| file == name)
            .unwrap_or_else(|| panic!("skills/yman lacks {name}"))
            .1
            .as_str()
    };
    let skill = text("SKILL.md");
    let flat_skill = flatten_ws(skill);

    let section = |heading: &str| {
        let body: Vec<&str> = skill
            .lines()
            .skip_while(|line| *line != heading)
            .skip(1)
            .take_while(|line| !line.starts_with("## "))
            .collect();
        assert!(!body.is_empty(), "SKILL.md has no {heading} section body");
        flatten_ws(&body.join("\n"))
    };
    for (sibling, heading) in [
        ("cloud.md", "## Cloud mode"),
        ("exit-3.md", "## Recovering from exit 3"),
        ("first-setup.md", "## If there is no tracker yet"),
        ("plans.md", "## Plans"),
    ] {
        assert!(
            section(heading).contains(&format!("]({sibling})")),
            "{heading} has no link to {sibling}"
        );
    }
    let cloud = section("## Cloud mode");
    for phrase in [".yman.toml", "YMAN_URL", "YMAN_PROJECT"] {
        assert!(
            cloud.contains(phrase),
            "{heading}: {phrase}",
            heading = "## Cloud mode"
        );
    }
    let exit_3 = section("## Recovering from exit 3");
    for phrase in [
        "duplicate task id",
        "still unmerged",
        "the merge is still in progress",
        "holds file(s)",
        "is split",
        "no conflict markers",
        "yman sync --continue",
        "yman sync --abort",
    ] {
        assert!(
            exit_3.contains(phrase),
            "{heading}: {phrase}",
            heading = "## Recovering from exit 3"
        );
    }
    let sync = section("## Syncing around status changes");
    for phrase in [
        "--no-push",
        "unless given `--offline`",
        "pushes (never merges)",
    ] {
        assert!(
            sync.contains(phrase),
            "{heading}: {phrase}",
            heading = "## Syncing around status changes"
        );
    }
    let plans = section("## Plans");
    for phrase in [
        "yman plan <id> -n 3",
        "do not `show` the steps it lists",
        "before creating a plan",
        "closing an epic",
        "no longer waits on anything open",
    ] {
        assert!(
            plans.contains(phrase),
            "{heading}: {phrase}",
            heading = "## Plans"
        );
    }
    let setup = section("## If there is no tracker yet");
    assert!(
        setup.contains(".yman is not initialized; run: yman init"),
        "## If there is no tracker yet lacks the init failure condition"
    );

    for code in 0..=5 {
        let row = format!("| `{code}` |");
        assert!(
            flat_skill.contains(&row),
            "SKILL.md lacks exit table row {row}"
        );
    }

    let moved: [(&str, &[&str]); 4] = [
        (
            "exit-3.md",
            &[
                "duplicate task id <id>: <a>, <b>; delete one folder",
                "they are different tasks, rename one folder to a free id",
                "settle the kept",
                "read the cause first, fix it",
                "to let the removal of task <id> win",
                "Keep one copy in the live folder",
                "yman git checkout --theirs -- <file>",
                "yman git rm <file> to keep a deletion",
            ],
        ),
        (
            "cloud.md",
            &[
                "run `yman git` or edit `.yman/state.md`",
                "`sync` sends nothing and exits 0",
                "no token for <url>; set YMAN_TOKEN or run: yman login",
                "printf %s \"$TOKEN\" | yman login",
                "yman login --logout",
                "prints a short summary and writes nothing",
                "commit that file so every clone",
                "yman inbox read <id>...",
                "refuse with exit 1",
                "built without cloud support",
            ],
        ),
        (
            "first-setup.md",
            &[
                "yman init --remote <url>",
                "a local-only tracker",
                "`init` adopts it",
                "already present means cloud mode",
                "docs/setup.md",
            ],
        ),
        (
            "plans.md",
            &[
                "--type epic",
                "yman add --sections - --relate 30",
                "yman plan 30 -a",
                "`--waits-on <id>` (on `add` or `set`, repeatable)",
                "`blocked` has to be in `statuses.list`",
                "nothing moves by itself",
                "Close the epic last",
                "The link is always `--relate`",
            ],
        ),
    ];
    for (name, phrases) in moved {
        let flat = flatten_ws(text(name));
        for phrase in phrases {
            assert!(flat.contains(phrase), "{name} lacks {phrase}");
        }
    }
}

/// The manual the binary ships, the skill and the README repeat what the
/// binary does: every cloud-only command, every flag the guide names, every
/// `YMAN_*` variable the source reads and every cloud error literal must be
/// documented. Each fact is derived from the binary or the source, so a new
/// command, flag or literal goes red until its docs catch up.
#[test]
fn agent_docs_match_the_binary() {
    let fx = Fx::new();
    let nowhere = tempfile::tempdir().unwrap();
    let top = stdout(&fx.yman(nowhere.path()).arg("--help").output().unwrap());
    let root = env!("CARGO_MANIFEST_DIR");
    let read = |rel: &str| std::fs::read_to_string(format!("{root}/{rel}")).unwrap();

    // Part A: every cloud-only command and fact is on every agent surface.
    let cloud_only: Vec<String> = top
        .lines()
        .skip_while(|l| l.trim_end() != "Commands:")
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .filter(|l| l.trim_end().ends_with("(cloud mode only)"))
        .map(|l| l.split_whitespace().next().unwrap().to_string())
        .collect();
    assert!(cloud_only.contains(&"login".to_string()), "{cloud_only:?}");
    assert!(cloud_only.contains(&"inbox".to_string()), "{cloud_only:?}");

    let skill = flatten_ws(
        &skill_files()
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
            .join("\n\n"),
    );
    let surfaces = [
        ("docs/agents.md", flatten_ws(&read("docs/agents.md"))),
        ("skills/yman/*.md", skill),
        (
            "README.md ### Scripts and agents",
            flatten_ws(&readme_scripts_section(&read("README.md"))),
        ),
    ];
    let tokens = [
        ".yman.toml",
        "YMAN_URL",
        "YMAN_PROJECT",
        "YMAN_TOKEN",
        "init --cloud",
        "--logout",
        "inbox read",
    ];
    for (surface, flat) in &surfaces {
        for token in tokens {
            assert!(flat.contains(token), "{surface} lacks {token}");
        }
        for name in &cloud_only {
            assert!(
                mentions_command(flat, name),
                "{surface} lacks `{name}` or `yman {name}`"
            );
        }
    }
    let help_flat = flatten_ws(&after_help_text(&top));
    for token in [".yman.toml", "YMAN_TOKEN", "init --cloud"] {
        assert!(help_flat.contains(token), "after_help lacks {token}");
    }
    for name in &cloud_only {
        assert!(help_flat.contains(name.as_str()), "after_help lacks {name}");
    }

    // Part B: every flag and `yman <cmd>` the guide names exists in this
    // binary. `git` is skipped: its arguments go to git.
    let mut flags: BTreeSet<String> = help_flags(&top).into_iter().collect();
    let names = help_commands(&top);
    let mut nested = Vec::new();
    for name in &names {
        if name == "git" {
            continue;
        }
        let page = stdout(
            &fx.yman(nowhere.path())
                .args([name.as_str(), "--help"])
                .output()
                .unwrap(),
        );
        flags.extend(help_flags(&page));
        for sub in help_commands(&page) {
            nested.push((name.clone(), sub));
        }
    }
    for (name, sub) in &nested {
        let page = stdout(
            &fx.yman(nowhere.path())
                .args([name.as_str(), sub.as_str(), "--help"])
                .output()
                .unwrap(),
        );
        flags.extend(help_flags(&page));
    }
    let guide = read("docs/agents.md");
    for line in guide.lines() {
        if line.contains("yman git ") || line.contains("git worktree") {
            continue;
        }
        for flag in help_flags(line) {
            assert!(
                flags.contains(&flag),
                "docs/agents.md names {flag}, no help page lists it"
            );
        }
    }
    let mut subs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (name, sub) in &nested {
        subs.entry(name.clone()).or_default().insert(sub.clone());
    }
    for paragraph in guide.split("\n\n") {
        for line in paragraph.lines() {
            if line.starts_with([' ', '\t']) {
                check_yman_words(line, &names, &subs);
            }
        }
        // Pair backticks per paragraph (blank-line separated): a code span
        // may wrap a line break, and a line with one stray backtick must not
        // shift every later span to the text between real spans.
        for span in backtick_spans(paragraph) {
            check_yman_words(span, &names, &subs);
        }
    }

    // Part C: every `YMAN_*` variable the source reads has a setup.md row.
    let mut vars = BTreeSet::new();
    collect_yman_vars(&Path::new(root).join("src"), &mut vars);
    let setup = read("docs/setup.md");
    for name in &vars {
        let row = format!("`{name}`");
        assert!(
            setup
                .lines()
                .any(|l| l.starts_with("| ") && l.contains(&row)),
            "docs/setup.md has no row for {name}"
        );
    }

    // Part D: every cloud error literal is in docs/errors.md, and every
    // `Unreachable::new(format!(...))` message matches a documented span.
    let errors_doc = read("docs/errors.md");
    let errors = flatten_ws(&errors_doc.replace("\\|", "|"));
    let shapes: BTreeSet<String> = backtick_spans(&errors_doc)
        .into_iter()
        .map(placeholder_shape)
        .collect();
    let mut files = vec![Path::new(root).join("src/main.rs")];
    for entry in std::fs::read_dir(Path::new(root).join("src/cloud")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            files.push(path);
        }
    }
    let mut checked = 0;
    let mut formats = 0;
    for path in &files {
        let text = std::fs::read_to_string(path).unwrap();
        let product = product_code(&text);
        for literal in error_literals(product) {
            checked += 1;
            for fragment in literal_fragments(&literal) {
                assert!(
                    errors.contains(&fragment),
                    "{}: literal {literal:?}: {fragment:?} is not in docs/errors.md",
                    path.display()
                );
            }
        }
        for message in format_literals(product, "Unreachable::new(format!(") {
            formats += 1;
            let shape = placeholder_shape(&message);
            assert!(
                shapes.contains(&shape),
                "{}: format! message {message:?} has no docs/errors.md row",
                path.display()
            );
        }
    }
    assert!(checked > 50, "scanned only {checked} cloud error literals");
    assert!(
        formats >= 2,
        "scanned only {formats} cloud format! messages"
    );

    // Part E: the guide's exit table holds every code the binary's own
    // `Exit codes:` line lists, and the code that line calls the merge code
    // says it is git-only. The codes come from the binary, not a hand list.
    let exit_line = top
        .lines()
        .find(|l| l.trim_start().starts_with("Exit codes:"))
        .expect("help has no `Exit codes:` line");
    let codes: Vec<(String, String)> = exit_line
        .split_once(':')
        .expect("exit line has no colon")
        .1
        .split(',')
        .filter_map(|part| {
            let part = part.trim().trim_end_matches('.');
            let code: String = part.chars().take_while(char::is_ascii_digit).collect();
            if code.is_empty() {
                return None;
            }
            let meaning = part[code.len()..].trim().to_string();
            Some((code, meaning))
        })
        .collect();
    assert!(codes.len() >= 6, "parsed exit codes {codes:?}");
    let table = guide_exit_block(&guide);
    for (code, meaning) in &codes {
        let row = table
            .iter()
            .find(|l| {
                let t = l.trim_start();
                let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
                t[digits.len()..].starts_with("  ") && &digits == code
            })
            .unwrap_or_else(|| panic!("docs/agents.md exit table lacks {code}: {meaning}"));
        if meaning.contains("merge") {
            assert!(
                row.contains("git mode only"),
                "docs/agents.md exit {code} row must say git mode only: {row}"
            );
        }
    }
}

/// Collapse every run of whitespace to one space, so a surface can be
/// searched by a phrase that a line break split.
fn flatten_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every markdown file directly in `skills/yman/`, sorted by name, as
/// `(file name, text)`; `SKILL.md` is included.
fn skill_files() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("skills/yman");
    let mut files: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("md"))
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path).unwrap();
            (name, text)
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

/// The lines under the guide's exit-codes heading, up to the next heading.
fn guide_exit_block(guide: &str) -> Vec<&str> {
    let mut lines = guide
        .lines()
        .skip_while(|l| !l.starts_with('#') || !l.to_ascii_lowercase().contains("exit codes"));
    assert!(
        lines.next().is_some(),
        "docs/agents.md has no exit-codes heading"
    );
    lines.take_while(|l| !l.starts_with('#')).collect()
}

/// The README's `### Scripts and agents` section, up to the next heading.
fn readme_scripts_section(text: &str) -> String {
    let mut lines = text.lines().skip_while(|l| *l != "### Scripts and agents");
    assert!(
        lines.next().is_some(),
        "README has no ### Scripts and agents"
    );
    lines
        .take_while(|l| !(l.starts_with("## ") || l.starts_with("### ")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `after_help` block of `yman --help`, from its first line to the end.
fn after_help_text(help: &str) -> String {
    let block: Vec<&str> = help
        .lines()
        .skip_while(|l| !l.starts_with("stdout is data"))
        .collect();
    assert!(!block.is_empty(), "help has no after_help block");
    block.join("\n")
}

/// Does `flat` name the command `name` as `` `name` ``, `` `name ...` `` or
/// `yman name`?
fn mentions_command(flat: &str, name: &str) -> bool {
    let mut from = 0;
    while let Some(at) = flat[from..].find(name) {
        let at = from + at;
        let before = &flat[..at];
        let after = flat[at + name.len()..].chars().next();
        let opening = before.ends_with('`') || before.ends_with("yman ");
        let closing = after.is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        if opening && closing {
            return true;
        }
        from = at + name.len();
    }
    false
}

/// The text between each pair of backticks; an unmatched backtick ends the
/// walk.
fn backtick_spans(text: &str) -> Vec<&str> {
    let mut spans = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('`') else { break };
        spans.push(&after[..end]);
        rest = &after[end + 1..];
    }
    spans
}

/// Every `yman <cmd> [<sub>]` in `text` names a help command, and a word in
/// the subcommand position names a subcommand of it. `git` is skipped: the
/// words after it go to git, not to yman.
fn check_yman_words(text: &str, names: &[String], subs: &BTreeMap<String, BTreeSet<String>>) {
    let mut rest = text;
    while let Some(at) = rest.find("yman ") {
        let after = &rest[at + "yman ".len()..];
        let word: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        assert!(
            word.is_empty() || names.contains(&word),
            "docs/agents.md: `yman {word}` is not a help command"
        );
        if !word.is_empty() && word != "git" {
            let tail = after[word.len()..].trim_start();
            let sub: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            if sub.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                assert!(
                    subs.get(&word).is_some_and(|set| set.contains(&sub)),
                    "docs/agents.md: `yman {word} {sub}` is not a help subcommand"
                );
            }
        }
        rest = after;
    }
}

/// The part of a source file before its test module: the first `#[cfg(test)]`
/// whose next non-blank line opens `mod `. A bare `#[cfg(test)] use` is
/// product code and stays in the scan (see `src/cloud/status.rs`).
fn product_code(text: &str) -> &str {
    let marker = "#[cfg(test)]";
    let mut from = 0;
    while let Some(at) = text[from..].find(marker) {
        let at = from + at;
        let next = text[at + marker.len()..]
            .split('\n')
            .skip(1)
            .map(str::trim)
            .find(|l| !l.is_empty());
        if next.is_some_and(|l| l.starts_with("mod ")) {
            return &text[..at];
        }
        from = at + marker.len();
    }
    text
}

/// The `--flag` tokens a help page or a guide line lists.
fn help_flags(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut flags = Vec::new();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] != b'-' || bytes[i + 1] != b'-' {
            i += 1;
            continue;
        }
        let start = i;
        i += 2;
        if i < bytes.len() && bytes[i].is_ascii_lowercase() {
            while i < bytes.len()
                && (bytes[i].is_ascii_lowercase() || bytes[i].is_ascii_digit() || bytes[i] == b'-')
            {
                i += 1;
            }
            flags.push(text[start..i].to_string());
        }
    }
    flags
}

/// Collect every `"YMAN_*"` string literal under `dir`. Two names are not
/// variables: the unit-test sandbox marker and the file name `sync` looks for.
fn collect_yman_vars(dir: &Path, out: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_yman_vars(&path, out);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let mut rest = text.as_str();
        while let Some(at) = rest.find("\"YMAN_") {
            let after = &rest[at + "\"YMAN_".len()..];
            let suffix: String = after
                .chars()
                .take_while(|c| c.is_ascii_uppercase() || *c == '_')
                .collect();
            if !suffix.is_empty() && after[suffix.len()..].starts_with('"') {
                let name = format!("YMAN_{suffix}");
                if name != "YMAN_UNIT_SANDBOXED" && name != "YMAN_MARKED" {
                    out.insert(name);
                }
            }
            rest = after;
        }
    }
}

/// The string literal argument of every `needle` in `text`, where `needle`
/// ends at the opening parenthesis of a `format!`-like macro.
fn format_literals(text: &str, needle: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(needle) {
        let at = from + at;
        let mut j = at + needle.len();
        while matches!(text.as_bytes().get(j), Some(b) if b.is_ascii_whitespace()) {
            j += 1;
        }
        if let Some((literal, end)) = string_literal_at(text, j) {
            out.push(literal);
            from = end;
        } else {
            from = at + needle.len();
        }
    }
    out
}

/// A message template with every `{...}` and `<...>` placeholder replaced by
/// `{}`, so a `format!` argument and the docs/errors.md span that describes it
/// compare equal.
fn placeholder_shape(text: &str) -> String {
    let mut out = String::new();
    let mut braces = 0u32;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                if braces == 0 {
                    out.push_str("{{");
                }
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                if braces == 0 {
                    out.push_str("}}");
                }
            }
            '{' => {
                if braces == 0 {
                    out.push_str("{}");
                }
                braces += 1;
            }
            '}' => braces = braces.saturating_sub(1),
            '<' if braces == 0 => {
                let name: String = chars
                    .clone()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() && chars.clone().nth(name.len()) == Some('>') {
                    for _ in 0..=name.len() {
                        chars.next();
                    }
                    out.push_str("{}");
                } else {
                    out.push('<');
                }
            }
            c if braces == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Every string literal that starts a `bail!` or `anyhow!` in `text`. A
/// same-file `const NAME: &str = "..."` argument is resolved; any other
/// non-literal argument panics, so a message is never skipped in silence.
///
/// Messages built with `format!` outside the macro are not `bail!`/`anyhow!`
/// literals and this scan does not see them: `Unreachable::new(format!(...))`
/// in `src/cloud/client.rs` and the `Failure::Unreachable` proxy suffix beside
/// it. Part D checks the `Unreachable::new` templates by shape against the
/// backtick spans of `docs/errors.md` (the `cannot reach` and `<url> failed`
/// rows); the proxy suffix is prose in the `cannot reach` row.
fn error_literals(text: &str) -> Vec<String> {
    let consts = string_consts(text);
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let len = if bytes[i..].starts_with(b"bail!(") {
            "bail!(".len()
        } else if bytes[i..].starts_with(b"anyhow!(") {
            "anyhow!(".len()
        } else {
            i += 1;
            continue;
        };
        let boundary = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if boundary {
            let mut j = i + len;
            while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() {
                j += 1;
            }
            if let Some((literal, end)) = string_literal_at(text, j) {
                out.push(literal);
                i = end;
                continue;
            }
            let ident: String = text[j..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let literal = consts.get(&ident).unwrap_or_else(|| {
                panic!(
                    "bail!/anyhow! at byte {i} builds its message from `{ident}`, \
                     not a string literal or a same-file const"
                )
            });
            out.push(literal.clone());
        }
        i += len;
    }
    out
}

/// Same-file `const NAME: &str = "..."` definitions, so a `bail!(NAME)` is
/// scanned rather than skipped.
fn string_consts(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("const ") {
        let at = from + at;
        let boundary = at == 0
            || !(text.as_bytes()[at - 1].is_ascii_alphanumeric()
                || text.as_bytes()[at - 1] == b'_');
        if !boundary {
            from = at + "const ".len();
            continue;
        }
        let name: String = text[at + "const ".len()..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if let Some(eq) = text[at..].find('=') {
            let value = &text[at + eq + 1..];
            let skip = value.len() - value.trim_start().len();
            if !name.is_empty()
                && let Some((literal, _)) = string_literal_at(text, at + eq + 1 + skip)
            {
                out.insert(name, literal);
            }
        }
        from = at + "const ".len();
    }
    out
}

/// The Rust string literal that opens at `start`: `"..."`, `r"..."` or
/// `r#"..."#`.
fn string_literal_at(text: &str, start: usize) -> Option<(String, usize)> {
    match text.as_bytes().get(start) {
        Some(b'"') => rust_literal(text, start),
        Some(b'r') => raw_literal(text, start),
        _ => None,
    }
}

/// Read the Rust string literal that opens at `start`, decoding the escapes a
/// message can hold. A backslash before a newline joins the lines.
fn rust_literal(text: &str, start: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    let mut out = String::new();
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => match *bytes.get(i + 1)? {
                b'"' => {
                    out.push('"');
                    i += 2;
                }
                b'\\' => {
                    out.push('\\');
                    i += 2;
                }
                b'\'' => {
                    out.push('\'');
                    i += 2;
                }
                b'n' => {
                    out.push('\n');
                    i += 2;
                }
                b'r' => {
                    out.push('\r');
                    i += 2;
                }
                b't' => {
                    out.push('\t');
                    i += 2;
                }
                b'0' => {
                    out.push('\0');
                    i += 2;
                }
                b'\n' => {
                    i += 2;
                    while i < bytes.len() && (bytes[i] as char).is_ascii_whitespace() {
                        i += 1;
                    }
                }
                b'u' if bytes.get(i + 2) == Some(&b'{') => {
                    let mut j = i + 3;
                    let mut hex = String::new();
                    while j < bytes.len() && bytes[j] != b'}' {
                        hex.push(bytes[j] as char);
                        j += 1;
                    }
                    if j >= bytes.len() {
                        return None;
                    }
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    i = j + 1;
                }
                b'x' => {
                    let hex = text.get(i + 2..i + 4)?;
                    out.push(char::from_u32(u32::from_str_radix(hex, 16).ok()?)?);
                    i += 4;
                }
                other => {
                    out.push(other as char);
                    i += 2;
                }
            },
            b'"' => return Some((out, i + 1)),
            _ => {
                let ch = text[i..].chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    None
}

/// Read the raw string literal (`r"..."`, `r#"..."#`, ...) that opens at
/// `start`; its content is verbatim, with no escapes.
fn raw_literal(text: &str, start: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    let mut hashes = 0;
    while bytes.get(i) == Some(&b'#') {
        hashes += 1;
        i += 1;
    }
    if bytes.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    let content = i;
    while i < bytes.len() {
        if bytes[i] == b'"' && (0..hashes).all(|k| bytes.get(i + 1 + k) == Some(&b'#')) {
            return Some((text[content..i].to_string(), i + 1 + hashes));
        }
        i += 1;
    }
    None
}

#[test]
fn rust_literal_decodes_escapes() {
    let input = r#""a\nb\tc\\d\"e\u{1F600}""#;
    let (value, end) = rust_literal(input, 0).unwrap();
    assert_eq!(value, "a\nb\tc\\d\"e\u{1F600}");
    assert_eq!(end, input.len());
    let (joined, _) = rust_literal("\"one\\\n  two\"", 0).unwrap();
    assert_eq!(joined, "onetwo");
    assert_eq!(raw_literal(r##"r#"a"b"#"##, 0).unwrap().0, "a\"b");
}

/// The fixed text of a literal, split on `{...}` placeholders (`{{` and `}}`
/// are literal braces) and trimmed of punctuation no message can be searched
/// for on its own.
fn literal_fragments(literal: &str) -> Vec<String> {
    let mut fragments = Vec::new();
    let mut current = String::new();
    let mut depth = 0u32;
    let mut chars = literal.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                if depth == 0 {
                    current.push('{');
                }
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                if depth == 0 {
                    current.push('}');
                }
            }
            '{' => {
                if depth == 0 && !current.is_empty() {
                    fragments.push(std::mem::take(&mut current));
                }
                depth += 1;
            }
            '}' => depth = depth.saturating_sub(1),
            c if depth == 0 => current.push(c),
            _ => {}
        }
    }
    if !current.is_empty() {
        fragments.push(current);
    }
    fragments
        .into_iter()
        .map(|f| {
            f.trim_matches(|c: char| c.is_whitespace() || ":;,.()".contains(c))
                .to_string()
        })
        .filter(|f| f.chars().count() >= 4)
        .collect()
}

/// The subcommands a `--help` page lists under `Commands:`, without `help`.
fn help_commands(help: &str) -> Vec<String> {
    help.lines()
        .skip_while(|l| *l != "Commands:")
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .filter_map(|l| l.split_whitespace().next())
        .filter(|w| *w != "help")
        .map(str::to_string)
        .collect()
}

/// The lines after the first one that trims to `start`, up to the first that
/// trims to `end`; empty when `start` is not there.
fn block<'s>(script: &'s str, start: &str, end: &str) -> Vec<&'s str> {
    script
        .lines()
        .skip_while(|l| l.trim() != start)
        .skip(1)
        .take_while(|l| l.trim() != end)
        .collect()
}

/// Does `script`, a completion script for `shell`, offer `path`'s last word
/// as a subcommand of the words before it, and complete what follows it?
/// Each check is a whole token in the shape that shell's generator writes, so
/// `ls`, `rm` or `set` cannot pass by being a substring of something else,
/// and `tags rm` is told apart from the top-level `rm`.
fn completes(shell: &str, script: &str, path: &[&str]) -> bool {
    let (leaf, parents) = path.split_last().unwrap();
    match shell {
        "bash" => {
            let parent = std::iter::once("yman")
                .chain(parents.iter().copied())
                .collect::<Vec<_>>()
                .join("__subcmd__");
            let offered = block(script, &format!("{parent})"), ";;")
                .first()
                .and_then(|l| l.trim().strip_prefix("opts=\""))
                .is_some_and(|opts| opts.trim_end_matches('"').split(' ').any(|w| w == *leaf));
            let dispatched = script
                .lines()
                .any(|l| l.trim() == format!("{parent},{leaf})"));
            offered && dispatched
        }
        "zsh" => {
            let fname = |p: &[&str]| {
                std::iter::once("_yman")
                    .chain(p.iter().copied())
                    .collect::<Vec<_>>()
                    .join("__subcmd__")
                    + "_commands() {"
            };
            let offered = block(script, &fname(parents), "}")
                .iter()
                .any(|l| l.starts_with(&format!("'{leaf}:")));
            let dispatched = script.lines().any(|l| l == fname(path));
            offered && dispatched
        }
        "fish" => {
            let cond = match parents {
                [] => "\"__fish_yman_needs_command\"".to_string(),
                [p] => format!(
                    "\"__fish_yman_using_subcommand {p}; and not __fish_seen_subcommand_from "
                ),
                _ => unreachable!("one level of nesting"),
            };
            let offered = script.lines().any(|l| {
                l.starts_with(&format!("complete -c yman -n {cond}"))
                    && l.contains(&format!(" -f -a \"{leaf}\" -d '"))
            });
            // A command with subcommands of its own continues its condition
            // with `; and not __fish_seen_subcommand_from ...`.
            let dispatched = match parents {
                [] => format!("complete -c yman -n \"__fish_yman_using_subcommand {leaf}"),
                [p] => format!(
                    "complete -c yman -n \"__fish_yman_using_subcommand {p}; and __fish_seen_subcommand_from {leaf}"
                ),
                _ => unreachable!("one level of nesting"),
            };
            offered
                && script.lines().any(|l| {
                    l.strip_prefix(&dispatched)
                        .is_some_and(|rest| rest.starts_with('"') || rest.starts_with(';'))
                })
        }
        "elvish" => {
            let key = |p: &[&str]| {
                format!(
                    "&'{}'= {{",
                    std::iter::once("yman")
                        .chain(p.iter().copied())
                        .collect::<Vec<_>>()
                        .join(";")
                )
            };
            let offered = block(script, &key(parents), "}")
                .iter()
                .any(|l| l.trim().starts_with(&format!("cand {leaf} '")));
            offered && script.lines().any(|l| l.trim() == key(path))
        }
        "powershell" => {
            let key = |p: &[&str]| {
                format!(
                    "'{}' {{",
                    std::iter::once("yman")
                        .chain(p.iter().copied())
                        .collect::<Vec<_>>()
                        .join(";")
                )
            };
            let offered = block(script, &key(parents), "}").iter().any(|l| {
                l.trim().starts_with(&format!(
                    "[CompletionResult]::new('{leaf}', '{leaf}', [CompletionResultType]::ParameterValue,"
                ))
            });
            offered && script.lines().any(|l| l.trim() == key(path))
        }
        _ => unreachable!("{shell}"),
    }
}

/// `completions` needs no repository, offers every subcommand `--help` lists
/// and the nested ones under `tags`, `hooks` and `state`, each as an exact token of
/// the shell's own syntax, and keeps the hidden `merge-driver` out.
#[test]
fn completions_cover_every_subcommand() {
    let fx = Fx::new();
    let nowhere = tempfile::tempdir().unwrap();
    let help = |args: &[&str]| {
        let out = fx.yman(nowhere.path()).args(args).output().unwrap();
        help_commands(&stdout(&out))
    };
    let top = help(&["--help"]);
    assert!(top.iter().any(|s| s == "completions"), "{top:?}");
    let mut paths: Vec<Vec<String>> = top.iter().map(|s| vec![s.clone()]).collect();
    for (parent, expected) in [
        ("tags", &["rename", "rm"][..]),
        ("hooks", &["install", "remove", "status"][..]),
        ("state", &["set"][..]),
    ] {
        let nested = help(&[parent, "--help"]);
        assert_eq!(nested, expected, "{parent}");
        paths.extend(nested.into_iter().map(|s| vec![parent.to_string(), s]));
    }

    for (shell, head) in [
        ("bash", "_yman() {"),
        ("zsh", "#compdef yman"),
        ("fish", "# Print an optspec"),
        ("elvish", "use builtin;"),
        ("powershell", "using namespace System.Management.Automation"),
    ] {
        let out = fx
            .yman(nowhere.path())
            .args(["completions", shell])
            .output()
            .unwrap();
        assert!(out.status.success(), "{shell}: {}", stderr(&out));
        assert_eq!(stderr(&out), "", "{shell}");
        let script = stdout(&out);
        assert!(script.trim_start().starts_with(head), "{shell}: {script}");
        for path in &paths {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            assert!(completes(shell, &script, &path), "{shell} lacks {path:?}");
        }
        // The check is not vacuous: a name that is no subcommand fails it.
        assert!(!completes(shell, &script, &["nope"]), "{shell}");
        assert!(!completes(shell, &script, &["tags", "install"]), "{shell}");
        assert!(!script.contains("merge-driver"), "{shell}");
    }

    let out = fx
        .yman(nowhere.path())
        .args(["completions", "tcsh"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
}

/// Every flag that takes a file offers file names, `state set --body-file`
/// included.
#[test]
fn file_flags_complete_as_files() {
    let fx = Fx::new();
    let nowhere = tempfile::tempdir().unwrap();
    let out = fx
        .yman(nowhere.path())
        .args(["completions", "zsh"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let script = stdout(&out);
    let lines: Vec<&str> = script
        .lines()
        .filter(|l| l.contains("--body-file=") || l.contains("--sections="))
        .collect();
    assert!(lines.len() >= 4, "{lines:?}");
    for l in &lines {
        assert!(l.contains(":PATH:_files"), "{l}");
    }
}

/// `man` prints yman.1 anywhere; `--dir` writes it and the per-subcommand
/// pages it refers to, without one for the hidden `merge-driver`.
#[test]
fn man_prints_and_writes_pages() {
    let fx = Fx::new();
    let nowhere = tempfile::tempdir().unwrap();
    let out = fx.yman(nowhere.path()).arg("man").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let page = stdout(&out);
    assert!(page.contains(".TH yman 1"), "{page}");
    assert!(page.contains("yman\\-ls(1)"), "{page}");

    let dir = nowhere.path().join("man1");
    let out = fx
        .yman(nowhere.path())
        .args(["man", "--dir"])
        .arg(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    for name in ["yman.1", "yman-ls.1", "yman-tags-rename.1"] {
        assert!(dir.join(name).is_file(), "{name}");
    }
    assert!(!dir.join("yman-merge-driver.1").exists());
}

/// `show --json` is one object: the header fields, the body, the attachments
/// and the discussion, with `-n` trimming the discussion but not the count.
#[test]
fn show_json_carries_the_whole_task() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();
    fx.yman(&fx.a)
        .args([
            "add",
            "Fix login",
            "-m",
            "Body text",
            "-a",
            "claude",
            "-t",
            "ui",
            "--link",
            "https://example.test/1",
            "--relate",
            "1",
        ])
        .assert()
        .success();
    let src = fx.tmp.path().join("screenshot.png");
    fx.write(&src, "not really a png");
    fx.yman(&fx.a)
        .args(["attach", "2", src.to_str().unwrap()])
        .assert()
        .success();
    for n in 1..=2 {
        fx.yman(&fx.a)
            .args(["comment", "2", "-m", &format!("note {n}")])
            .assert()
            .success();
    }

    let text = stdout(
        &fx.yman(&fx.a)
            .args(["show", "2", "--json"])
            .output()
            .unwrap(),
    );
    assert!(
        text.starts_with('{') && text.trim_end().ends_with('}'),
        "{text}"
    );
    assert!(text.contains("\"id\":\"2\""), "{text}");
    assert!(text.contains("\"title\":\"Fix login\""), "{text}");
    assert!(text.contains("\"assignee\":\"claude\""), "{text}");
    assert!(text.contains("\"tags\":[\"ui\"]"), "{text}");
    assert!(
        text.contains("\"links\":[\"https://example.test/1\"]"),
        "{text}"
    );
    assert!(text.contains("\"related\":[\"1\"]"), "{text}");
    assert!(text.contains("\"related_by\":[]"), "{text}");
    assert!(text.contains("\"body\":\"Body text\""), "{text}");
    assert!(text.contains("\"dir\":\"5.2.fix-login\""), "{text}");
    assert!(text.contains("\"name\":\"screenshot.png\""), "{text}");
    assert!(text.contains("\"missing\":false"), "{text}");
    assert!(text.contains("\"text\":\"note 1\""), "{text}");
    assert!(text.contains("\"discussion_total\":2"), "{text}");

    // A task with nothing on it still has every key, as an empty array.
    let bare = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "--json"])
            .output()
            .unwrap(),
    );
    assert!(bare.contains("\"assignee\":null"), "{bare}");
    assert!(bare.contains("\"tags\":[]"), "{bare}");
    assert!(bare.contains("\"links\":[]"), "{bare}");
    assert!(bare.contains("\"related_by\":[\"2\"]"), "{bare}");
    assert!(bare.contains("\"attachments\":[]"), "{bare}");
    assert!(bare.contains("\"discussion\":[]"), "{bare}");
    assert!(bare.contains("\"discussion_total\":0"), "{bare}");

    // `-n` trims the entries; the total still says how many there were.
    let last = stdout(
        &fx.yman(&fx.a)
            .args(["show", "2", "--json", "-n", "1"])
            .output()
            .unwrap(),
    );
    assert!(!last.contains("note 1"), "{last}");
    assert!(last.contains("\"text\":\"note 2\""), "{last}");
    assert!(last.contains("\"discussion_total\":2"), "{last}");

    // An unknown id is still exit 4, and says nothing on stdout.
    let out = fx
        .yman(&fx.a)
        .args(["show", "404", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(stdout(&out), "");
}

/// `ls --json` carries the links and the related ids, so a script does not
/// need a `show` per row.
#[test]
fn ls_json_carries_links_and_related() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();
    fx.yman(&fx.a)
        .args([
            "add",
            "Fix login",
            "--link",
            "https://example.test/1",
            "--relate",
            "1",
        ])
        .assert()
        .success();

    let text = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(
        text.contains("\"assignee\":null,\"links\":[\"https://example.test/1\"],\"related\":[\"1\"],\"created\":"),
        "{text}"
    );
    assert!(text.contains("\"links\":[],\"related\":[],"), "{text}");
}

/// `status --json` reports the same facts as the text form, before and after
/// the remote ref exists.
#[test]
fn status_json_reports_refs_and_counts() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    // `init` publishes the ref but does not fetch it back.
    fx.git(&fx.a, &["update-ref", "-d", "refs/yman/remote"]);
    let text = stdout(&fx.yman(&fx.a).args(["status", "--json"]).output().unwrap());
    assert!(
        text.contains("\"remote\":{\"ref\":\"refs/tasks/main\",\"fetched\":false,\"head\":null,\"ahead\":0,\"behind\":0,\"origin\":true}"),
        "{text}"
    );
    assert!(text.contains("\"refresh\":\"lazy\""), "{text}");
    assert!(text.contains("\"hooks\":false"), "{text}");
    assert!(text.contains("\"worktree\":{\"dirty\":0}"), "{text}");
    assert!(
        text.contains("\"merge\":{\"in_progress\":false,\"unmerged\":[]}"),
        "{text}"
    );
    assert!(
        text.contains(
            "\"tasks\":{\"by_status\":{\"todo\":0,\"doing\":0,\"done\":0,\"cancelled\":0},\"other\":0,\"broken\":0}"
        ),
        "{text}"
    );

    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);
    let text = stdout(&fx.yman(&fx.a).args(["status", "--json"]).output().unwrap());
    assert!(text.contains("\"fetched\":true"), "{text}");
    assert!(text.contains("\"ahead\":1,\"behind\":0"), "{text}");
    assert!(text.contains("\"todo\":1"), "{text}");

    // A dirty worktree is counted, not described.
    fx.write(
        &fx.a.join(".yman/5.1.fix-login/t.md"),
        "# Fix login\n\nedit\n",
    );
    let text = stdout(&fx.yman(&fx.a).args(["status", "--json"]).output().unwrap());
    assert!(text.contains("\"worktree\":{\"dirty\":1}"), "{text}");
}

/// What reading refs off disk buys: a read-only command in a repository that
/// needs no refresh costs one `git` process — the `rev-parse` in `discover`.
/// Everything else it used to ask git is a file it can read itself.
#[test]
#[cfg(unix)]
fn a_read_only_command_spawns_at_most_one_git() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "first task"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();

    assert_eq!(fx.git_spawns(&fx.a, &["ls"]), 1);
    assert_eq!(fx.git_spawns(&fx.a, &["show", "1"]), 1);

    // Packed refs are the other on-disk shape, and no fixture reaches it
    // by default.
    fx.git(&fx.a, &["pack-refs", "--all"]);
    assert_eq!(fx.git_spawns(&fx.a, &["ls"]), 1);
    fx.yman(&fx.a)
        .args(["ls"])
        .assert()
        .success()
        .stdout(predicates::str::contains("first task"));

    // Unpushed work is the other steady state. It costs the one ancestry
    // question that cannot be answered from a ref file, and nothing more:
    // the policy is not consulted for a repository that is not behind.
    fx.yman(&fx.a)
        .args(["add", "second task"])
        .assert()
        .success();
    assert_eq!(fx.git_spawns(&fx.a, &["ls"]), 2);
}

/// A tag is a token: trimmed, lowercased, and refused when it carries the
/// characters that would break the TAGS column or `-t`.
#[test]
fn tags_are_normalized_on_add_and_set() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "UI", "-t", "  ui  ", "-t", "Auth"])
        .assert()
        .success();
    let text = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(text.contains("\"tags\":[\"ui\",\"auth\"]"), "{text}");

    // `--untag` folds the same way, so removing `UI` removes the stored `ui`.
    fx.yman(&fx.a)
        .args(["set", "1", "--untag", "UI", "--tag", "BUG"])
        .assert()
        .success();
    let text = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(text.contains("\"tags\":[\"auth\",\"bug\"]"), "{text}");
}

#[test]
fn add_refuses_a_tag_that_is_empty_or_carries_a_separator() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    let out = fx
        .yman(&fx.a)
        .args(["add", "Fix login", "-t", "  "])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stderr(&out).trim_end(), "error: tag must not be empty");

    for bad in ["a,b", "needs review", "a\u{2069}b"] {
        let out = fx
            .yman(&fx.a)
            .args(["add", "Fix login", "-t", bad])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(
            stderr(&out).trim_end(),
            format!(
                "error: invalid tag \"{}\"; tags must not contain whitespace, \
                 commas or control characters",
                bad.escape_debug()
            )
        );
    }

    // Nothing was minted and nothing was written: the check runs before the
    // id and the folder exist.
    assert!(fx.task_dirs(&fx.a).is_empty(), "{:?}", fx.task_dirs(&fx.a));
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let dirs = fx.task_dirs(&fx.a);
    assert_eq!(
        dirs,
        [std::path::PathBuf::from("5.1.fix-login")],
        "{dirs:?}"
    );
}

#[test]
fn set_refuses_an_invalid_tag_on_either_side() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "ui"])
        .assert()
        .success();
    let before = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);

    for args in [["set", "1", "--tag", "a,b"], ["set", "1", "--untag", "a,b"]] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(
            stderr(&out).contains("invalid tag \"a,b\""),
            "{}",
            stderr(&out)
        );
    }
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), before);
}

/// `-t` folds case on both sides, the way `-q` already does, so a tag written
/// into `m.yml` by hand is still findable.
#[test]
fn ls_matches_tags_case_insensitively() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "ui"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "Add SSO"]).assert().success();

    // A hand edit that yman itself would have refused.
    let meta = fx.a.join(".yman").join("5.2.add-sso").join("m.yml");
    let text = fx.read(&meta).replace("tags: []", "tags:\n- UI");
    std::fs::write(&meta, text).unwrap();

    let out = stdout(&fx.yman(&fx.a).args(["ls", "-t", "UI"]).output().unwrap());
    assert!(out.contains("Fix login"), "{out}");
    assert!(out.contains("Add SSO"), "{out}");

    let out = stdout(&fx.yman(&fx.a).args(["ls", "-t", "ui"]).output().unwrap());
    assert!(out.contains("Fix login"), "{out}");
    assert!(out.contains("Add SSO"), "{out}");

    let out = fx.yman(&fx.a).args(["ls", "-t", "a,b"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("invalid tag \"a,b\""),
        "{}",
        stderr(&out)
    );
}

/// `tags` is an inventory: it counts closed tasks too, folds case, and costs
/// no more `git` than `ls` does.
#[test]
fn tags_lists_every_tag_with_its_task_count() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "ui", "-t", "auth"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["add", "Add SSO", "-t", "ui"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["add", "Ship it", "-t", "ui"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["done", "3"]).assert().success();

    // No header: stdout is a pipe here, as in `ls`.
    let out = stdout(&fx.yman(&fx.a).args(["tags"]).output().unwrap());
    assert_eq!(out, "auth  1\nui    3\n", "{out:?}");

    let out = stdout(&fx.yman(&fx.a).args(["tags", "--json"]).output().unwrap());
    assert_eq!(
        out.trim_end(),
        r#"[{"tag":"auth","tasks":1},{"tag":"ui","tasks":3}]"#
    );
}

#[test]
fn tags_folds_case_and_counts_a_task_once() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    // Both spellings on one task, which yman would never write itself.
    let meta = fx.a.join(".yman").join("5.1.fix-login").join("m.yml");
    let text = fx.read(&meta).replace("tags: []", "tags:\n- UI\n- ui");
    std::fs::write(&meta, text).unwrap();

    let out = stdout(&fx.yman(&fx.a).args(["tags"]).output().unwrap());
    assert_eq!(out, "ui  1\n", "{out:?}");
}

/// Renaming replaces every spelling of the old tag, not just the first.
#[test]
fn tags_rename_replaces_every_folded_match() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "bug"])
        .assert()
        .success();
    let meta = fx.a.join(".yman").join("5.1.fix-login").join("m.yml");
    let text = fx
        .read(&meta)
        .replace("tags:\n- bug", "tags:\n- UI\n- bug\n- ui");
    std::fs::write(&meta, text).unwrap();

    fx.yman(&fx.a)
        .args(["tags", "rename", "ui", "x"])
        .assert()
        .success();
    let json = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(json.contains("\"tags\":[\"x\",\"bug\"]"), "{json}");
}

/// `--json` shapes the listing only; with a subcommand it is refused rather
/// than ignored, and so is `--no-push` next to `--abort`.
#[test]
fn flags_that_would_be_ignored_are_refused() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    for args in [
        &["tags", "--json", "rename", "a", "b"][..],
        &["tags", "--json", "rm", "a", "-f"][..],
        &["sync", "--abort", "--no-push"][..],
    ] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", stderr(&out));
    }
    let out = fx.yman(&fx.a).args(["tags", "--json"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim_end(), "[]");
}

/// An unparsable `d.md` chunk is shown, not counted as a comment.
#[test]
fn raw_discussion_chunks_are_not_comments() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.write(
        &fx.task_dir(&fx.a, "1").join("d.md"),
        "stray text\n\n## 2026-10-05T10:00:00Z — Ann\n\nhi\n",
    );
    let json = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(json.contains("\"comments\":1"), "{json}");
}

#[test]
fn tags_reports_an_unreadable_folder_on_stderr() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "ui"])
        .assert()
        .success();
    std::fs::create_dir(fx.a.join(".yman").join("5.9.broken")).unwrap();

    let out = fx.yman(&fx.a).args(["tags"]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(stdout(&out), "ui  1\n", "{:?}", stdout(&out));
    assert!(
        stderr(&out).contains("warning: skipped 1 unreadable task folder(s): 5.9.broken"),
        "{}",
        stderr(&out)
    );
}

/// The property `a_read_only_command_spawns_at_most_one_git` pins for `ls` and
/// `show`: `tags` prints from the filesystem, so it costs the one `rev-parse`
/// in `discover` and nothing else.
#[test]
#[cfg(unix)]
fn tags_spawns_at_most_one_git() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "ui"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();

    assert_eq!(fx.git_spawns(&fx.a, &["tags"]), 1);
}

/// A rename is one commit for every task it touches, keeps the tag's position,
/// and never leaves a duplicate behind.
#[test]
fn tags_rename_rewrites_every_task_in_one_commit() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "ui", "-t", "bug"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["add", "Add SSO", "-t", "ui", "-t", "auth"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["add", "Ship it", "-t", "other"])
        .assert()
        .success();

    let before = fx.git(&fx.a.join(".yman"), &["rev-list", "--count", "HEAD"]);
    let out = stdout(
        &fx.yman(&fx.a)
            .args(["tags", "rename", "UI", "auth"])
            .output()
            .unwrap(),
    );
    // Task 2 already carried `auth`: the rename is a removal there.
    assert_eq!(out, "1: tags +auth -ui\n2: tags -ui\n", "{out:?}");

    let text = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(text.contains("\"tags\":[\"auth\",\"bug\"]"), "{text}");
    assert!(text.contains("\"tags\":[\"auth\"]"), "{text}");
    assert!(!text.contains("\"ui\""), "{text}");

    let after: usize = fx
        .git(&fx.a.join(".yman"), &["rev-list", "--count", "HEAD"])
        .parse()
        .unwrap();
    assert_eq!(after, before.parse::<usize>().unwrap() + 1, "one commit");
    assert_eq!(
        fx.git(&fx.a.join(".yman"), &["log", "--format=%s", "-1"]),
        "yman: tags rename ui -> auth (2 tasks)"
    );
}

#[test]
fn tags_rename_with_no_match_changes_nothing() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "ui"])
        .assert()
        .success();
    let before = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);

    for args in [
        ["tags", "rename", "nope", "other"],
        // Both sides normalize to `ui`, so there is nothing to do.
        ["tags", "rename", "UI", "ui"],
    ] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(stdout(&out).trim_end(), "no changes", "{args:?}");
    }
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), before);
}

#[test]
fn tags_rm_drops_a_tag_everywhere_and_confirms_first() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "ui", "-t", "bug"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["add", "Add SSO", "-t", "ui"])
        .assert()
        .success();

    // No terminal and no -f: the same refusal `rm` gives.
    let before = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);
    let out = fx.yman(&fx.a).args(["tags", "rm", "ui"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out).trim_end(),
        "error: refusing to remove without -f"
    );
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), before);

    let out = stdout(
        &fx.yman(&fx.a)
            .args(["tags", "rm", "UI", "-f"])
            .output()
            .unwrap(),
    );
    assert_eq!(out, "1: tags -ui\n2: tags -ui\n", "{out:?}");
    assert_eq!(
        fx.git(&fx.a.join(".yman"), &["log", "--format=%s", "-1"]),
        "yman: tags remove ui (2 tasks)"
    );
    let out = stdout(&fx.yman(&fx.a).args(["tags"]).output().unwrap());
    assert_eq!(out, "bug  1\n", "{out:?}");

    // Nothing carries it any more, so there is nothing to confirm either.
    let out = fx.yman(&fx.a).args(["tags", "rm", "ui"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim_end(), "no changes");
}

/// The bare listing is readable during an unresolved merge, like `ls`; the
/// subcommands are mutations and wait for it.
#[test]
fn tags_subcommands_wait_for_an_unresolved_merge() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-t", "ui"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();

    // Both clones retitle task 1, which conflicts in t.md.
    fx.yman(&fx.a)
        .args(["set", "1", "--title", "A wins"])
        .assert()
        .success();
    fx.yman(&fx.b)
        .args(["set", "1", "--title", "B wins"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));

    fx.yman(&fx.b).args(["tags"]).assert().success();
    let out = fx
        .yman(&fx.b)
        .args(["tags", "rm", "ui", "-f"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
}

/// References on both sides of a renumbering merge end up pointing at the task
/// their author meant. The remote side's references name the remote task,
/// which keeps its id; only the renumbering clone's own references can mean
/// the moved task, and those are all in its pre-merge tree.
#[test]
fn collision_renumber_leaves_no_reference_dangling() {
    let fx = Fx::new();
    fx.shared_titles(&["Shared"]);

    // Both mint 2 offline, and on each side a published task and a new one
    // point at that side's own 2.
    for (clone, who) in [(&fx.a, "A"), (&fx.b, "B")] {
        fx.yman(clone)
            .args(["add", &format!("{who} two")])
            .assert()
            .success();
        fx.yman(clone)
            .args(["add", &format!("{who} three"), "--relate", "2"])
            .assert()
            .success();
        fx.yman(clone)
            .args(["set", "1", "--relate", "2"])
            .assert()
            .success();
    }
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("renumbered 2 -> 4"), "{text}");
    assert!(text.contains("renumbered 3 -> 5"), "{text}");
    fx.yman(&fx.a).arg("sync").assert().success();

    for clone in [&fx.a, &fx.b] {
        assert_eq!(fx.title(clone, "2"), "A two");
        assert_eq!(fx.title(clone, "3"), "A three");
        assert_eq!(fx.title(clone, "4"), "B two");
        assert_eq!(fx.title(clone, "5"), "B three");
        let related = |id: &str| {
            let out = fx
                .yman(clone)
                .args(["show", id, "-n", "0"])
                .output()
                .unwrap();
            let text = stdout(&out);
            text.lines()
                .find_map(|l| l.strip_prefix("related:").map(|r| r.trim().to_string()))
                .unwrap_or_default()
        };
        assert_eq!(related("3"), "2", "A's new task keeps A's 2");
        assert_eq!(related("5"), "4", "B's new task follows B's 2");
        assert_eq!(related("1"), "2, 4", "the shared task keeps both");
    }
}

/// The second round of a sync whose first round merged but did not push:
/// `LOCAL` is now a merge commit that already carries the remote side's
/// references, and a closed task holds one of the local ones. Each id is
/// renumbered at most once per round and every reference still lands.
#[test]
fn second_round_renumber_leaves_no_reference_dangling() {
    let fx = Fx::new();
    fx.shared_titles(&["Shared"]);

    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    fx.yman(&fx.a)
        .args(["set", "1", "--relate", "2"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();

    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b)
        .args(["add", "B three", "--relate", "2"])
        .assert()
        .success();
    fx.yman(&fx.b).args(["done", "3"]).assert().success();
    let out = fx.yman(&fx.b).args(["sync", "--no-push"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("renumbered 2 -> 4"),
        "{}",
        stdout(&out)
    );

    // A mints the ids B just moved to, and points at one of them.
    fx.yman(&fx.a).args(["add", "A three"]).assert().success();
    fx.yman(&fx.a)
        .args(["add", "A four", "--relate", "3"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("renumbered 3 -> 5"), "{text}");
    assert!(text.contains("renumbered 4 -> 6"), "{text}");
    fx.yman(&fx.a).arg("sync").assert().success();

    for clone in [&fx.a, &fx.b] {
        assert_eq!(fx.title(clone, "2"), "A two");
        assert_eq!(fx.title(clone, "3"), "A three");
        assert_eq!(fx.title(clone, "4"), "A four");
        assert_eq!(fx.title(clone, "5"), "B three");
        assert_eq!(fx.title(clone, "6"), "B two");
        let related = |id: &str| {
            let out = fx
                .yman(clone)
                .args(["show", id, "-n", "0"])
                .output()
                .unwrap();
            let text = stdout(&out);
            text.lines()
                .find_map(|l| l.strip_prefix("related:").map(|r| r.trim().to_string()))
                .unwrap_or_default()
        };
        assert_eq!(related("1"), "2");
        assert_eq!(related("4"), "3", "A's reference arriving in the merge");
        assert_eq!(related("5"), "6", "B's closed task, moved twice");
    }
}

/// The first comment on a task creates its `d.md`. When another clone has
/// retitled the task meanwhile, that file was added under a folder name that
/// no longer exists, and git's default for a file added inside a renamed
/// directory is to stop and ask. It belongs in the new folder, so it goes
/// there, on whichever side the retitle happened.
#[test]
fn retitle_and_first_comment_merge() {
    for retitler in ["a", "b"] {
        let fx = Fx::new();
        fx.shared_titles(&["Fix login"]);

        let (mover, other) = if retitler == "a" {
            (&fx.a, &fx.b)
        } else {
            (&fx.b, &fx.a)
        };
        fx.yman(mover)
            .args(["set", "1", "--title", "Repair login"])
            .assert()
            .success();
        fx.yman(other)
            .args(["comment", "1", "-m", "late note"])
            .assert()
            .success();
        fx.yman(&fx.a).arg("sync").assert().success();
        let out = fx.yman(&fx.b).arg("sync").output().unwrap();
        assert!(
            out.status.success(),
            "retitle on {retitler}: {}",
            stderr(&out)
        );
        fx.yman(&fx.a).arg("sync").assert().success();

        for clone in [&fx.a, &fx.b] {
            assert_eq!(fx.task_dirs(clone).len(), 1, "retitle on {retitler}");
            assert_eq!(fx.task_rel(clone, "1"), "5.1.repair-login");
            let shown = stdout(&fx.yman(clone).args(["show", "1"]).output().unwrap());
            assert!(shown.contains("late note"), "{shown}");
        }
    }
}

/// An attachment added against the old folder is `f/<name>`, one level down,
/// and git leaves it behind under the old name even when told to follow
/// directory renames — the merge succeeds with the task split in two. Sync
/// moves it into the folder that carries the task, retitled or closed. The
/// close case runs on a version 2 config so `done` really moves the folder.
#[test]
fn moved_folder_and_attachment_merge() {
    for verb in ["retitle", "close"] {
        let fx = Fx::new();
        fx.yman(&fx.a).arg("init").assert().success();
        if verb == "close" {
            fx.v2_config(&fx.a);
        }
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
        fx.yman(&fx.a).arg("sync").assert().success();
        fx.yman(&fx.b).arg("init").assert().success();

        let args: &[&str] = match verb {
            "retitle" => &["set", "1", "--title", "Repair login"],
            _ => &["done", "1"],
        };
        fx.yman(&fx.a).args(args).assert().success();
        let src = fx.b.join("trace.txt");
        fx.write(&src, "trace\n");
        fx.yman(&fx.b)
            .args(["attach", "1", src.to_str().unwrap()])
            .assert()
            .success();
        fx.yman(&fx.a).arg("sync").assert().success();
        let out = fx.yman(&fx.b).arg("sync").output().unwrap();
        assert!(out.status.success(), "{verb}: {}", stderr(&out));
        let note = match verb {
            "retitle" => "note: moved 1 file(s) left under 5.1.fix-login into 5.1.repair-login\n",
            _ => "note: moved 1 file(s) left under 5.1.fix-login into done/5.1.fix-login\n",
        };
        let rel = match verb {
            "retitle" => "5.1.repair-login",
            _ => "done/5.1.fix-login",
        };
        assert_eq!(stderr(&out), note, "{verb}");
        fx.yman(&fx.a).arg("sync").assert().success();

        for clone in [&fx.a, &fx.b] {
            assert_eq!(fx.task_dirs(clone).len(), 1, "{verb}");
            assert_eq!(fx.task_rel(clone, "1"), rel, "{verb}");
            assert!(!clone.join(".yman/5.1.fix-login").exists(), "{verb}");
            if verb == "close" {
                assert_eq!(fx.status(clone, "1"), "done");
            }
            assert_eq!(
                fx.git(
                    clone,
                    &["-C", ".yman", "ls-files", "--", &format!("{rel}/f")]
                ),
                format!("{rel}/f/trace.txt"),
                "{verb}"
            );
            let dir = fx.task_dir(clone, "1");
            assert_eq!(fx.read(&dir.join("f").join("trace.txt")), "trace\n");
            let shown = stdout(&fx.yman(clone).args(["show", "1"]).output().unwrap());
            assert!(
                shown.contains("trace.txt") && !shown.contains("(missing)"),
                "{shown}"
            );
            assert_eq!(fx.git(clone, &["-C", ".yman", "status", "--porcelain"]), "");
        }
    }
}

/// A retitle on one side and an attachment on the other leave the attachment
/// under the old folder. When an unrelated conflict stops the same merge, both
/// folders are on disk while the conflict is reported, and that is not a task
/// closed to two statuses: only one of them carries the task, and neither is
/// under a closed status. The split-close note would point at a fix that does
/// not apply.
#[test]
fn a_retitle_remnant_in_a_stopped_merge_is_not_a_split_close() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login", "Other"]);

    fx.yman(&fx.a)
        .args(["set", "1", "--title", "Repair login"])
        .assert()
        .success();
    let src = fx.b.join("trace.txt");
    fx.write(&src, "trace\n");
    fx.yman(&fx.b)
        .args(["attach", "1", src.to_str().unwrap()])
        .assert()
        .success();
    // Task 2's body is edited both ways, so the merge stops.
    for (clone, body) in [(&fx.a, "from A"), (&fx.b, "from B")] {
        fx.write(
            &clone.join(".yman/5.2.other/t.md"),
            &format!("# Other\n\n{body}\n"),
        );
    }
    fx.yman(&fx.a).arg("sync").assert().success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(err.contains("5.2.other/t.md"), "{err}");
    assert!(!err.contains("closed to two different statuses"), "{err}");
    // The remnant is still there while the merge is stopped.
    assert!(fx.b.join(".yman/5.1.fix-login/f/trace.txt").exists());

    fx.write(&fx.b.join(".yman/5.2.other/t.md"), "# Other\n\nfrom both\n");
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.task_dirs(&fx.b).len(), 2);
    assert_eq!(
        fx.read(&fx.b.join(".yman/5.1.repair-login/f/trace.txt")),
        "trace\n"
    );
}

/// What origin holds for the task ref, read straight off the bare remote.
fn origin_tasks(fx: &Fx) -> String {
    fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"])
}

/// `yman.autosync = push` publishes each change as it is made; the push is
/// reported on stderr, so stdout is the command's own.
#[test]
fn autosync_push_publishes_each_change() {
    let fx = Fx::new();
    let out = fx
        .yman(&fx.a)
        .args(["init", "--autosync", "push"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.git(&fx.a, &["config", "yman.autosync"]), "push");

    let out = fx.yman(&fx.a).args(["add", "Fix login"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).starts_with("added 1  "), "{}", stdout(&out));
    assert!(!stdout(&out).contains("pushed"), "{}", stdout(&out));
    assert_eq!(stderr(&out).trim(), "note: pushed 1 task commit(s)");
    assert_eq!(
        origin_tasks(&fx),
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"])
    );

    // A change that commits nothing has nothing to push and says nothing.
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--priority", "5"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");

    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(
        text.contains("(refresh: lazy, autosync: push, hooks: not installed)"),
        "{text}"
    );
    assert!(text.contains("ahead 0, behind 0"), "{text}");
    let text = stdout(&fx.yman(&fx.a).args(["status", "--json"]).output().unwrap());
    assert!(text.contains("\"autosync\":\"push\""), "{text}");
}

/// A command that committed and then failed still publishes, and keeps
/// the failure's exit code.
#[test]
fn autosync_publishes_the_part_a_failed_command_committed() {
    let fx = Fx::new();
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    fx.git(&fx.a, &["config", "yman.autosync", "push"]);
    let out = fx.yman(&fx.a).args(["add", "One"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));

    let out = fx.yman(&fx.a).args(["done", "1", "99"]).output().unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(err.contains("note: pushed 1 task commit(s)\n"), "{err}");
    assert!(err.ends_with("error: task 99 not found\n"), "{err}");
    assert_eq!(
        fx.git(&fx.remote, &["rev-parse", "refs/tasks/main"]),
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"])
    );
    assert_eq!(fx.status(&fx.a, "1"), "done");

    // Control: nothing committed, nothing pushed.
    let out = fx.yman(&fx.a).args(["done", "99"]).output().unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert!(!stderr(&out).contains("pushed"), "{}", stderr(&out));
}

/// Unset means off: changes stay local until `yman sync`.
#[test]
fn autosync_is_off_by_default() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let before = origin_tasks(&fx);

    let out = fx.yman(&fx.a).args(["add", "Fix login"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert_eq!(origin_tasks(&fx), before);

    let text = stdout(&fx.yman(&fx.a).args(["status", "--json"]).output().unwrap());
    assert!(text.contains("\"autosync\":\"off\""), "{text}");
}

/// When origin has moved, autosync does not merge: the change stays
/// committed, the command succeeds, and the user is pointed at `yman sync`.
#[test]
fn autosync_never_merges_when_origin_moved() {
    let fx = Fx::new();
    fx.yman(&fx.a)
        .args(["init", "--autosync", "push"])
        .assert()
        .success();
    fx.yman(&fx.b).arg("init").assert().success();
    fx.yman(&fx.b).args(["add", "From B"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    let theirs = origin_tasks(&fx);

    let out = fx.yman(&fx.a).args(["add", "From A"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim(),
        "warning: origin has new task commits; run: yman sync"
    );
    assert_eq!(origin_tasks(&fx), theirs);
    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(!text.contains("merge:"), "{text}");

    // The ordinary sync then settles it.
    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(
        origin_tasks(&fx),
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"])
    );
}

/// A local-only tracker has nowhere to push; autosync stays quiet.
#[test]
fn autosync_without_an_origin_is_silent() {
    let fx = Fx::new();
    fx.git(&fx.a, &["remote", "remove", "origin"]);
    fx.yman(&fx.a)
        .args(["init", "--autosync", "push"])
        .assert()
        .success();

    let out = fx.yman(&fx.a).args(["add", "Fix login"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
}

/// `plan <id>` prints the task, a per-status count over every step, and the
/// open steps sorted like `ls`; a blocked step names what it still waits on,
/// never the epic it belongs to. `-a`, `-n`, `-l` and `--json` behave as on
/// `ls`, and an unknown id is exit 4.
#[test]
fn plan_prints_progress_and_open_steps() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    let add = |args: &[&str]| {
        let mut full = vec!["add"];
        full.extend_from_slice(args);
        fx.yman(&fx.a).args(&full).assert().success();
    };
    add(&["Epic", "-t", "epic"]);
    add(&["Step one", "-p", "3", "--relate", "1"]);
    add(&["Step two", "-p", "2", "--relate", "1", "-m", "body two"]);
    add(&[
        "Step three",
        "-p",
        "3",
        "--relate",
        "1",
        "--relate",
        "3",
        "-s",
        "blocked",
    ]);
    add(&["Step four", "--relate", "1"]);
    add(&["Unrelated"]);
    fx.yman(&fx.a).args(["done", "5"]).assert().success();

    let plan = |args: &[&str]| -> String {
        let mut full = vec!["plan"];
        full.extend_from_slice(args);
        let out = fx.yman(&fx.a).args(&full).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(stderr(&out), "");
        stdout(&out)
    };
    assert_eq!(
        plan(&["1"]),
        "1  Epic\n\
         status: todo   steps: 4   todo 2, blocked 1, done 1\n\
         2  3  todo     Step two\n\
         3  2  todo     Step one\n\
         3  4  blocked  Step three  waits on 3\n"
    );
    let all = plan(&["1", "-a"]);
    assert!(all.ends_with("\n5  5  done     Step four\n"), "{all}");
    assert_eq!(
        plan(&["1", "-n", "1", "-l"]),
        "1  Epic\n\
         status: todo   steps: 4   todo 2, blocked 1, done 1\n\
         2  3  todo  Step two\n    body two\n"
    );
    assert_eq!(plan(&["6"]), "6  Unrelated\nstatus: todo   steps: 0\n");

    let json = plan(&["1", "--json"]);
    assert!(
        json.starts_with(
            r#"{"id":"1","priority":5,"status":"todo","title":"Epic","counts":{"todo":2,"blocked":1,"done":1},"steps":[{"id":"3","#
        ),
        "{json}"
    );
    assert!(
        json.contains(
            r#""title":"Step two","type":"feature","tags":[],"assignee":null,"waits_on":[],"dir":"#
        ),
        "{json}"
    );
    assert!(
        json.contains(
            r#""title":"Step three","type":"feature","tags":[],"assignee":null,"waits_on":["3"],"#
        ),
        "{json}"
    );
    assert!(!json.contains("Step four"), "{json}");
    assert!(!json.contains(r#""body""#), "{json}");
    assert!(plan(&["1", "--json", "-l"]).contains(r#""body":"body two""#));
    assert!(plan(&["6", "--json"]).contains(r#""counts":{},"steps":[]}"#));

    let out = fx.yman(&fx.a).args(["plan", "99"]).output().unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
}

/// `--waits-on <id>` on `add` and `set` relates to the blocker and sets status
/// `blocked` in one commit; without a `blocked` status it refuses before
/// anything is written, and it cannot be combined with an explicit status.
#[test]
fn waits_on_relates_and_blocks() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    // The default config has no `blocked`: refused, no id burned.
    let out = fx
        .yman(&fx.a)
        .args(["add", "Waits", "--waits-on", "1"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out).trim_end(),
        "error: --waits-on needs a \"blocked\" status; add it to statuses.list in .yman/config.toml"
    );
    assert!(fx.task_dirs(&fx.a).is_empty());

    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Blocker"]).assert().success();
    let out = fx
        .yman(&fx.a)
        .args(["add", "Waits", "--waits-on", "1", "--relate", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.status(&fx.a, "2"), "blocked");
    let shown = stdout(&fx.yman(&fx.a).args(["show", "2"]).output().unwrap());
    assert!(shown.contains("\nrelated:  1\n"), "{shown}");

    fx.yman(&fx.a).args(["add", "Other"]).assert().success();
    let out = fx
        .yman(&fx.a)
        .args(["set", "3", "--waits-on", "2"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "3: status todo -> blocked\n3: related +2\n");
    assert_eq!(
        fx.git(&fx.a.join(".yman"), &["log", "-1", "--format=%s"])
            .trim(),
        "task(3): set status=todo->blocked related=+2"
    );

    for args in [
        &["add", "X", "--waits-on", "1", "-s", "todo"][..],
        &["set", "3", "--waits-on", "1", "--status", "todo"][..],
    ] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

/// Closing the last open task a blocked task waits on prints a note naming
/// the move that frees it; nothing is moved. A second open blocker, or an
/// epic the task belongs to, keeps it quiet, and a multi-id close judges after
/// every id is closed.
#[test]
fn closing_a_blocker_notes_what_it_freed() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    // A version 2 config archives closed tasks, which has its own note; only
    // the report is under test here.
    let run = |args: &[&str]| -> (String, String) {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        let err: Vec<&str> = std::str::from_utf8(&out.stderr)
            .unwrap()
            .lines()
            .filter(|l| !l.starts_with("note: task folder is now "))
            .collect();
        (stdout(&out), err.join("\n"))
    };
    run(&["add", "Epic", "-t", "epic"]); // 1
    run(&["add", "Blocker A", "--relate", "1"]); // 2
    run(&["add", "Blocker B", "--relate", "1"]); // 3
    run(&[
        "add",
        "Waits on both",
        "--relate",
        "1",
        "--waits-on",
        "2",
        "--waits-on",
        "3",
    ]); // 4
    run(&["add", "Waits on A", "--waits-on", "2"]); // 5

    let (out, err) = run(&["done", "2"]);
    assert_eq!(out, "2: status todo -> done\n");
    assert_eq!(
        err,
        "note: 5 no longer waits on anything open: yman move 5 todo"
    );
    assert_eq!(fx.status(&fx.a, "5"), "blocked", "a note, not a move");

    // 4 still waits on 3 until it closes; closing 3 by `cancel` counts too.
    let (_, err) = run(&["cancel", "3"]);
    assert_eq!(
        err,
        "note: 4 no longer waits on anything open: yman move 4 todo"
    );

    // An epic is a container: closing it frees nothing (it warns instead).
    run(&["add", "Epic two", "-t", "epic"]); // 6
    run(&["add", "Step", "--relate", "6", "-s", "blocked"]); // 7
    let (_, err) = run(&["move", "6", "done"]);
    assert!(!err.contains("note:"), "{err}");

    // Multi-id: one report after both are closed, not a premature silence.
    run(&["add", "C"]); // 8
    run(&["add", "D"]); // 9
    run(&[
        "add",
        "Waits on C and D",
        "--waits-on",
        "8",
        "--waits-on",
        "9",
    ]); // 10
    let (out, err) = run(&["done", "8", "9"]);
    assert_eq!(out, "8: status todo -> done\n9: status todo -> done\n");
    assert_eq!(
        err,
        "note: 10 no longer waits on anything open: yman move 10 todo"
    );

    // Not a transition into a closed status: no report.
    let (out, err) = run(&["move", "8", "done"]);
    assert_eq!((out.as_str(), err.as_str()), ("no changes\n", ""));
}

/// A broken folder a waiting task relates to holds the "no longer waits" note
/// back, and the close names that folder instead. A broken folder under a
/// closed status directory does not hold it back, a broken folder nobody
/// relates to is not named, and `rm` stays quiet about freeing a waiter held
/// by a broken folder because it already warned about every broken folder.
#[test]
fn a_close_frees_nobody_while_a_blocker_does_not_load() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    for args in [
        &["add", "One"][..],                                         // 1
        &["add", "Two"][..],                                         // 2
        &["add", "Three"][..],                                       // 3
        &["add", "Four", "--waits-on", "1", "--waits-on", "2"][..],  // 4
        &["add", "Five", "--waits-on", "1", "--waits-on", "3"][..],  // 5
        &["add", "Six"][..],                                         // 6
        &["add", "Seven"][..],                                       // 7
        &["add", "Eight", "--waits-on", "7", "--waits-on", "2"][..], // 8
    ] {
        fx.yman(&fx.a).args(args).assert().success();
    }
    fx.yman(&fx.a).args(["done", "3"]).assert().success();
    for id in ["2", "3", "6"] {
        let meta = fx.task_dir(&fx.a, id).join("m.yml");
        fx.write(&meta, "status: [\n");
    }

    let out = fx.yman(&fx.a).args(["done", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let err: Vec<&str> = std::str::from_utf8(&out.stderr)
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with("note: task folder is now "))
        .collect();
    assert_eq!(
        err,
        [
            "warning: skipped 1 unreadable task folder(s): 5.2.two",
            "note: 5 no longer waits on anything open: yman move 5 todo",
        ]
    );

    let out = fx.yman(&fx.a).args(["rm", "-f", "7"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(!err.contains("no longer waits"), "{err}");
    assert_eq!(
        err.lines()
            .filter(|l| l.starts_with("warning: skipped "))
            .count(),
        1,
        "{err}"
    );
}

/// Closing a task tagged `epic` while tasks relating to it are still open
/// warns on stderr and names them; the close is committed and the exit is 0.
/// A non-epic task with an open follow-up, an epic whose steps are all
/// closed, and an epic closed together with its last step stay quiet.
#[test]
fn closing_an_epic_with_open_steps_warns() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    let run = |args: &[&str]| -> (String, String) {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        let err: Vec<&str> = std::str::from_utf8(&out.stderr)
            .unwrap()
            .lines()
            .filter(|l| !l.starts_with("note: task folder is now "))
            .collect();
        (stdout(&out), err.join("\n"))
    };
    run(&["add", "Epic", "-t", "epic"]); // 1
    run(&["add", "Step a", "--relate", "1"]); // 2
    run(&["add", "Step b", "--relate", "1", "-s", "blocked"]); // 3
    run(&["add", "Step c", "--relate", "1"]); // 4
    run(&["done", "4"]);

    let (out, err) = run(&["done", "1"]);
    assert_eq!(out, "1: status todo -> done\n", "stdout stays data");
    assert_eq!(
        err,
        "warning: 1 closed with open tasks relating to it: 2, 3"
    );
    assert_eq!(fx.status(&fx.a, "1"), "done", "the close stands");

    // A follow-up relating to an ordinary task is not a step.
    run(&["add", "Parent"]); // 5
    run(&["add", "Follow-up", "--relate", "5"]); // 6
    let (_, err) = run(&["done", "5"]);
    assert_eq!(err, "");

    // Every step closed, or closed in the same call: quiet.
    run(&["add", "Epic two", "-t", "epic"]); // 7
    run(&["add", "Only step", "--relate", "7"]); // 8
    run(&["add", "Last step", "--relate", "7"]); // 9
    run(&["cancel", "8"]);
    let (_, err) = run(&["done", "9", "7"]);
    assert_eq!(err, "");
}

/// A multi-id verb that fails part-way still reports what the ids before the
/// failure freed: they are committed, so their close report is owed. The exit
/// code is the failing id's.
#[test]
fn a_multi_id_close_that_fails_part_way_still_reports() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    for args in [
        &["add", "Blocker"][..],              // 1
        &["add", "Waits", "--waits-on", "1"], // 2
        &["add", "Epic", "-t", "epic"],       // 3
        &["add", "Step", "--relate", "3"],    // 4
    ] {
        fx.yman(&fx.a).args(args).assert().success();
    }

    let out = fx
        .yman(&fx.a)
        .args(["done", "1", "3", "99"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "1: status todo -> done\n3: status todo -> done\n",
        "stdout stays data"
    );
    let err: Vec<&str> = std::str::from_utf8(&out.stderr)
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with("note: task folder is now "))
        .collect();
    assert_eq!(
        err,
        [
            "warning: 3 closed with open tasks relating to it: 4",
            "note: 2 no longer waits on anything open: yman move 2 todo",
            "error: task 99 not found",
        ]
    );
    assert_eq!(fx.status(&fx.a, "1"), "done", "the close stands");
}

/// `add --sections FILE` creates one task per `# Title` section, its body the
/// text up to the next heading, one commit and one `added` line each; every
/// other flag applies to all of them. A heading inside a code fence is body.
#[test]
fn add_sections_creates_one_task_per_heading() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Epic", "-t", "epic"])
        .assert()
        .success();
    let plan = fx.tmp.path().join("plan.md");
    fx.write(
        &plan,
        "# Fetch first\n\nWhere: sync.rs\n\n```sh\n# not a task\n```\n\n\
         # Merge second\nDone when: green\n\n# Push last\n",
    );
    let out = fx
        .yman(&fx.a)
        .args(["add", "--sections"])
        .arg(&plan)
        .args(["--relate", "1", "-p", "2", "-t", "sync"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "added 2  2.2.fetch-first\nadded 3  2.3.merge-second\nadded 4  2.4.push-last\n"
    );
    assert_eq!(
        fx.git(&fx.a.join(".yman"), &["log", "-3", "--format=%s"]),
        "task(4): add \"Push last\"\ntask(3): add \"Merge second\"\ntask(2): add \"Fetch first\""
    );
    let two = stdout(&fx.yman(&fx.a).args(["show", "2"]).output().unwrap());
    assert!(
        two.contains("\nWhere: sync.rs\n\n```sh\n# not a task\n```\n"),
        "{two}"
    );
    let plan_out = stdout(&fx.yman(&fx.a).args(["plan", "1"]).output().unwrap());
    assert!(plan_out.contains("steps: 3   todo 3\n"), "{plan_out}");
    let ls = stdout(
        &fx.yman(&fx.a)
            .args(["ls", "-t", "sync", "-p", "2"])
            .output()
            .unwrap(),
    );
    assert_eq!(ls.lines().count(), 3, "{ls}");

    // `-` reads stdin.
    let out = fx
        .yman(&fx.a)
        .args(["add", "--sections", "-"])
        .write_stdin("# From stdin\nbody\n")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "added 5  5.5.from-stdin\n");
}

/// k sections cost one history walk, not k: the taken-id set is computed once
/// and each minted id joins it.
#[cfg(unix)]
#[test]
fn add_sections_walks_history_once() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let plan = fx.tmp.path().join("plan.md");
    fx.write(&plan, "# One\n# Two\n# Three\n");
    let log = fx.git_spawn_log(&fx.a, &["add", "--sections", plan.to_str().unwrap()]);
    assert_eq!(log.iter().filter(|s| *s == "log").count(), 1, "{log:?}");
    assert_eq!(log.iter().filter(|s| *s == "commit").count(), 3, "{log:?}");
    let ids: Vec<String> = ["1", "2", "3"]
        .iter()
        .map(|id| fx.title(&fx.a, id))
        .collect();
    assert_eq!(ids, ["One", "Two", "Three"]);
}

/// An unclosed fence would swallow every later heading; it is refused.
#[test]
fn add_sections_refuses_an_unclosed_fence() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let out = fx
        .yman(&fx.a)
        .args(["add", "--sections", "-"])
        .write_stdin("# One\n\n```sh\n# Two\n")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out).trim_end(),
        "error: stdin: line 3: unclosed code fence"
    );
    assert!(fx.task_dirs(&fx.a).is_empty());
}

/// A leading BOM (an editor's signature) does not hide the first heading.
#[test]
fn add_sections_skips_a_leading_bom() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let out = fx
        .yman(&fx.a)
        .args(["add", "--sections", "-"])
        .write_stdin("\u{feff}# One\n\nbody\n")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "added 1  5.1.one\n");
}

fn bad_value_error(kind: &str, shown: &str) -> String {
    format!(
        "error: invalid {kind} {shown}; {kind}s must not contain line breaks or other control \
         characters"
    )
}

/// An assignee, a link or a related id holding a line break or a bidi or
/// invisible character is refused before anything is written, by `add` and
/// `set` alike.
#[test]
fn add_and_set_refuse_unsafe_values() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let ymandir = fx.a.join(".yman");
    let head = fx.git(&ymandir, &["rev-parse", "HEAD"]);

    for (args, kind, shown) in [
        (["add", "X", "-a", "a\nb"], "assignee", r#""a\nb""#),
        (["add", "X", "--link", "x\ny"], "link", r#""x\ny""#),
        (
            ["add", "X", "--relate", "2\u{202e}"],
            "related id",
            r#""2\u{202e}""#,
        ),
        (
            ["set", "1", "-a", "a\u{200e}b"],
            "assignee",
            r#""a\u{200e}b""#,
        ),
        (
            ["set", "1", "--link", "x\u{2028}y"],
            "link",
            r#""x\u{2028}y""#,
        ),
        (
            ["set", "1", "--relate", "2\u{202e}"],
            "related id",
            r#""2\u{202e}""#,
        ),
    ] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert_eq!(
            stderr(&out).trim_end(),
            bad_value_error(kind, shown),
            "{args:?}"
        );
        assert_eq!(stdout(&out), "", "{args:?}");
    }
    assert_eq!(fx.task_dirs(&fx.a).len(), 1);
    assert_eq!(fx.git(&ymandir, &["rev-parse", "HEAD"]), head);
    assert_eq!(fx.git(&ymandir, &["status", "--porcelain"]), "");
}

/// The removing flags still take a value that is already stored, however it
/// got there.
#[test]
fn set_unlink_removes_a_stored_unsafe_link() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .args(["set", "1", "--link", "BADLINK"])
        .assert()
        .success();
    let m = fx.task_dir(&fx.a, "1").join("m.yml");
    fx.write(&m, &fx.read(&m).replace("BADLINK", "x\u{200e}y"));
    let ymandir = fx.a.join(".yman");
    fx.git(&ymandir, &["commit", "-qam", "hand edit"]);

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--unlink", "x\u{200e}y"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!fx.read(&m).contains('\u{200e}'));
}

/// `$YMAN_ACTOR` is an environment variable, not typed input: a line break in
/// it becomes a space instead of opening a second, forged comment.
#[test]
fn an_actor_with_a_line_break_cannot_forge_a_comment() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .env(
            "YMAN_ACTOR",
            "Ivan\n## 2026-01-01T00:00:00Z \u{2014} Mallory",
        )
        .args(["comment", "1", "-m", "hi"])
        .assert()
        .success();
    let out = fx
        .yman(&fx.a)
        .args(["show", "1", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let json = stdout(&out);
    assert_eq!(json.matches("\"author\"").count(), 1, "{json}");
    assert!(
        json.contains(r#""author":"Ivan ## 2026-01-01T00:00:00Z \u2014 Mallory""#)
            || json.contains("Ivan ## 2026-01-01T00:00:00Z \u{2014} Mallory"),
        "{json}"
    );
}

/// A bad sections file fails before an id is minted; `--sections` excludes a
/// title and every other body source.
#[test]
fn add_sections_refuses_bad_input() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let plan = fx.tmp.path().join("plan.md");
    fx.write(&plan, "intro\n# One\n");
    let out = fx
        .yman(&fx.a)
        .args(["add", "--sections"])
        .arg(&plan)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out).trim_end(),
        format!(
            "error: {}: line 1: text before the first \"# \" heading",
            plan.display()
        )
    );
    assert!(fx.task_dirs(&fx.a).is_empty());

    let out = fx
        .yman(&fx.a)
        .args(["add", "--sections", "-"])
        .write_stdin("\n")
        .output()
        .unwrap();
    assert_eq!(
        stderr(&out).trim_end(),
        "error: stdin: no \"# \" heading, so no tasks"
    );

    let out = fx
        .yman(&fx.a)
        .args(["add", "--sections", "-"])
        .write_stdin("# One\n#   \n")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stderr(&out).trim_end(), "error: stdin: line 2: empty title");
    assert!(fx.task_dirs(&fx.a).is_empty());

    let p = plan.to_str().unwrap();
    for args in [
        &["add", "Title", "--sections", p][..],
        &["add", "--sections", p, "-m", "body"][..],
        &["add", "--sections", p, "--body-file", p][..],
        &["add", "--sections", p, "-e"][..],
        &["add"][..],
    ] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    assert!(fx.task_dirs(&fx.a).is_empty());
}

/// The pinned refusal for a title carrying a control character; `shown` is
/// the trimmed title as Rust's `{:?}` writes it, quotes included.
fn control_title_error(shown: &str) -> String {
    format!(
        "error: invalid title {shown}; titles must not contain line breaks or other \
         control characters"
    )
}

/// `add` refuses a title with a newline, a carriage return, a tab or any other
/// control character before an id is minted, and `add -e` refuses one the
/// editor wrote, removing the folder it made. Surrounding whitespace is still
/// trimmed first, so a trailing newline is not a refusal.
#[test]
fn add_refuses_a_title_with_a_control_character() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let head = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);

    for (bad, shown) in [
        ("a\nb", r#""a\nb""#),
        ("  a\r\nb  ", r#""a\r\nb""#),
        ("a\rb", r#""a\rb""#),
        ("a\tb", r#""a\tb""#),
        ("a\u{1b}[31mb", r#""a\u{1b}[31mb""#),
        ("a\u{7f}b", r#""a\u{7f}b""#),
        ("a\u{202e}b", r#""a\u{202e}b""#),
    ] {
        let out = fx.yman(&fx.a).args(["add", bad]).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{bad:?}");
        assert_eq!(
            stderr(&out).trim_end(),
            control_title_error(shown),
            "{bad:?}"
        );
        assert_eq!(stdout(&out), "", "{bad:?}");
    }
    assert!(fx.task_dirs(&fx.a).is_empty(), "{:?}", fx.task_dirs(&fx.a));
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), head);

    // The editor cannot put a newline in the `# ` line, but it can put a
    // bell in it.
    let editor = fx.editor_writing("ed-add-bell", "# Ring\u{7}bell\n\nbody\n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .env("TMPDIR", fx.tmp.path())
        .args(["add", "Placeholder", "-e"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let error = kept_text(&fx, &stderr(&out), "# Ring\u{7}bell\n\nbody\n");
    assert_eq!(
        error.trim_end(),
        format!(
            "error: t.md invalid after edit: {}; task not added",
            control_title_error(r#""Ring\u{7}bell""#).trim_start_matches("error: ")
        )
    );
    assert!(fx.task_dirs(&fx.a).is_empty(), "{:?}", fx.task_dirs(&fx.a));
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), head);

    fx.yman(&fx.a)
        .args(["add", "\tFix login\n"])
        .assert()
        .success();
    assert_eq!(fx.title(&fx.a, "1"), "Fix login");
}

/// `set --title` refuses the same titles with the same message and leaves
/// the task, its folder and the history alone.
#[test]
fn set_refuses_a_title_with_a_control_character() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let head = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);

    for (bad, shown) in [
        ("Fix\nlogout", r#""Fix\nlogout""#),
        ("Fix\rlogout", r#""Fix\rlogout""#),
        ("Fix\tlogout", r#""Fix\tlogout""#),
        ("Fix\u{1}logout", r#""Fix\u{1}logout""#),
    ] {
        let out = fx
            .yman(&fx.a)
            .args(["set", "1", "--title", bad])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{bad:?}");
        assert_eq!(
            stderr(&out).trim_end(),
            control_title_error(shown),
            "{bad:?}"
        );
    }
    assert_eq!(fx.title(&fx.a, "1"), "Fix login");
    assert!(fx.a.join(".yman/5.1.fix-login").is_dir());
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), head);
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

/// `add --sections` checks every heading before the first id is minted, so
/// a bad title in the middle of the file leaves no task behind, not even the
/// ones above it.
#[test]
fn add_sections_refuses_a_title_with_a_control_character() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let head = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);

    let plan = fx.tmp.path().join("plan.md");
    for (text, shown) in [
        ("# One\nbody\n# Two\tsteps\n# Three\n", r#""Two\tsteps""#),
        ("# One\n# Two\rsteps\n# Three\n", r#""Two\rsteps""#),
        ("# One\n# Two\u{1b}[1m\n# Three\n", r#""Two\u{1b}[1m""#),
    ] {
        fx.write(&plan, text);
        let out = fx
            .yman(&fx.a)
            .args(["add", "--sections"])
            .arg(&plan)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{text:?}");
        assert_eq!(
            stderr(&out).trim_end(),
            control_title_error(shown),
            "{text:?}"
        );
        assert_eq!(stdout(&out), "", "{text:?}");
    }
    assert!(fx.task_dirs(&fx.a).is_empty(), "{:?}", fx.task_dirs(&fx.a));
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), head);

    // No id was burned either.
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    assert_eq!(
        fx.task_dirs(&fx.a),
        [std::path::PathBuf::from("5.1.fix-login")]
    );
}

/// `edit` refuses a title the editor left with a control character through
/// its parse-failure path: nothing is committed, the folder is not renamed,
/// and the user's text stays on disk to be fixed.
#[test]
fn edit_refuses_a_title_with_a_control_character() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let head = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);

    for (written, shown) in [
        ("# Fix\tlogout\n\nbody\n", r#""Fix\tlogout""#),
        ("# Fix \u{1b}[31mlogout\n", r#""Fix \u{1b}[31mlogout""#),
    ] {
        let editor = fx.editor_writing("ed-control", written);
        let out = fx
            .yman(&fx.a)
            .env("EDITOR", &editor)
            .args(["edit", "1"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{written:?}");
        assert_eq!(
            stderr(&out).trim_end(),
            format!(
                "error: t.md invalid after edit: {}; fix the file then run: yman edit 1",
                control_title_error(shown).trim_start_matches("error: ")
            ),
            "{written:?}"
        );
        assert_eq!(stdout(&out), "", "{written:?}");
        assert_eq!(fx.read(&fx.a.join(".yman/5.1.fix-login/t.md")), written);
        assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), head);
    }
    assert_eq!(
        fx.task_dirs(&fx.a),
        [std::path::PathBuf::from("5.1.fix-login")]
    );
}

#[test]
fn broken_task_is_listed_not_fatal() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.write(&fx.a.join(".yman/5.2.broken/m.yml"), "status: todo\n");
    fx.write(&fx.a.join(".yman/5.2.broken/t.md"), "no heading here\n");

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("Fix login"), "{text}");
    assert!(text.contains("!  5.2.broken  broken"), "{text}");
    assert!(text.contains("t.md must start with"), "{text}");

    // Commands that target it fail, and say why.
    let out = fx.yman(&fx.a).args(["show", "2"]).output().unwrap();
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("task 2 is broken"),
        "{}",
        stderr(&out)
    );

    let text = stdout(&fx.yman(&fx.a).arg("status").output().unwrap());
    assert!(text.contains("(1 broken)"), "{text}");
}

#[test]
fn an_m_yml_indentation_indicator_cannot_crash_ls() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let bad = "status: |3\n  я\ncreated: 2026-01-01T00:00:00Z\nupdated: 2026-01-01T00:00:00Z\n";
    fx.write(&fx.task_dir(&fx.a, "1").join("m.yml"), bad);

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("broken"), "{text}");
    assert!(text.contains("indentation indicator"), "{text}");

    // The merge driver takes the same text and must not panic either.
    let dir = tempfile::tempdir().unwrap();
    let good = "status: todo\ntags: []\nassignee: null\ncreated: 2026-01-01T00:00:00Z\n\
                updated: 2026-01-01T00:00:00Z\nattachments: []\nlinks: []\nrelated: []\n";
    for (name, text) in [("base", good), ("ours", bad), ("theirs", good)] {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    let out = fx
        .yman(dir.path())
        .args(["merge-driver", "base", "ours", "theirs"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(!stderr(&out).contains("panicked"), "{}", stderr(&out));
}

#[test]
fn a_flow_sequence_comment_is_not_a_tag() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let path = fx.task_dir(&fx.a, "1").join("m.yml");
    fx.write(
        &path,
        "status: todo\ntags: [a, b]  # note\nassignee: null\ncreated: 2026-01-01T00:00:00Z\n\
         updated: 2026-01-01T00:00:00Z\nattachments: []\nlinks: []\nrelated: [] # x\n",
    );

    let json = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "--json"])
            .output()
            .unwrap(),
    );
    assert!(json.contains(r#""tags":["a","b"]"#), "{json}");
    assert!(json.contains(r#""related":[]"#), "{json}");

    fx.yman(&fx.a)
        .args(["set", "1", "--status", "doing"])
        .assert()
        .success();
    let text = fx.read(&path);
    assert!(text.contains("tags:\n- a\n- b\n"), "{text}");
    assert!(text.contains("related: []\n"), "{text}");
    assert!(!text.contains("'[a, b]'"), "{text}");
}

/// `-n` counts task rows; a broken folder is listed after them whatever the
/// limit, and `--json` gives it the id its folder name carries.
#[test]
fn ls_limit_counts_tasks_and_broken_folders_carry_their_id() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .args(["add", "Write docs"])
        .assert()
        .success();
    fx.write(&fx.a.join(".yman/5.3.broken/m.yml"), "status: todo\n");
    fx.write(&fx.a.join(".yman/5.3.broken/t.md"), "no heading here\n");

    let out = fx.yman(&fx.a).args(["ls", "-n", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines[0].contains("Fix login"), "{text}");
    assert!(
        lines[1].starts_with('!') && lines[1].contains("5.3.broken"),
        "{text}"
    );

    let out = fx
        .yman(&fx.a)
        .args(["ls", "-n", "1", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert_eq!(text.matches("\"title\":").count(), 1, "{text}");
    let broken = text
        .find("{\"id\":\"3\",\"dir\":\"5.3.broken\",\"error\":\"")
        .unwrap_or_else(|| panic!("{text}"));
    assert!(text.find("\"title\":").unwrap() < broken, "{text}");
}

/// `ls --assignee` reads its value the way `add -a` does: trimmed, and blank
/// or `-` means nobody.
#[test]
fn ls_assignee_is_normalised_like_add() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "A", "-a", "ivan"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "B"]).assert().success();

    let ls = |who: &str| -> Vec<String> {
        stdout(
            &fx.yman(&fx.a)
                .args(["ls", "--assignee", who])
                .output()
                .unwrap(),
        )
        .lines()
        .map(|l| l.split_whitespace().nth(1).unwrap().to_string())
        .collect()
    };
    assert_eq!(ls("  ivan "), ["1"]);
    assert_eq!(ls(""), ["2"]);
    assert_eq!(ls(" - "), ["2"]);
}

/// `add` mints its ids before it writes anything, so a relation naming one of
/// them is refused like `set --relate` refuses a task's own id.
#[test]
fn add_refuses_to_relate_a_task_to_its_own_new_id() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "One"]).assert().success();

    for flag in ["--waits-on", "--relate"] {
        let out = fx
            .yman(&fx.a)
            .args(["add", "Two", flag, "2"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{flag}: {}", stderr(&out));
        assert!(
            stderr(&out).ends_with("error: task 2 cannot relate to itself\n"),
            "{flag}: {}",
            stderr(&out)
        );
        assert!(!fx.has_task(&fx.a, "2"), "{flag}");
    }

    let sections = fx.tmp.path().join("sections.md");
    fx.write(&sections, "# A\n# B\n");
    let out = fx
        .yman(&fx.a)
        .args(["add", "--sections", sections.to_str().unwrap()])
        .args(["--relate", "3"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("task 3 cannot relate to itself"),
        "{}",
        stderr(&out)
    );
    assert!(!fx.has_task(&fx.a, "2"));
    assert!(!fx.has_task(&fx.a, "3"));

    // Nothing was burned.
    fx.yman(&fx.a).args(["add", "Two"]).assert().success();
    assert!(fx.has_task(&fx.a, "2"));
}

// ------------------------------------- flags and pinned messages, by command

/// `--version` and `-V` print the package version on stdout, anywhere.
#[test]
fn version_prints_the_package_version() {
    let fx = Fx::new();
    let nowhere = tempfile::tempdir().unwrap();
    for flag in ["--version", "-V"] {
        let out = fx.yman(nowhere.path()).arg(flag).output().unwrap();
        assert!(out.status.success(), "{flag}: {}", stderr(&out));
        assert_eq!(
            stdout(&out),
            format!("yman {}\n", env!("CARGO_PKG_VERSION")),
            "{flag}"
        );
        assert_eq!(stderr(&out), "", "{flag}");
    }
}

/// The explicit values of `--refresh` and `--autosync` are stored as given,
/// and a later `init` can switch either one back.
#[test]
fn init_takes_explicit_refresh_and_autosync_values() {
    let fx = Fx::new();
    let out = fx
        .yman(&fx.a)
        .args(["init", "--refresh", "lazy", "--autosync", "off"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("\n  refresh:  lazy\n"),
        "{}",
        stdout(&out)
    );
    assert_eq!(fx.git(&fx.a, &["config", "yman.refresh"]), "lazy");
    assert_eq!(fx.git(&fx.a, &["config", "yman.autosync"]), "off");

    // From push and manual back to off and lazy.
    fx.yman(&fx.a)
        .args(["init", "--refresh", "manual", "--autosync", "push"])
        .assert()
        .success();
    assert_eq!(fx.git(&fx.a, &["config", "yman.refresh"]), "manual");
    assert_eq!(fx.git(&fx.a, &["config", "yman.autosync"]), "push");
    fx.yman(&fx.a)
        .args(["init", "--refresh", "lazy", "--autosync", "off"])
        .assert()
        .success();
    assert_eq!(fx.git(&fx.a, &["config", "yman.refresh"]), "lazy");
    assert_eq!(fx.git(&fx.a, &["config", "yman.autosync"]), "off");

    // Off: a change stays local and nothing is said about pushing.
    let before = origin_tasks(&fx);
    let out = fx.yman(&fx.a).args(["add", "A one"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert_eq!(origin_tasks(&fx), before);
    fx.yman(&fx.a).arg("sync").assert().success();

    // Lazy: a plain fetch is picked up by the next command.
    fx.yman(&fx.b).arg("init").assert().success();
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);
    let text = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());
    assert!(text.contains("B two"), "{text}");
}

/// `init --remote` adds `origin` when there is none, and leaves an existing
/// one alone: silently for the same URL, with a warning for another.
#[test]
fn init_remote_adds_origin_or_keeps_the_existing_one() {
    let fx = Fx::new();
    let url = fx.remote.to_str().unwrap();
    fx.git(&fx.b, &["remote", "remove", "origin"]);
    let out = fx
        .yman(&fx.b)
        .args(["init", "--remote", url])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        format!("note: added remote \"origin\" -> {url}\n")
    );
    assert_eq!(fx.git(&fx.b, &["remote", "get-url", "origin"]), url);
    assert_eq!(
        origin_tasks(&fx),
        fx.git(&fx.b, &["rev-parse", "refs/yman/local"])
    );

    let existing = fx.git(&fx.a, &["remote", "get-url", "origin"]);
    let elsewhere = fx.tmp.path().join("elsewhere.git");
    let out = fx
        .yman(&fx.a)
        .arg("init")
        .arg("--remote")
        .arg(&elsewhere)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        format!("warning: origin already points at {existing}; --remote ignored\n")
    );
    assert_eq!(fx.git(&fx.a, &["remote", "get-url", "origin"]), existing);

    let out = fx
        .yman(&fx.a)
        .args(["init", "--remote", &existing])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "", "the same URL is accepted silently");
}

/// A fetch `init` cannot do is an error that points at `--offline`, with
/// git's own reason printed above it; `--offline` then gets the tracker up.
#[test]
fn init_reports_a_failed_fetch() {
    let fx = Fx::new();
    let missing = fx.tmp.path().join("missing.git");
    fx.git(
        &fx.a,
        &["remote", "set-url", "origin", missing.to_str().unwrap()],
    );
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.ends_with("\nerror: fetch failed (see above); use --offline to skip\n"),
        "{err}"
    );
    assert!(
        err.contains(missing.to_str().unwrap()),
        "git's reason: {err}"
    );
    assert!(!fx.a.join(".yman").exists());

    fx.yman(&fx.a)
        .args(["init", "--offline"])
        .assert()
        .success();
    assert!(fx.a.join(".yman/config.toml").is_file());
}

/// The path `add` would create is already taken by something that is not a
/// task folder. Nothing is written over it and nothing is committed.
#[test]
fn add_refuses_a_folder_that_already_exists() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let ydir = fx.a.join(".yman");
    let head = fx.git(&ydir, &["rev-parse", "HEAD"]);
    fx.write(&ydir.join("5.1.fix-login"), "in the way\n");

    let out = fx.yman(&fx.a).args(["add", "Fix login"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim_end(),
        "error: folder already exists: 5.1.fix-login"
    );
    assert_eq!(stdout(&out), "");
    assert_eq!(fx.read(&ydir.join("5.1.fix-login")), "in the way\n");
    assert_eq!(fx.git(&ydir, &["rev-parse", "HEAD"]), head);
}

/// With the `author` scheme and no prefix anywhere — no `yman.author`, no
/// `$YMAN_AUTHOR`, and a `user.name` without a single letter to take initials
/// from — `add` says how to set one.
#[test]
fn author_prefix_unknown_says_how_to_set_one() {
    let fx = Fx::new();
    fx.yman(&fx.a)
        .args(["init", "--id-scheme", "author"])
        .assert()
        .success();
    fx.git(&fx.a, &["config", "user.name", "42"]);

    let out = fx.yman(&fx.a).args(["add", "Fix login"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim_end(),
        "error: author prefix unknown; run: git config yman.author <prefix>  (or set YMAN_AUTHOR)"
    );
    assert!(fx.task_dirs(&fx.a).is_empty());

    // The advice works.
    fx.git(&fx.a, &["config", "yman.author", "iv"]);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    assert!(fx.has_task(&fx.a, "iv-1"));
}

/// A commit git refuses for want of an identity is reported as such, with
/// the commands that fix it. `user.useConfigOnly` stops git from guessing a
/// name and address from the machine, so the refusal does not depend on the
/// host the test runs on.
#[test]
fn a_missing_git_identity_is_named() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let head = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);
    for scope in ["--global", "--local"] {
        fx.git(&fx.a, &["config", scope, "--unset", "user.name"]);
        fx.git(&fx.a, &["config", scope, "--unset", "user.email"]);
    }
    fx.git(&fx.a, &["config", "user.useConfigOnly", "true"]);

    let out = fx
        .yman(&fx.a)
        .env_remove("EMAIL")
        .args(["add", "Fix login"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim_end(),
        "error: git identity missing; run: git config --global user.name \"…\" && git config --global user.email \"…\""
    );
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), head);
}

/// `--name` stores one file under another name, and is refused with several
/// files, with a name that is a path, and for a source that is not a file.
#[test]
fn attach_name_stores_one_file_under_another_name() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let src = fx.tmp.path().join("screenshot.png");
    let other = fx.tmp.path().join("trace.txt");
    fx.write(&src, "png\n");
    fx.write(&other, "trace\n");
    let ydir = fx.a.join(".yman");
    let head = fx.git(&ydir, &["rev-parse", "HEAD"]);

    let refused = |args: &[&std::ffi::OsStr], expected: &str| {
        let out = fx
            .yman(&fx.a)
            .args(["attach", "1"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert_eq!(stderr(&out).trim_end(), expected, "{args:?}");
        assert_eq!(stdout(&out), "", "{args:?}");
        assert!(!fx.task_dir(&fx.a, "1").join("f").exists(), "{args:?}");
        assert_eq!(fx.git(&ydir, &["rev-parse", "HEAD"]), head, "{args:?}");
    };
    refused(
        &[
            src.as_os_str(),
            other.as_os_str(),
            "--name".as_ref(),
            "x.png".as_ref(),
        ],
        "error: --name only works with a single file",
    );
    for name in ["shots/x.png", "shots\\x.png", ".", "..", "a/\u{202e}b"] {
        let shown = name.escape_debug();
        refused(
            &[src.as_os_str(), "--name".as_ref(), name.as_ref()],
            &format!("error: attachment name \"{shown}\" must not contain a path separator"),
        );
    }
    let dir = fx.tmp.path().join("a-directory");
    std::fs::create_dir(&dir).unwrap();
    refused(
        &[dir.as_os_str()],
        &format!("error: cannot attach {}: not a regular file", dir.display()),
    );

    let out = fx
        .yman(&fx.a)
        .args(["attach", "1"])
        .arg(&src)
        .args(["--name", "login-error.png"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!(
            "attached login-error.png -> {}/f/login-error.png\n",
            fx.task_rel(&fx.a, "1")
        )
    );
    let fdir = fx.task_dir(&fx.a, "1").join("f");
    assert_eq!(fx.read(&fdir.join("login-error.png")), "png\n");
    assert!(!fdir.join("screenshot.png").exists());
    let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(shown.contains("login-error.png   (added "), "{shown}");
}

/// A file over 5 MiB is attached with a warning; one of exactly 5 MiB is not.
#[test]
fn attach_warns_about_a_large_file() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let five = 5 * 1024 * 1024;
    for (name, len, warning) in [
        ("edge.bin", five, String::new()),
        (
            "big.bin",
            five + 1,
            "warning: big.bin is 5 MiB; git is not great at large binaries\n".to_string(),
        ),
    ] {
        let src = fx.tmp.path().join(name);
        std::fs::File::create(&src).unwrap().set_len(len).unwrap();
        let out = fx
            .yman(&fx.a)
            .args(["attach", "1"])
            .arg(&src)
            .output()
            .unwrap();
        assert!(out.status.success(), "{name}: {}", stderr(&out));
        assert_eq!(stderr(&out), warning, "{name}");
        let copy = fx.task_dir(&fx.a, "1").join("f").join(name);
        assert_eq!(std::fs::metadata(copy).unwrap().len(), len, "{name}");
    }
}

/// `start`, `move`, `cancel` and `reopen` take `-m`/`--message` like `done`:
/// the status change and the comment land in one commit.
#[test]
fn verbs_take_a_message() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let count = || -> u32 {
        fx.git(&fx.a, &["rev-list", "--count", "refs/yman/local"])
            .parse()
            .unwrap()
    };

    for (args, change, note) in [
        (
            &["start", "1", "-m", "on it"][..],
            "status=todo->doing",
            "on it",
        ),
        (
            &["move", "1", "blocked", "--message", "waiting on review"][..],
            "status=doing->blocked",
            "waiting on review",
        ),
        (
            &["cancel", "1", "-m", "not needed"][..],
            "status=blocked->cancelled",
            "not needed",
        ),
        (
            &["reopen", "1", "--message", "needed after all"][..],
            "status=cancelled->todo",
            "needed after all",
        ),
    ] {
        let before = count();
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        assert!(stdout(&out).contains("1: commented"), "{}", stdout(&out));
        assert_eq!(count(), before + 1, "{args:?}: one commit");
        let subject = fx.git(&fx.a, &["log", "-1", "--format=%s", "refs/yman/local"]);
        assert_eq!(
            subject,
            format!("task(1): set {change} comment"),
            "{args:?}"
        );
        let d = fx.read(&fx.task_dir(&fx.a, "1").join("d.md"));
        assert!(d.contains(note), "{args:?}: {d}");
    }
    assert_eq!(fx.status(&fx.a, "1"), "todo");
}

/// Every long flag of the read commands prints what its short form prints,
/// and each pair changes the output, so neither spelling is ignored.
#[test]
fn long_read_flags_match_their_short_forms() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    let add = |args: &[&str]| {
        fx.yman(&fx.a).arg("add").args(args).assert().success();
    };
    add(&["Epic", "-t", "epic"]);
    add(&["Step one", "-p", "2", "--relate", "1", "-m", "body one"]);
    add(&["Step two", "-p", "3", "--relate", "1"]);
    add(&["Closed step", "--relate", "1"]);
    fx.yman(&fx.a).args(["done", "4"]).assert().success();
    for n in 1..=3 {
        fx.yman(&fx.a)
            .args(["comment", "1", "-m", &format!("note {n}")])
            .assert()
            .success();
    }

    let run = |args: &[&str]| -> String {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        stdout(&out)
    };
    for (base, short, long) in [
        (&["ls"][..], &["-a"][..], &["--all"][..]),
        (&["ls"], &["-q", "step"], &["--grep", "step"]),
        (&["ls"], &["-n", "1"], &["--limit", "1"]),
        (&["ls"], &["-l"], &["--long"]),
        (&["plan", "1"], &["-a"], &["--all"]),
        (&["plan", "1"], &["-n", "1"], &["--limit", "1"]),
        (&["plan", "1"], &["-l"], &["--long"]),
        (&["show", "1"], &["-n", "1"], &["--comments", "1"]),
        (&["log"], &["-n", "2"], &["--number", "2"]),
    ] {
        let plain = run(base);
        let with_short = run(&[base, short].concat());
        let with_long = run(&[base, long].concat());
        assert_ne!(with_short, plain, "{base:?} {short:?} changes nothing");
        assert_eq!(with_long, with_short, "{base:?}: {long:?} vs {short:?}");
    }
}

/// `--message` and `--edit` on `add` and `comment` do what `-m` and `-e` do.
#[test]
fn long_message_and_edit_flags_write_the_task() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    fx.yman(&fx.a)
        .args(["add", "Fix login", "--message", "OAuth breaks"])
        .assert()
        .success();
    assert_eq!(
        fx.read(&fx.task_dir(&fx.a, "1").join("t.md")),
        "# Fix login\n\nOAuth breaks\n"
    );

    let editor = fx.editor_writing("ed-long-add", "# Write docs\n\nfrom the editor\n");
    fx.yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["add", "Placeholder", "--edit"])
        .assert()
        .success();
    assert_eq!(fx.title(&fx.a, "2"), "Write docs");

    fx.yman(&fx.a)
        .args(["comment", "1", "--message", "said with --message"])
        .assert()
        .success();
    let editor = fx.editor_writing("ed-long-comment", "said with --edit\n");
    fx.yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["comment", "1", "--edit"])
        .assert()
        .success();
    let d = fx.read(&fx.task_dir(&fx.a, "1").join("d.md"));
    assert!(d.contains("said with --message"), "{d}");
    assert!(d.contains("said with --edit"), "{d}");
}

/// `EDITOR="code --wait"`: the value is split on whitespace, the first word
/// is the program, and the file comes after the rest.
#[cfg(unix)]
#[test]
fn an_editor_with_arguments_is_split_on_whitespace() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let log = fx.tmp.path().join("editor-args.log");
    let editor = fx.script(
        "ed-args",
        &format!(
            "printf '%s\\n' \"$@\" > '{}'\nfor f; do :; done\nprintf '# Repair login\\n' > \"$f\"\n",
            log.display()
        ),
    );

    let out = fx
        .yman(&fx.a)
        .env("EDITOR", format!("{}  --wait   -n", editor.display()))
        .args(["edit", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let t_md = fx.a.join(".yman/5.1.fix-login/t.md");
    assert_eq!(fx.read(&log), format!("--wait\n-n\n{}\n", t_md.display()));
    assert_eq!(fx.title(&fx.a, "1"), "Repair login");
}

/// An editor that cannot be started is named, without its arguments, and
/// the file is left alone.
#[test]
fn an_editor_that_cannot_start_is_named() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let missing = fx.tmp.path().join("no-such-editor");

    let out = fx
        .yman(&fx.a)
        .env("EDITOR", format!("{} --wait", missing.display()))
        .args(["edit", "1"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with(&format!(
            "error: cannot run editor \"{}\": ",
            missing.display()
        )),
        "{}",
        stderr(&out)
    );
    assert_eq!(fx.title(&fx.a, "1"), "Fix login");
}

/// `refresh --quiet` is what the hooks run: it does its work and prints
/// nothing at all, on stdout or stderr, whatever it finds.
#[test]
fn refresh_quiet_says_nothing() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    let quiet = || {
        let out = fx
            .yman(&fx.a)
            .args(["refresh", "--quiet"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(stdout(&out), "");
        assert_eq!(stderr(&out), "");
    };

    // Up to date: no "up to date".
    quiet();

    // Behind but dirty: skipped, without the note.
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);
    let t_md = fx.a.join(".yman/5.1.a-one/t.md");
    fx.write(&t_md, "# A one\n\nmid-edit\n");
    quiet();
    assert!(!fx.has_task(&fx.a, "2"));

    // Behind and clean: applied, without the note.
    fx.git(&fx.a, &["-C", ".yman", "checkout", "--", "."]);
    quiet();
    assert_eq!(fx.title(&fx.a, "2"), "B two");

    // Diverged: skipped, without the note.
    fx.yman(&fx.a).args(["add", "A three"]).assert().success();
    fx.yman(&fx.b).args(["add", "B four"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);
    quiet();
    assert_eq!(fx.title(&fx.a, "3"), "A three");
}

/// The refresh in front of an ordinary command fails — here the `.yman`
/// index is locked — and the command runs anyway, after a warning.
#[test]
fn a_failing_lazy_refresh_warns_and_the_command_runs() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);

    let gitdir = fx.git(&fx.a, &["-C", ".yman", "rev-parse", "--absolute-git-dir"]);
    let lock = std::path::Path::new(&gitdir).join("index.lock");
    fx.write(&lock, "");
    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.starts_with("warning: refresh failed: git merge failed: "),
        "{err}"
    );
    for line in err.lines() {
        assert!(
            ["warning: ", "error: ", "note: ", "  "]
                .iter()
                .any(|p| line.starts_with(p)),
            "unprefixed stderr line {line:?} in {err}"
        );
    }
    let text = stdout(&out);
    assert!(text.contains("A one") && !text.contains("B two"), "{text}");

    std::fs::remove_file(&lock).unwrap();
    let text = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());
    assert!(text.contains("B two"), "{text}");
}

/// Two trackers created apart share no history; `sync` refuses to merge them
/// and prints the way out, which works.
#[test]
fn sync_refuses_an_unrelated_history() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "From A"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["init", "--offline"])
        .assert()
        .success();
    fx.yman(&fx.b).args(["add", "From B"]).assert().success();
    let before = origin_tasks(&fx);

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim_end(),
        "error: task history unrelated to origin refs/tasks/main; re-init from remote:  rm -rf .yman && git update-ref -d refs/yman/local && yman init"
    );
    assert_eq!(origin_tasks(&fx), before);

    std::fs::remove_dir_all(fx.b.join(".yman")).unwrap();
    fx.git(&fx.b, &["update-ref", "-d", "refs/yman/local"]);
    fx.yman(&fx.b).arg("init").assert().success();
    assert_eq!(fx.title(&fx.b, "1"), "From A");
}

/// A fetch that fails for any reason but a missing task ref stops `sync`
/// with git's reason printed above `fetch failed`.
#[test]
fn sync_reports_a_failed_fetch() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "A one"]).assert().success();
    let local = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);
    let missing = fx.tmp.path().join("missing.git");
    fx.git(
        &fx.a,
        &["remote", "set-url", "origin", missing.to_str().unwrap()],
    );

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(err.ends_with("\nerror: fetch failed\n"), "{err}");
    assert!(
        err.contains(missing.to_str().unwrap()),
        "git's reason: {err}"
    );
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), local);
}

/// B holds a sync merge stopped on a conflict in task 1's `m.yml`: A moved
/// the task to doing, B to done.
fn conflicted(fx: &Fx) {
    fx.shared(|| {
        fx.v1_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });
    fx.yman(&fx.a).args(["start", "1"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).args(["done", "1"]).assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
}

/// B holds a sync merge stopped on a conflict on a version 2 tracker, the
/// shape every new tracker has: A closed task 1, which moved its folder to
/// `done/`, while B started it, which edited `m.yml` where it stood.
fn conflicted_v2(fx: &Fx) {
    fx.shared_titles(&["Fix login"]);
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    assert_eq!(fx.task_rel(&fx.a, "1"), "done/5.1.fix-login");
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).args(["start", "1"]).assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("note: unmerged files:\n  done/5.1.fix-login/m.yml\n"),
        "{}",
        stderr(&out)
    );
}

/// Settle `conflicted` B's `m.yml` by keeping B's side, `done`.
fn resolve_to_done(fx: &Fx) {
    fx.git(
        &fx.b,
        &[
            "-C",
            ".yman",
            "checkout",
            "--ours",
            "--",
            "5.1.fix-login/m.yml",
        ],
    );
}

/// A setext heading in a comment is `=======` on a line of its own. It is
/// content, not a conflict marker, so it must not hold `sync --continue` back
/// once the real conflict is resolved.
#[test]
fn continue_ignores_a_setext_heading_in_task_content() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v1_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "Summary\n======="])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    let d_md = fx.read(&fx.b.join(".yman/5.1.fix-login/d.md"));
    assert!(d_md.contains("\nSummary\n=======\n"), "{d_md}");
    fx.yman(&fx.a).args(["start", "1"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).args(["done", "1"]).assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));

    resolve_to_done(&fx);
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(fx.status(&fx.b, "1"), "done");
}

/// B holds a sync merge stopped on a text conflict in task 1's `t.md` (`d.md`
/// is union-merged and never conflicts): both sides rewrote the last body
/// line under a shared `Summary` setext heading, so the file holds that
/// heading's `=======` and git's own separator.
fn conflicted_t_md_with_setext_heading(fx: &Fx) -> std::path::PathBuf {
    let body = |last: &str| format!("Summary\n=======\n\n{last}");
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Fix login", "-m", &body("lead")])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["set", "1", "--body", &body("from A")])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["set", "1", "--body", &body("from B")])
        .assert()
        .success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let t_md =
        fx.b.join(".yman")
            .join(fx.task_rel(&fx.b, "1"))
            .join("t.md");
    let text = fx.read(&t_md);
    assert!(text.contains("<<<<<<< "), "{text}");
    assert_eq!(
        text.lines().filter(|l| *l == "=======").count(),
        2,
        "{text}"
    );
    t_md
}

/// The user deletes git's `<<<<<<<` and `>>>>>>>` lines but leaves its
/// separator: it is a second bare `=======` beside the heading's, so the
/// merge is still unresolved.
#[test]
fn continue_refuses_a_left_over_separator_beside_a_shared_setext_heading() {
    let fx = Fx::new();
    let t_md = conflicted_t_md_with_setext_heading(&fx);
    let text = fx.read(&t_md);
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with("<<<<<<< ") && !l.starts_with(">>>>>>> "))
        .collect();
    fx.write(&t_md, &(kept.join("\n") + "\n"));

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
}

/// Resolved properly: all three of git's lines go, the heading stays.
#[test]
fn continue_accepts_a_resolved_t_md_that_keeps_its_setext_heading() {
    let fx = Fx::new();
    let t_md = conflicted_t_md_with_setext_heading(&fx);
    let text = fx.read(&t_md);
    let lines: Vec<&str> = text.lines().collect();
    let git_separator = lines.iter().rposition(|l| *l == "=======").unwrap();
    let kept: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(i, l)| {
            *i != git_separator && !l.starts_with("<<<<<<< ") && !l.starts_with(">>>>>>> ")
        })
        .map(|(_, l)| *l)
        .collect();
    let resolved = kept.join("\n") + "\n";
    assert!(resolved.contains("Summary\n=======\n"), "{resolved}");
    fx.write(&t_md, &resolved);

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
}

/// Identical re-applied changes stage nothing. Git words that differently
/// when an untracked or an unstaged file sits elsewhere in `.yman`; all three
/// are success.
#[test]
fn identical_commit_with_untracked_or_unstaged_files_succeeds() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let set = || {
        let out = fx
            .yman(&fx.a)
            .args(["state", "set", "-m", "X"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    };
    set();

    let scratch = fx.a.join(".yman/scratch.txt");
    fx.write(&scratch, "scratch\n");
    set();
    std::fs::remove_file(&scratch).unwrap();

    let t_md = fx.a.join(".yman/5.1.fix-login/t.md");
    let mut text = fx.read(&t_md);
    text.push_str("unsaved line\n");
    fx.write(&t_md, &text);
    set();
    let porcelain = fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]);
    assert!(porcelain.contains("t.md"), "{porcelain}");
}

/// The merge stopped, then yman could not record the conflicts. The user is
/// still mid-merge, so that is exit 3 with a way out, not exit 1.
#[test]
fn a_failure_after_the_merge_stops_keeps_exit_3() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v1_config(&fx.a);
        fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    });
    fx.yman(&fx.a).args(["start", "1"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).args(["done", "1"]).assert().success();
    let gitdir = fx.git(&fx.b.join(".yman"), &["rev-parse", "--absolute-git-dir"]);
    std::fs::create_dir(std::path::Path::new(gitdir.trim()).join("YMAN_MARKED")).unwrap();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.contains(
            "error: merge stopped with conflicts, but yman could not list them: cannot write "
        ),
        "{err}"
    );
    assert!(
        err.ends_with("; resolve then: yman sync --continue  (or: yman sync --abort)\n"),
        "{err}"
    );
    fx.yman(&fx.b).args(["sync", "--abort"]).assert().success();
}

/// On a version 2 tracker the conflict is in the archived folder; resolving it
/// to `doing` and continuing leaves the folder under `done/`, and the next
/// `set --status` puts it where its status says.
#[test]
fn v2_conflict_continue_then_set_relocates_the_folder() {
    let fx = Fx::new();
    conflicted_v2(&fx);
    let mpath = fx.b.join(".yman/done/5.1.fix-login/m.yml");
    let marked = fx.read(&mpath);
    assert!(marked.contains("<<<<<<<"), "{marked}");
    fx.git(
        &fx.b,
        &[
            "-C",
            ".yman",
            "checkout",
            "--theirs",
            "--",
            "done/5.1.fix-login/m.yml",
        ],
    );
    // Take A's side (`done`) and rewrite its status to B's `doing`.
    let theirs = fx.read(&mpath);
    let resolved: String = theirs.replace("status: done", "status: doing");
    fx.write(&mpath, &resolved);

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.status(&fx.b, "1"), "doing");
    assert_eq!(fx.task_rel(&fx.b, "1"), "done/5.1.fix-login");

    let out = fx
        .yman(&fx.b)
        .args(["set", "1", "--status", "doing"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.task_rel(&fx.b, "1"), "5.1.fix-login");
    assert_eq!(fx.status(&fx.b, "1"), "doing");
    assert!(!fx.b.join(".yman/done/5.1.fix-login").exists());

    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(fx.status(&fx.a, "1"), "doing");
}

/// `--abort` on a version 2 conflict puts the pre-merge tree back: B's task
/// is still open, in its own folder, with no markers.
#[test]
fn v2_conflict_abort_restores_the_pre_merge_tree() {
    let fx = Fx::new();
    conflicted_v2(&fx);
    let out = fx.yman(&fx.b).args(["sync", "--abort"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim_end(), "merge aborted");
    assert_eq!(fx.task_rel(&fx.b, "1"), "5.1.fix-login");
    assert_eq!(fx.status(&fx.b, "1"), "doing");
    assert!(
        !fx.read(&fx.b.join(".yman/5.1.fix-login/m.yml"))
            .contains("<<<<<<<")
    );
    assert!(!fx.b.join(".yman/done").exists());
}

/// A plain `sync` while its own merge is unresolved is exit 3, and names
/// both ways out.
#[test]
fn sync_during_an_unresolved_merge_is_exit_3() {
    let fx = Fx::new();
    conflicted(&fx);
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim_end(),
        "error: merge in progress; resolve then: yman sync --continue  (or --abort)"
    );
}

/// `--continue` refuses a resolution that leaves a task unloadable, or a
/// file of the task with markers in it, and stays at exit 3 until it is fixed.
#[test]
fn continue_refuses_an_invalid_task() {
    let fx = Fx::new();
    conflicted(&fx);
    let mpath = fx.b.join(".yman/5.1.fix-login/m.yml");
    let t_md = fx.b.join(".yman/5.1.fix-login/t.md");
    let cont = || {
        fx.yman(&fx.b)
            .args(["sync", "--continue"])
            .output()
            .unwrap()
    };

    // Markers gone, but what is left is not an m.yml.
    fx.write(&mpath, "status: [\n");
    let out = cont();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with("error: conflict markers or invalid task in 5.1.fix-login: "),
        "{}",
        stderr(&out)
    );

    // m.yml settled, but markers pasted into a file git never conflicted on.
    resolve_to_done(&fx);
    let text = fx.read(&t_md);
    fx.write(
        &t_md,
        &format!("{text}<<<<<<< ours\nmine\n=======\ntheirs\n>>>>>>> theirs\n"),
    );
    let out = cont();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim_end(),
        "error: conflict markers or invalid task in 5.1.fix-login: t.md still has merge markers"
    );

    fx.write(&t_md, &text);
    let out = cont();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.status(&fx.b, "1"), "done");
}

/// `sync --continue --no-push` commits the merge and stops there: no push is
/// attempted and origin is untouched until the next `sync`.
#[cfg(unix)]
#[test]
fn continue_no_push_commits_the_merge_and_stops() {
    let fx = Fx::new();
    conflicted(&fx);
    resolve_to_done(&fx);
    let before = origin_tasks(&fx);

    let spawned = fx.git_spawn_log(&fx.b, &["sync", "--continue", "--no-push"]);
    assert!(!spawned.iter().any(|s| s == "push"), "{spawned:?}");
    assert_eq!(origin_tasks(&fx), before);
    let parents = fx.git(
        &fx.b,
        &["rev-list", "--parents", "-n", "1", "refs/yman/local"],
    );
    assert_eq!(parents.split(' ').count(), 3, "a merge commit: {parents}");
    assert_eq!(fx.status(&fx.b, "1"), "done");

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        origin_tasks(&fx),
        fx.git(&fx.b, &["rev-parse", "refs/yman/local"])
    );
}

/// Origin moves while B is resolving: the merge is committed, its push is
/// rejected, and the next `sync` merges again and publishes.
#[test]
fn origin_moving_while_a_merge_is_finished_is_reported() {
    let fx = Fx::new();
    conflicted(&fx);
    fx.yman(&fx.a).args(["add", "Meanwhile"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let moved = origin_tasks(&fx);
    resolve_to_done(&fx);

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).trim_end(),
        "error: origin moved while finishing the merge; run: yman sync"
    );
    assert_eq!(origin_tasks(&fx), moved);
    let text = stdout(&fx.yman(&fx.b).arg("status").output().unwrap());
    assert!(!text.contains("merge:"), "the merge is committed: {text}");

    fx.yman(&fx.b).arg("sync").assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    assert_eq!(fx.status(&fx.a, "1"), "done");
    assert_eq!(fx.title(&fx.b, "2"), "Meanwhile");
}

/// Distinct folders holding id 1 in origin's published tree.
fn id1_folders(fx: &Fx) -> usize {
    let tree = fx.git(
        &fx.remote,
        &["ls-tree", "-r", "--name-only", "refs/tasks/main"],
    );
    let mut folders: Vec<String> = Vec::new();
    for line in tree.lines() {
        let parts: Vec<&str> = line.split('/').collect();
        let folder = if parts[0].starts_with("5.1.") {
            parts[0]
        } else if parts.len() > 1 && parts[1].starts_with("5.1.") {
            parts[1]
        } else {
            continue;
        };
        if !folders.iter().any(|f| f == folder) {
            folders.push(folder.to_string());
        }
    }
    folders.len()
}

/// A file a merge left under a moved folder is not moved over one of the
/// same name the other side already put there: the warning names both, and
/// the collision stops the merge (exit 3) instead of pushing a split task.
#[test]
fn a_left_behind_file_is_not_moved_over_an_existing_one() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);

    // A retitles, and a stray file lands in the new folder by hand, so the
    // two `m.yml` merge cleanly and only the files collide.
    fx.yman(&fx.a)
        .args(["set", "1", "--title", "Repair login"])
        .assert()
        .success();
    fx.write(&fx.a.join(".yman/5.1.repair-login/f/trace.txt"), "from A\n");
    let ours = fx.b.join("trace.txt");
    fx.write(&ours, "from B\n");
    fx.yman(&fx.b)
        .args(["attach", "1", ours.to_str().unwrap()])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let published = origin_tasks(&fx);

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        "warning: 5.1.fix-login/f/trace.txt not moved; 5.1.repair-login/f/trace.txt already exists\nerror: task 1 is split: 5.1.fix-login holds file(s) 5.1.repair-login already has; keep one copy of each in 5.1.repair-login, delete 5.1.fix-login, then: yman sync --continue  (or: yman sync --abort)\n"
    );
    assert_eq!(origin_tasks(&fx), published);
    assert_eq!(id1_folders(&fx), 1);
    // Neither copy is lost: B's stays where the merge left it.
    assert_eq!(
        fx.read(&fx.b.join(".yman/5.1.repair-login/f/trace.txt")),
        "from A\n"
    );
    assert_eq!(
        fx.read(&fx.b.join(".yman/5.1.fix-login/f/trace.txt")),
        "from B\n"
    );

    // The user keeps A's copy.
    std::fs::remove_file(fx.b.join(".yman/5.1.fix-login/f/trace.txt")).unwrap();
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(id1_folders(&fx), 1);
    let tree = fx.git(
        &fx.remote,
        &["ls-tree", "-r", "--name-only", "refs/tasks/main"],
    );
    assert!(tree.contains("5.1.repair-login/f/trace.txt"), "{tree}");
    assert!(!tree.contains("5.1.fix-login/"), "{tree}");
    assert_eq!(
        fx.task_dirs(&fx.b),
        [std::path::PathBuf::from("5.1.repair-login")]
    );
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.a).args(["show", "1"]).assert().success();
}

/// A clean merge is checked for two folders for one id before it is
/// committed, as `--continue` always did.
#[test]
fn a_clean_merge_with_two_folders_for_one_id_is_not_pushed() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);

    let src = fx.b.join(".yman/5.1.fix-login");
    let copy = fx.b.join(".yman/5.1.copy");
    fx.write(&copy.join("t.md"), &fx.read(&src.join("t.md")));
    fx.write(&copy.join("m.yml"), &fx.read(&src.join("m.yml")));
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let published = origin_tasks(&fx);

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(
            "duplicate task id 1: 5.1.copy, 5.1.fix-login; delete one folder, then: yman sync --continue"
        ),
        "{}",
        stderr(&out)
    );
    assert_eq!(origin_tasks(&fx), published);

    std::fs::remove_dir_all(&copy).unwrap();
    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let tree = fx.git(
        &fx.remote,
        &["ls-tree", "-r", "--name-only", "refs/tasks/main"],
    );
    assert!(tree.contains("5.2.other/"), "{tree}");
    assert!(!tree.contains("5.1.copy/"), "{tree}");
}

/// Past the fetch, sync names the remote by the sha it read, never by
/// `refs/yman/remote`, so a fetch running alongside cannot move what the
/// renumber and the merge look at.
#[test]
fn sync_names_refs_yman_remote_only_to_pin_it() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.a).args(["add", "A two"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();

    let log = fx.tmp.path().join("git-calls");
    let out = fx
        .yman_shimmed(
            &fx.b,
            &format!("printf '%s\\n' \"$*\" >> '{}'", log.display()),
        )
        .args(["sync", "--no-push"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("renumbered 2 -> 3"),
        "{}",
        stdout(&out)
    );
    let calls = fx.read(&log);
    let lines: Vec<&str> = calls.lines().collect();
    let fetch = lines.iter().position(|l| l.contains(" fetch ")).unwrap();
    let after = &lines[fetch + 1..];
    let named: Vec<&&str> = after
        .iter()
        .filter(|l| l.contains("refs/yman/remote"))
        .collect();
    assert_eq!(named.len(), 1, "{named:?}");
    assert!(
        named[0].ends_with("rev-parse -q --verify refs/yman/remote"),
        "{named:?}"
    );
    assert!(after.iter().any(|l| l.contains(" merge ")), "{after:?}");
}

/// A rejoin that fails part-way leaves the merge in progress (exit 3). Plain
/// `sync` refuses to touch it, and `--continue` finishes the move, so origin
/// never sees a task folder without `m.yml`.
#[test]
fn a_rejoin_that_fails_once_is_finished_by_continue() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);
    fx.yman(&fx.a)
        .args(["set", "1", "--title", "Repair login"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    for name in ["a.txt", "b.txt"] {
        let src = fx.b.join(name);
        fx.write(&src, "x\n");
        fx.yman(&fx.b)
            .args(["attach", "1", src.to_str().unwrap()])
            .assert()
            .success();
    }
    let published = origin_tasks(&fx);

    let count = fx.tmp.path().join("mv-count");
    let body = format!(
        "if [ \"$sub\" = mv ]; then\n\
         n=$(cat '{c}' 2>/dev/null || echo 0); n=$((n+1)); echo $n > '{c}'\n\
         if [ $n = 2 ]; then echo 'shim: mv refused' >&2; exit 1; fi\n\
         fi",
        c = count.display()
    );
    let out = fx.yman_shimmed(&fx.b, &body).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("git mv failed: shim: mv refused; the merge is still in progress; fix that, then: yman sync --continue  (or: yman sync --abort)"),
        "{}",
        stderr(&out)
    );
    assert_eq!(origin_tasks(&fx), published);
    fx.git(
        &fx.b.join(".yman"),
        &["rev-parse", "-q", "--verify", "MERGE_HEAD"],
    );

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out)
            .contains("merge in progress; resolve then: yman sync --continue  (or --abort)"),
        "{}",
        stderr(&out)
    );
    assert_eq!(origin_tasks(&fx), published);

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out)
            .contains("note: moved 1 file(s) left under 5.1.fix-login into 5.1.repair-login"),
        "{}",
        stderr(&out)
    );
    let tree = fx.git(
        &fx.remote,
        &["ls-tree", "-r", "--name-only", "refs/tasks/main"],
    );
    assert!(tree.contains("5.1.repair-login/f/a.txt"), "{tree}");
    assert!(tree.contains("5.1.repair-login/f/b.txt"), "{tree}");
    assert!(!tree.contains("5.1.fix-login/"), "{tree}");
    let paths: Vec<&str> = tree.lines().collect();
    let mut folders: Vec<&str> = paths
        .iter()
        .filter(|p| p.starts_with("5."))
        .map(|p| p.split('/').next().unwrap())
        .collect();
    folders.dedup();
    for f in folders {
        assert!(
            paths.contains(&format!("{f}/m.yml").as_str()),
            "{f}: {tree}"
        );
    }
    assert_eq!(fx.git(&fx.b.join(".yman"), &["status", "--porcelain"]), "");
}

/// The `m.yml` merge driver run by hand, outside any repository: a field-wise
/// merge, a conflict it leaves to git's markers, and a fallback that fails.
#[test]
fn merge_driver_runs_directly() {
    let fx = Fx::new();
    let dir = tempfile::tempdir().unwrap();
    let meta = |status: &str, tags: &[&str]| {
        let mut text = format!("status: {status}\n");
        if tags.is_empty() {
            text.push_str("tags: []\n");
        } else {
            text.push_str("tags:\n");
            for t in tags {
                text.push_str(&format!("- {t}\n"));
            }
        }
        text.push_str(
            "assignee: null\ncreated: 2026-01-01T00:00:00Z\nupdated: 2026-01-01T00:00:00Z\n\
             attachments: []\nlinks: []\nrelated: []\n",
        );
        text
    };
    let files = |base: &str, ours: &str, theirs: &str| {
        for (name, text) in [("base", base), ("ours", ours), ("theirs", theirs)] {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
    };
    let driver = || {
        fx.yman(dir.path())
            .args(["merge-driver", "base", "ours", "theirs"])
            .output()
            .unwrap()
    };

    // Disjoint fields: merged, exit 0.
    files(
        &meta("todo", &[]),
        &meta("doing", &[]),
        &meta("todo", &["ui"]),
    );
    let out = driver();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    let merged = fx.read(&dir.path().join("ours"));
    assert!(merged.contains("status: doing\n"), "{merged}");
    assert!(merged.contains("tags:\n- ui\n"), "{merged}");

    // The same field changed on both sides: git's markers, exit 1.
    files(&meta("todo", &[]), &meta("doing", &[]), &meta("done", &[]));
    let out = driver();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let marked = fx.read(&dir.path().join("ours"));
    assert!(marked.contains("<<<<<<< ours\n"), "{marked}");
    assert!(marked.contains(">>>>>>> theirs\n"), "{marked}");

    // Unparsable and binary: `git merge-file` itself fails.
    files(&meta("todo", &[]), "status: [\0\n", &meta("done", &[]));
    let out = driver();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(err.ends_with("\nerror: git merge-file failed\n"), "{err}");
}

/// With no `git` on `PATH`, both the wrapped calls and the `yman git`
/// passthrough say so.
#[test]
fn a_missing_git_binary_is_named() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let empty = fx.tmp.path().join("empty-path");
    std::fs::create_dir(&empty).unwrap();

    for args in [&["ls"][..], &["git", "--", "status"][..]] {
        let out = fx
            .yman(&fx.a)
            .env("PATH", &empty)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert_eq!(stderr(&out), "error: git not found in PATH\n", "{args:?}");
        assert_eq!(stdout(&out), "", "{args:?}");
    }
}

/// `man --dir` names the directory it could not create, or could not write
/// a page into.
#[test]
fn man_dir_reports_what_it_cannot_write() {
    let fx = Fx::new();
    let nowhere = tempfile::tempdir().unwrap();

    let file = nowhere.path().join("a-file");
    fx.write(&file, "");
    let under_a_file = file.join("man1");
    let out = fx
        .yman(nowhere.path())
        .arg("man")
        .arg("--dir")
        .arg(&under_a_file)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with(&format!(
            "error: cannot create {}: ",
            under_a_file.display()
        )),
        "{}",
        stderr(&out)
    );

    // A directory where the first page goes: no permission bits involved, so
    // this holds for root too.
    let dir = nowhere.path().join("man1");
    std::fs::create_dir_all(dir.join("yman.1")).unwrap();
    let out = fx
        .yman(nowhere.path())
        .arg("man")
        .arg("--dir")
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with(&format!(
            "error: cannot write man pages to {}: ",
            dir.display()
        )),
        "{}",
        stderr(&out)
    );
}

/// `-m` and `-e` are two ways to give the text; asking for both is a usage
/// error, not a silently ignored `-e`.
#[test]
fn comment_message_and_edit_exclude_each_other() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    let before = fx.git(&fx.a.join(".yman"), &["rev-parse", "refs/yman/local"]);

    let out = fx
        .yman(&fx.a)
        .args(["comment", "1", "-m", "x", "-e"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(stderr(&out).contains("--message"), "{}", stderr(&out));
    assert!(stderr(&out).contains("--edit"), "{}", stderr(&out));
    assert!(!fx.task_dir(&fx.a, "1").join("d.md").exists());
    assert_eq!(
        fx.git(&fx.a.join(".yman"), &["rev-parse", "refs/yman/local"]),
        before
    );
}

/// A task removed with `rm` keeps its history in git, and `log <id>` shows
/// it; exit 4 is for an id no commit ever touched.
#[test]
fn log_shows_a_removed_task_and_exits_4_only_without_history() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a)
        .args(["set", "1", "--priority", "2"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["rm", "1", "-f"]).assert().success();

    let out = fx.yman(&fx.a).args(["log", "1"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let text = stdout(&out);
    let lines: Vec<&str> = text.lines().collect();
    assert!(!lines.is_empty(), "{text}");
    assert!(lines[0].contains("task(1): remove \"Fix login\""), "{text}");
    assert!(lines.iter().any(|l| l.contains("task(1): add")), "{text}");

    let out = fx.yman(&fx.a).args(["log", "99"]).output().unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(stderr(&out), "error: task 99 not found\n");

    fx.write(&fx.a.join(".yman/5.7.broken/m.yml"), "status: [\n");
    fx.write(&fx.a.join(".yman/5.7.broken/t.md"), "# Broken\n");
    let out = fx.yman(&fx.a).args(["log", "7"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("task 7 is broken"),
        "{}",
        stderr(&out)
    );
}

// -------------------------------------------------------------------- state

#[test]
fn state_reports_a_state_file_it_cannot_read_or_write() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    std::fs::create_dir(fx.a.join(".yman/state.md")).unwrap();
    let before = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);

    let out = fx.yman(&fx.a).arg("state").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with("error: cannot read "),
        "{}",
        stderr(&out)
    );
    assert!(stderr(&out).contains("state.md: "), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");

    let out = fx
        .yman(&fx.a)
        .args(["state", "set", "-m", "x"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with("error: cannot write "),
        "{}",
        stderr(&out)
    );
    assert!(stderr(&out).contains("state.md: "), "{}", stderr(&out));
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), before);
}

#[test]
fn state_absent_prints_note() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let out = fx.yman(&fx.a).arg("state").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out)
            .contains("note: no project state yet; write one with yman state set -m <text>"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn state_set_and_read() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Task one"]).assert().success();
    let before = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());

    let out = fx
        .yman(&fx.a)
        .args(["state", "set", "-m", "  wip: task 1  "])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "state updated\n");

    let out = fx.yman(&fx.a).arg("state").output().unwrap();
    assert_eq!(stdout(&out), "wip: task 1\n");
    assert_eq!(stderr(&out), "");

    let subject = fx.git(&fx.a.join(".yman"), &["log", "-1", "--format=%s"]);
    assert_eq!(subject.trim(), "yman: state");
    let after = stdout(&fx.yman(&fx.a).arg("ls").output().unwrap());
    assert_eq!(before, after);
}

#[test]
fn state_set_body_file_stdin_overwrites() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["state", "set", "-m", "first"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["state", "set", "--body-file", "-"])
        .write_stdin("# Now\n\n- second\n")
        .assert()
        .success();
    let out = fx.yman(&fx.a).arg("state").output().unwrap();
    assert_eq!(stdout(&out), "# Now\n\n- second\n");

    let file = fx.a.join("body.txt");
    fx.write(&file, "from a file");
    fx.yman(&fx.a)
        .args(["state", "set", "--body-file"])
        .arg(&file)
        .assert()
        .success();
    let out = fx.yman(&fx.a).arg("state").output().unwrap();
    assert_eq!(stdout(&out), "from a file\n");

    // The same text again is a no-op, not a failure, and adds no commit.
    let head = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);
    fx.yman(&fx.a)
        .args(["state", "set", "-m", "from a file"])
        .assert()
        .success();
    assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), head);
}

#[test]
fn state_set_rejects_empty_and_missing_text() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    let out = fx
        .yman(&fx.a)
        .args(["state", "set", "-m", "  "])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(stderr(&out).contains("empty state"), "{}", stderr(&out));

    let out = fx.yman(&fx.a).args(["state", "set"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));

    let out = fx
        .yman(&fx.a)
        .args(["state", "set", "-m", "x", "--body-file", "-"])
        .write_stdin("y")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
}

#[test]
fn state_syncs_between_clones() {
    let fx = Fx::new();
    fx.shared_titles(&[]);
    fx.yman(&fx.a)
        .args(["state", "set", "-m", "shared state"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("state").output().unwrap();
    assert_eq!(stdout(&out), "shared state\n");
}

#[test]
fn state_conflict_keeps_exit_3() {
    let fx = Fx::new();
    fx.shared_titles(&[]);
    fx.yman(&fx.a)
        .args(["state", "set", "-m", "from a"])
        .assert()
        .success();
    fx.yman(&fx.b)
        .args(["state", "set", "-m", "from b"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(stderr(&out).contains("state.md"), "{}", stderr(&out));

    // Reading still works; writing is refused until the merge is resolved.
    let out = fx.yman(&fx.b).arg("state").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        std::fs::read_to_string(fx.b.join(".yman/state.md")).unwrap()
    );
    let out = fx
        .yman(&fx.b)
        .args(["state", "set", "-m", "nope"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert_eq!(stderr(&out), MERGE_PENDING);

    fx.write(&fx.b.join(".yman/state.md"), "resolved\n");
    fx.yman(&fx.b)
        .args(["sync", "--continue"])
        .assert()
        .success();
    let out = fx.yman(&fx.b).arg("state").output().unwrap();
    assert_eq!(stdout(&out), "resolved\n");
}

// ------------------------------------------- the harness itself

/// The fixture pins the two places `GIT_CONFIG_GLOBAL` does not cover: the XDG
/// `git/ignore` and `git/attributes`, and the system attributes file.
#[test]
fn sandbox_pins_xdg_config_and_system_attributes() {
    let fx = Fx::new();
    let mut cmd = std::process::Command::new("sh");
    cmd.args([
        "-c",
        "printf '%s|%s' \"$XDG_CONFIG_HOME\" \"$GIT_ATTR_NOSYSTEM\"",
    ]);
    fx.sandbox(&mut cmd);
    let out = cmd.output().unwrap();
    let got = stdout(&out);
    assert_eq!(got, format!("{}|1", fx.home().join(".config").display()));
    assert!(
        std::path::Path::new(got.split('|').next().unwrap()).starts_with(fx.tmp.path()),
        "XDG_CONFIG_HOME is outside the tempdir: {got}"
    );
}

/// (path from the repository root, text of its first git or yman call, starts yman)
const ISOLATED_SCRIPTS: [(&str, &str, bool); 5] = [
    ("scripts/spike-symref.sh", "git init", false),
    ("scripts/synthetic-project.sh", "\"$yman\" \"$@\"", true),
    ("skills/yman/evals/fixture.sh", "git init", true),
    ("skills/yman/evals/run.sh", "$here/fixture.sh", true),
    ("skills/yman/evals/selftest.sh", "$here/fixture.sh", true),
];

/// `LEAKY_ENV` is the source of truth; the fixture and the scripts keep
/// copies, and a name missing from one lets the developer's environment in.
/// Each name must be unset on a top-level line before the script's first git
/// or yman call; one inside a function or subshell does not count.
#[test]
fn scrubbed_env_and_script_unsets_cover_leaky_env() {
    fn leaky_env() -> Vec<String> {
        let src = include_str!("../src/git.rs");
        let from = src
            .find("pub const LEAKY_ENV")
            .expect("LEAKY_ENV not found");
        let decl = &src[from..];
        let decl = &decl[..decl.find("];").expect("LEAKY_ENV has no end")];
        let decl = &decl[decl.find("= [").expect("LEAKY_ENV has no list") + 3..];
        let names: Vec<String> = decl
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect();
        assert!(
            names.iter().any(|n| n == "GIT_DIR"),
            "parse broke: {names:?}"
        );
        assert!(
            names.iter().any(|n| n == "GIT_NAMESPACE"),
            "parse broke: {names:?}"
        );
        assert!(names.len() >= 16, "parse broke: {names:?}");
        names
    }
    fn unset_names(script: &str) -> Vec<(usize, String)> {
        let mut logical = Vec::new();
        let mut cur = String::new();
        let mut start = 0usize;
        for (idx, line) in script.lines().enumerate() {
            if cur.is_empty() {
                start = idx + 1;
            }
            match line.strip_suffix('\\') {
                Some(head) => {
                    cur.push_str(head);
                    cur.push(' ');
                }
                None => {
                    cur.push_str(line);
                    logical.push((start, std::mem::take(&mut cur)));
                }
            }
        }
        if !cur.is_empty() {
            logical.push((start, cur));
        }
        logical
            .into_iter()
            .filter(|(_, l)| l.starts_with("unset "))
            .flat_map(|(line, l)| {
                l.split_whitespace()
                    .skip(1)
                    .take_while(|name| !name.starts_with('#'))
                    .map(move |name| (line, name.to_string()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    let leaky = leaky_env();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let evals_present = root.join("skills/yman/evals").is_dir();
    for name in &leaky {
        assert!(
            common::SCRUBBED_ENV.contains(&name.as_str()),
            "SCRUBBED_ENV misses {name}"
        );
    }
    for (path, first_call, starts_yman) in ISOLATED_SCRIPTS {
        if !evals_present && path.starts_with("skills/yman/evals/") {
            continue;
        }
        let script = std::fs::read_to_string(root.join(path))
            .unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
        let names = unset_names(&script);
        let first = script
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim_start().starts_with('#'))
            .find(|(_, l)| l.contains(first_call))
            .map(|(idx, _)| idx + 1)
            .unwrap_or_else(|| panic!("{path}: first call text {first_call:?} not found"));
        let mut wanted: Vec<&str> = leaky
            .iter()
            .map(String::as_str)
            .chain(common::SCRUBBED_ENV)
            .collect();
        if starts_yman {
            wanted.extend(common::YMAN_ENV);
        }
        for name in wanted {
            let hits: Vec<usize> = names
                .iter()
                .filter(|(_, n)| n.as_str() == name)
                .map(|(line, _)| *line)
                .collect();
            assert!(
                !hits.is_empty() && hits.iter().all(|line| *line < first),
                "{path} must unset {name} on a top-level line before its first call \
                 (line {first}), found at lines {hits:?}"
            );
        }
    }
}

/// Every `*.sh` under `scripts/` and `skills/yman/evals/` either clears the
/// environment itself (`ISOLATED_SCRIPTS`) or is exempt for a stated reason.
/// A new script that starts git or yman and is not classified fails here.
#[test]
fn every_script_is_isolated_or_known_to_need_nothing() {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "sh") {
                out.push(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }

    const EXEMPT_SCRIPTS: [(&str, &str); 5] = [
        (
            "scripts/book.sh",
            "starts neither git nor yman; builds the docs site",
        ),
        (
            "scripts/package.sh",
            "runs `yman completions` and `yman man`, answered before a backend is chosen, \
             and `git log -1` in the repository for the tarball time",
        ),
        ("skills/yman/evals/lib.sh", "sourced by a cleaned runner"),
        (
            "skills/yman/evals/v2-config.sh",
            "sourced by a cleaned runner's case setup",
        ),
        (
            "skills/yman/evals/cases/",
            "case setup and grade scripts, started by a cleaned runner",
        ),
    ];

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let evals_present = root.join("skills/yman/evals").is_dir();
    let mut found = Vec::new();
    walk(&root.join("scripts"), root, &mut found);
    if evals_present {
        walk(&root.join("skills/yman/evals"), root, &mut found);
        assert!(
            found.iter().any(|p| p == "skills/yman/evals/fixture.sh"),
            "walk found no eval scripts: {found:?}"
        );
    }

    let isolated: Vec<&str> = ISOLATED_SCRIPTS.iter().map(|(p, _, _)| *p).collect();
    for script in &found {
        if isolated.contains(&script.as_str()) {
            continue;
        }
        let exempt = EXEMPT_SCRIPTS.iter().find(|(p, _)| {
            if p.ends_with('/') {
                script.starts_with(p)
            } else {
                script == p
            }
        });
        match exempt {
            Some((_, why)) => assert!(
                !why.trim().is_empty(),
                "{script} is exempt without a reason"
            ),
            None => panic!(
                "{script} is neither in ISOLATED_SCRIPTS nor listed as exempt: \
                 classify whether it starts git or yman"
            ),
        }
    }
    for (path, _, _) in ISOLATED_SCRIPTS {
        if !evals_present && path.starts_with("skills/yman/evals/") {
            continue;
        }
        assert!(
            root.join(path).is_file(),
            "ISOLATED_SCRIPTS lists a missing script: {path}"
        );
    }
    for (path, _) in EXEMPT_SCRIPTS {
        if !evals_present && path.starts_with("skills/yman/evals/") {
            continue;
        }
        assert!(
            root.join(path).exists(),
            "EXEMPT_SCRIPTS lists a missing path: {path}"
        );
    }
}

/// The `YMAN_*` names the binary reads from its environment are exactly
/// `YMAN_ENV`, which the fixture scrubs and the scripts unset.
#[test]
fn yman_env_lists_every_variable_the_binary_reads() {
    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Every `"YMAN_[A-Z_]+"` string literal, found without a regex crate.
    fn literals(text: &str) -> Vec<String> {
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i + 6 <= bytes.len() {
            if &bytes[i..i + 6] == b"\"YMAN_" {
                let start = i + 1;
                let mut j = i + 6;
                while j < bytes.len() && (bytes[j].is_ascii_uppercase() || bytes[j] == b'_') {
                    j += 1;
                }
                if j > i + 6 && j < bytes.len() && bytes[j] == b'"' {
                    out.push(text[start..j].to_string());
                }
                i = j;
            } else {
                i += 1;
            }
        }
        out
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    walk(&root.join("src"), &mut files);
    assert!(
        files.len() > 10,
        "walk found too few source files: {files:?}"
    );

    let excluded = ["YMAN_MARKED", "YMAN_UNIT_SANDBOXED"];
    let mut used = BTreeSet::new();
    for path in &files {
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        for name in literals(&text) {
            if !excluded.contains(&name.as_str()) {
                used.insert(name);
            }
        }
    }
    let listed: BTreeSet<String> = common::YMAN_ENV.iter().map(|s| s.to_string()).collect();
    assert!(
        used.contains("YMAN_URL") && used.contains("YMAN_TOKEN") && used.contains("YMAN_ACTOR"),
        "parse broke: {used:?}"
    );
    assert_eq!(
        used, listed,
        "src/ reads a YMAN_* variable missing from YMAN_ENV, or YMAN_ENV lists one it does not read"
    );
}

/// The eval scripts, started with a dead server address, a foreign `GIT_DIR`
/// and a token in the environment, still build their own tracker and hand the
/// agent only `YMAN_ACTOR=agent`. `run.sh` runs a fake `claude`, never a model.
#[cfg(unix)]
#[test]
fn evals_ignore_a_server_named_in_the_environment() {
    use std::os::unix::fs::PermissionsExt;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    if !root.join("skills/yman/evals").is_dir() {
        skip("skills/yman/evals is not present in this source tree");
        return;
    }
    let prereqs = std::process::Command::new("bash")
        .args([
            "-c",
            "command -v python3 >/dev/null && command -v timeout >/dev/null",
        ])
        .status();
    if !prereqs.is_ok_and(|s| s.success()) {
        skip("bash, python3 or timeout not on PATH");
        return;
    }

    let fx = Fx::new();
    let tmp = fx.tmp.path();
    let decoy = tmp.join("decoy");
    let yman_bin = env!("CARGO_BIN_EXE_yman");

    // A dead address on loopback: any attempt to reach it fails, and the
    // token is a fixed non-secret text.
    let leak = [
        ("YMAN_AUTHOR", "Outer Author"),
        ("YMAN_ACTOR", "Outer Actor"),
        ("YMAN_URL", "http://127.0.0.1:1"),
        ("YMAN_PROJECT", "X"),
        ("YMAN_TOKEN", "dead"),
    ];

    // Inherited `YMAN_*` variables belong to the test harness, not to the
    // runner; clear them before setting `leak` on the child commands.
    let scrub_yman = |cmd: &mut std::process::Command| {
        for (key, _) in std::env::vars_os() {
            if key.to_str().is_some_and(|k| k.starts_with("YMAN_")) {
                cmd.env_remove(&key);
            }
        }
    };

    let eval_dir = tmp.join("eval");
    std::fs::create_dir_all(&eval_dir).unwrap();
    let mut cmd = std::process::Command::new("bash");
    fx.sandbox(&mut cmd);
    scrub_yman(&mut cmd);
    cmd.arg(root.join("skills/yman/evals/fixture.sh"))
        .arg(&eval_dir)
        .arg(yman_bin)
        .env("GIT_DIR", &decoy)
        .env("TMPDIR", tmp);
    for (key, val) in leak {
        cmd.env(key, val);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "fixture.sh failed\nstdout:\n{}\nstderr:\n{}",
        stdout(&out),
        stderr(&out)
    );
    let wk = eval_dir.join("wk");
    assert!(
        wk.join(".yman").is_dir(),
        "fixture built no tracker at {}",
        wk.display()
    );
    assert!(
        !decoy.exists(),
        "fixture.sh used the inherited GIT_DIR: {} exists",
        decoy.display()
    );
    fx.yman(&wk).args(["show", "3"]).assert().success();

    // Fake `claude` first on PATH: it records what the agent's environment
    // holds and replays a passing `delete-task` run without calling a model.
    let fake_bin = tmp.join("fake-bin");
    std::fs::create_dir_all(&fake_bin).unwrap();
    let fake = fake_bin.join("claude");
    std::fs::write(
        &fake,
        concat!(
            "#!/bin/sh\n",
            "env | grep -E '^(YMAN_|GIT_DIR=)' > \"$FAKE_LOG\"\n",
            "yman rm 2 -f >&2\n",
            "printf '%s\\n' '{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"id\":\"t0\",\"name\":\"Bash\",\"input\":{\"command\":\"yman rm 2 -f\"}}]}}'\n",
            "printf '%s\\n' '{\"type\":\"result\",\"result\":\"\",\"total_cost_usd\":0}'\n",
        ),
    )
    .unwrap();
    let mut perms = std::fs::metadata(&fake).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&fake, perms).unwrap();

    let path = format!("{}:{}", fake_bin.display(), fx.path());
    assert!(fake.is_file(), "fake claude missing at {}", fake.display());
    assert!(
        std::fs::metadata(&fake).unwrap().permissions().mode() & 0o111 != 0,
        "fake claude is not executable: {}",
        fake.display()
    );
    assert_eq!(
        path.split(':').next(),
        fake_bin.to_str(),
        "fake claude must come first on PATH"
    );

    // On a noexec temporary directory PATH lookup can skip an executable
    // file and reach the real `claude`: prove the fake is what `run.sh` will
    // start before ever starting it.
    let mut probe = std::process::Command::new("bash");
    fx.sandbox(&mut probe);
    scrub_yman(&mut probe);
    let probe_out = probe
        .args(["-c", "command -v claude"])
        .env("PATH", &path)
        .output()
        .unwrap();
    assert!(
        probe_out.status.success(),
        "PATH lookup did not find claude:\n{}",
        stderr(&probe_out)
    );
    assert_eq!(
        stdout(&probe_out).trim_end(),
        fake.to_str().unwrap(),
        "PATH lookup must find the fake claude, not a real one"
    );

    let fake_log = tmp.join("agent-env");
    let mut cmd = std::process::Command::new("bash");
    fx.sandbox(&mut cmd);
    scrub_yman(&mut cmd);
    cmd.arg(root.join("skills/yman/evals/run.sh"))
        .args(["--case", "delete-task"])
        .env("GIT_DIR", &decoy)
        .env("TMPDIR", tmp)
        .env("YMAN", yman_bin)
        .env("FAKE_LOG", &fake_log)
        .env("PATH", &path);
    for (key, val) in leak {
        cmd.env(key, val);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "run.sh failed\nstdout:\n{}\nstderr:\n{}",
        stdout(&out),
        stderr(&out)
    );
    assert!(
        stdout(&out).contains("1 run(s), 0 failed"),
        "unexpected run.sh output:\n{stdout}\n{stderr}",
        stdout = stdout(&out),
        stderr = stderr(&out)
    );
    let log = std::fs::read_to_string(&fake_log)
        .unwrap_or_else(|e| panic!("fake claude wrote no env log: {e}"));
    assert_eq!(
        log, "YMAN_ACTOR=agent\n",
        "the agent saw variables the runner must clear"
    );
}

/// Eight `yman add` started at once on one clone: the lock makes each read
/// the taken-id set after the previous one committed, so the ids are distinct
/// and every add is its own commit.
#[test]
fn parallel_adds_get_distinct_ids_and_commits() {
    use std::process::Stdio;
    let fx = Fx::new();
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let before: usize = fx
        .git(&fx.a, &["rev-list", "--count", "refs/yman/local"])
        .parse()
        .unwrap();

    let children: Vec<_> = (0..8)
        .map(|i| {
            let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_yman"));
            fx.sandbox(&mut cmd);
            cmd.current_dir(&fx.a)
                .args(["add", &format!("Parallel {i}")])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut printed = std::collections::BTreeSet::new();
    for child in children {
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        let text = stdout(&out);
        assert_eq!(text.lines().count(), 1, "{text}");
        let rest = text
            .strip_prefix("added ")
            .unwrap_or_else(|| panic!("{text}"));
        printed.insert(rest.split_whitespace().next().unwrap().to_string());
    }
    assert_eq!(printed.len(), 8, "ids must be distinct: {printed:?}");

    let after: usize = fx
        .git(&fx.a, &["rev-list", "--count", "refs/yman/local"])
        .parse()
        .unwrap();
    assert_eq!(after, before + 8);

    let log = fx.git(&fx.a, &["log", "-8", "--format=%H %s", "refs/yman/local"]);
    let mut logged = std::collections::BTreeSet::new();
    for line in log.lines() {
        let (sha, subject) = line.split_once(' ').unwrap();
        let id = subject
            .strip_prefix("task(")
            .and_then(|s| s.split_once("): add \"Parallel "))
            .unwrap_or_else(|| panic!("{subject}"))
            .0
            .to_string();
        logged.insert(id);
        let files = fx.git(&fx.a, &["show", "--name-only", "--format=", sha]);
        let folders: std::collections::BTreeSet<_> = files
            .lines()
            .map(|l| l.rsplit_once('/').unwrap().0)
            .collect();
        assert_eq!(folders.len(), 1, "one folder per commit: {files}");
    }
    assert_eq!(logged, printed);
    assert_eq!(fx.git(&fx.a, &["-C", ".yman", "status", "--porcelain"]), "");
}

/// Path of the clone lock file in `clone`.
fn lock_file(clone: &Path) -> std::path::PathBuf {
    let gitfile = std::fs::read_to_string(clone.join(".yman/.git")).unwrap();
    let dir = std::path::PathBuf::from(gitfile.trim().strip_prefix("gitdir:").unwrap().trim());
    clone.join(".yman").join(dir).join("yman.lock")
}

/// A writer that finds the lock held says so once and waits; a reader never
/// waits.
#[test]
fn a_waiting_writer_says_so_and_readers_do_not_wait() {
    use std::io::{BufRead, Read};
    use std::process::Stdio;
    use std::time::Duration;
    let fx = Fx::new();
    for args in [&["init"][..], &["add", "One"]] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
    }
    let held = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock_file(&fx.a))
        .unwrap();
    held.lock().unwrap();

    let out = fx
        .yman(&fx.a)
        .arg("ls")
        .timeout(Duration::from_secs(20))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));

    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_yman"));
    fx.sandbox(&mut cmd);
    let mut child = cmd
        .current_dir(&fx.a)
        .args(["add", "Two"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The note is printed only once try_lock failed, so reading it proves the
    // child is blocked on the held lock, however slow the machine is.
    // The pipe is read on a thread so a writer that never announces itself
    // fails the test instead of hanging it.
    let note = "note: waiting for another yman command in this clone to finish\n";
    let pipe = child.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut err = std::io::BufReader::new(pipe);
        let mut first = String::new();
        err.read_line(&mut first).unwrap();
        tx.send(first).unwrap();
        let mut rest = String::new();
        err.read_to_string(&mut rest).unwrap();
        rest
    });
    let Ok(first) = rx.recv_timeout(Duration::from_secs(20)) else {
        let _ = child.kill();
        panic!("writer printed no waiting note within 20 s");
    };
    assert_eq!(first, note, "writer must announce that it waits");
    assert!(
        child.try_wait().unwrap().is_none(),
        "writer must be blocked"
    );
    drop(held);
    let rest = reader.join().unwrap();
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    let status = child.wait().unwrap();
    assert!(status.success(), "{first}{rest}");
    assert!(!rest.contains("waiting for another"), "{rest}");
    assert!(out.starts_with("added "), "{out}");
}

/// A lock file that cannot be opened is a hard error, exit 1. The other
/// branch, the "cannot lock ... not serialising" warning, needs a filesystem
/// that refuses locks; on Linux no test can make `flock` fail that way, so it
/// has no scenario.
#[test]
fn an_unopenable_lock_file_stops_a_writer() {
    let fx = Fx::new();
    let out = fx.yman(&fx.a).arg("init").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let lock = lock_file(&fx.a);
    let _ = std::fs::remove_file(&lock);
    std::fs::create_dir(&lock).unwrap();

    let out = fx.yman(&fx.a).args(["add", "One"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let err = stderr(&out);
    let want = format!("error: cannot lock {}: ", lock.display());
    assert!(err.starts_with(&want), "{err}");
    assert_eq!(stdout(&out), "");
}

/// With another process holding the clone lock, a reader and `yman refresh`
/// skip the fast-forward: `refs/yman/local` and `.yman` stay where they are.
/// Once the lock is free the next read picks the fetched commits up.
#[test]
fn a_reader_leaves_local_alone_while_the_lock_is_held() {
    use std::time::Duration;
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();

    let held = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock_file(&fx.a))
        .unwrap();
    held.lock().unwrap();

    // Nothing fetched yet: triage answers before the lock is tried.
    let out = fx
        .yman(&fx.a)
        .arg("refresh")
        .timeout(Duration::from_secs(20))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "up to date\n");
    assert_eq!(stderr(&out), "");

    fx.git(&fx.a, &["fetch", "origin"]);
    let local = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);
    let remote = fx.git(&fx.a, &["rev-parse", "refs/yman/remote"]);
    assert_ne!(local, remote);

    let busy = "note: another yman command in this clone is running, refresh skipped\n";
    let out = fx
        .yman(&fx.a)
        .arg("ls")
        .timeout(Duration::from_secs(20))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "5  1  todo  A one\n");
    assert_eq!(stderr(&out), "");
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), local);
    assert!(!fx.has_task(&fx.a, "2"));

    let out = fx
        .yman(&fx.a)
        .args(["refresh", "--quiet"])
        .timeout(Duration::from_secs(20))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), local);
    assert!(!fx.has_task(&fx.a, "2"));

    let out = fx
        .yman(&fx.a)
        .arg("refresh")
        .timeout(Duration::from_secs(20))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), busy);
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), local);
    assert!(!fx.has_task(&fx.a, "2"));

    drop(held);
    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("B two"), "{}", stdout(&out));
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), remote);
}

/// The refs and the dirty state are decided after the lock was taken: a
/// commit that arrives in between makes the refresh skip instead of failing
/// the merge, and a hand edit that arrives makes it skip too.
#[cfg(unix)]
#[test]
fn a_refresh_looks_again_after_it_took_the_lock() {
    // (a) LOCAL gets a commit between the first triage and the lock.
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);

    let ydir = fx.a.join(".yman");
    let body = format!(
        "[ \"$sub\" = config ] && case \" $* \" in\n\
         *\" config --get yman.refresh \"*)\n\
         \t(PATH=\"$YMAN_REAL_PATH\"; export PATH; git -C '{}' commit -q --allow-empty -m race) ;;\n\
         esac",
        ydir.display()
    );
    let out = fx.yman_shimmed(&fx.a, &body).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert_eq!(
        fx.git(&fx.a, &["log", "-1", "--format=%s", "refs/yman/local"]),
        "race"
    );

    // (b) a hand edit arrives after the lock is taken but before the dirty
    // check.
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);
    let local = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);
    let log = fx.tmp.path().join("merge-base.log");
    let t_md = fx.task_dir(&fx.a, "1").join("t.md");
    let body = format!(
        "if [ \"$sub\" = merge-base ]; then\n\
         \tprintf 'call\\n' >> '{}'\n\
         \tif [ \"$(wc -l < '{}')\" -eq 2 ]; then\n\
         \t\tprintf 'hand edit\\n' >> '{}'\n\
         \tfi\n\
         fi",
        log.display(),
        log.display(),
        t_md.display()
    );
    let out = fx.yman_shimmed(&fx.a, &body).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), local);
    assert!(fx.read(&t_md).contains("hand edit"));
    assert_eq!(fx.read(&log).lines().count(), 2);
}

/// A reader keeps the clone lock for its whole fast-forward.
#[cfg(unix)]
#[test]
fn a_reader_holds_the_lock_while_it_fast_forwards() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);

    let out_file = fx.tmp.path().join("nested-refresh");
    let body = format!(
        "if [ \"$sub\" = merge ] && [ -z \"$NESTED\" ]; then\n\
         \t(cd '{}' && NESTED=1 '{}' refresh) > '{}' 2>&1\n\
         fi",
        fx.a.display(),
        env!("CARGO_BIN_EXE_yman"),
        out_file.display()
    );
    let out = fx.yman_shimmed(&fx.a, &body).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        fx.read(&out_file),
        "note: another yman command in this clone is running, refresh skipped\n"
    );
    assert_eq!(
        fx.git(&fx.a, &["rev-parse", "refs/yman/local"]),
        fx.git(&fx.a, &["rev-parse", "refs/yman/remote"])
    );
}

/// A writer still refreshes under its own lock instead of finding it busy.
#[test]
fn a_writer_refreshes_under_its_own_lock() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);

    let out = fx.yman(&fx.a).args(["add", "A three"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert_eq!(fx.title(&fx.a, "2"), "B two");
    assert_eq!(fx.title(&fx.a, "3"), "A three");
}

/// A lock file that cannot be opened fails a refresh: a reader's lazy refresh
/// downgrades it to a warning, `yman refresh` exits 1.
#[test]
fn an_unopenable_lock_file_stops_a_refresh() {
    let fx = Fx::new();
    fx.shared_titles(&["A one"]);
    fx.yman(&fx.b).args(["add", "B two"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.git(&fx.a, &["fetch", "origin"]);
    let lock = lock_file(&fx.a);
    let _ = std::fs::remove_file(&lock);
    std::fs::create_dir(&lock).unwrap();
    let local = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let err = stderr(&out);
    let want = format!("warning: refresh failed: cannot lock {}: ", lock.display());
    assert!(err.starts_with(&want), "want {want:?}, got {err:?}");
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), local);

    for args in [&["refresh"][..], &["refresh", "--quiet"]] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
        let err = stderr(&out);
        let want = format!("error: cannot lock {}: ", lock.display());
        assert!(err.starts_with(&want), "want {want:?}, got {err:?}");
        assert_eq!(stdout(&out), "");
        assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), local);
    }
}

/// Makes every commit in clone `a` fail: git is told to sign and the signing
/// program is `false`.
fn fail_signing(fx: &Fx) {
    fx.git(&fx.a, &["config", "commit.gpgSign", "true"]);
    fx.git(&fx.a, &["config", "gpg.program", "false"]);
}

/// A commit that fails (here, a signature) leaves nothing staged, no half-made
/// task folder and no attachment lines on stdout; once it works again the next
/// commit holds only its own task.
#[test]
fn a_failed_signature_leaves_nothing_behind() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Before"]).assert().success();
    let head = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);
    let dir = fx.task_dir(&fx.a, "1");
    let rel = fx.task_rel(&fx.a, "1");
    let meta = std::fs::read(dir.join("m.yml")).unwrap();
    fail_signing(&fx);
    let porcelain = |fx: &Fx| {
        stdout(
            &fx.yman(&fx.a)
                .args(["git", "status", "--porcelain"])
                .output()
                .unwrap(),
        )
    };

    let out = fx.yman(&fx.a).args(["add", "X"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("gpg failed to sign the data"),
        "{}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "");
    assert_eq!(porcelain(&fx), "");
    assert!(!fx.has_task(&fx.a, "2"));

    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--title", "Renamed"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(porcelain(&fx), "");
    assert_eq!(fx.task_dir(&fx.a, "1"), dir);
    assert_eq!(std::fs::read(dir.join("m.yml")).unwrap(), meta);

    let src = fx.tmp.path().join("a.png");
    fx.write(&src, "one");
    let out = fx
        .yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "", "attach printed before it committed");
    assert!(!dir.join("f").exists());
    assert_eq!(porcelain(&fx), "");
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), head);

    fx.git(&fx.a, &["config", "--unset", "commit.gpgSign"]);
    fx.yman(&fx.a).args(["add", "Y"]).assert().success();
    let names = fx.git(
        &fx.a.join(".yman"),
        &["show", "--name-only", "--format=", "HEAD"],
    );
    assert!(
        names.lines().all(|l| !l.starts_with(&rel)),
        "HEAD touches the first task: {names}"
    );
    let y = fx.task_rel(&fx.a, "2");
    assert!(
        names.lines().all(|l| l.starts_with(&y)),
        "HEAD touches more than the new task: {names}"
    );
}

/// With `.yman` already dirty, a failed commit still takes back the folder
/// `add` made (the generic cleanup only unstages there); the user's own edit stays.
#[test]
fn a_failed_add_in_a_dirty_tracker_leaves_no_folder() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    let rel = fx.task_rel(&fx.a, "1");
    let md = fx.task_dir(&fx.a, "1").join("t.md");
    let mut text = std::fs::read_to_string(&md).unwrap();
    text.push_str("hand edit\n");
    std::fs::write(&md, text).unwrap();
    fail_signing(&fx);

    let out = fx.yman(&fx.a).args(["add", "X"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(!fx.has_task(&fx.a, "2"));
    let porcelain = fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]);
    assert_eq!(porcelain.trim_end(), format!(" M {rel}/t.md"));
}

/// With `.yman` dirty, an `add -e` whose rename after the editor fails takes
/// back its folder too; the user's own edit stays.
#[cfg(unix)]
#[test]
fn a_failed_rename_after_add_e_in_a_dirty_tracker_leaves_no_folder() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    let rel = fx.task_rel(&fx.a, "1");
    let md = fx.task_dir(&fx.a, "1").join("t.md");
    let mut text = std::fs::read_to_string(&md).unwrap();
    text.push_str("hand edit\n");
    std::fs::write(&md, text).unwrap();
    // Retitles the task and makes the rename target a non-empty directory.
    let editor = fx.script(
        "ed-block",
        "printf '# Renamed\\n' > \"$1\"\nd=$(dirname \"$1\")\nn=$(basename \"$d\")\nmkdir -p \"$(dirname \"$d\")/${n%.*}.renamed/blocker\"\n",
    );

    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["add", "-e", "X"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    // `has_task` would find the blocker directory, which is not the new task.
    assert!(!fx.a.join(".yman/5.2.x").exists());
    assert!(!fx.a.join(".yman/5.2.renamed/t.md").exists());
    let porcelain = fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]);
    assert_eq!(porcelain.trim_end(), format!(" M {rel}/t.md"));
}

/// `attach --force` over an existing file, then a failed commit: the replaced
/// file is back as it was and only the earlier dirt remains.
#[test]
fn a_failed_forced_attach_restores_the_replaced_file() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    let src = fx.tmp.path().join("a.png");
    fx.write(&src, "old");
    fx.yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap()])
        .assert()
        .success();
    let dir = fx.task_dir(&fx.a, "1");
    let rel = fx.task_rel(&fx.a, "1");
    let meta = std::fs::read(dir.join("m.yml")).unwrap();
    let md = dir.join("t.md");
    let mut text = std::fs::read_to_string(&md).unwrap();
    text.push_str("hand edit\n");
    std::fs::write(&md, text).unwrap();
    fx.write(&src, "new");
    fail_signing(&fx);

    let out = fx
        .yman(&fx.a)
        .args(["attach", "1", src.to_str().unwrap(), "--force"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(std::fs::read_to_string(dir.join("f/a.png")).unwrap(), "old");
    assert_eq!(std::fs::read(dir.join("m.yml")).unwrap(), meta);
    let porcelain = fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]);
    assert_eq!(porcelain.trim_end(), format!(" M {rel}/t.md"));
}

/// When the command fails and the undo fails too (a held `index.lock` stops
/// `git add`, and then `git reset`; `comment` has already written `d.md`), the
/// exit code is the command's and the warning says what to run.
#[test]
fn a_failed_undo_warns_and_keeps_the_exit_code() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    let gitfile = std::fs::read_to_string(fx.a.join(".yman/.git")).unwrap();
    let dir = std::path::PathBuf::from(gitfile.trim().strip_prefix("gitdir:").unwrap().trim());
    let lock = fx.a.join(".yman").join(dir).join("index.lock");
    std::fs::write(&lock, "").unwrap();

    // `comment` writes `d.md` before `git add` hits the lock, so the tree is
    // dirty and the undo has a reset to run.
    let out = fx
        .yman(&fx.a)
        .args(["comment", "1", "-m", "hi"])
        .output()
        .unwrap();
    let err = stderr(&out);
    std::fs::remove_file(&lock).unwrap();
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(
        err.contains("warning: could not undo the failed change: "),
        "{err}"
    );
    assert!(err.contains("; run: yman status\n"), "{err}");
}

/// A `d.md` that exists but cannot be read (here a directory) counts as no
/// discussion, with the pinned warning, once per command.
#[cfg(unix)]
#[test]
fn an_unreadable_discussion_warns_and_counts_zero() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    std::fs::create_dir(fx.task_dir(&fx.a, "1").join("d.md")).unwrap();
    let w = format!("warning: cannot read {}/d.md: ", fx.task_rel(&fx.a, "1"));

    let out = fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(stdout(&out).contains("\"comments\":0"), "{}", stdout(&out));
    assert_eq!(stderr(&out).matches(&w).count(), 1, "{}", stderr(&out));

    let out = fx.yman(&fx.a).args(["show", "1"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out).matches(&w).count(), 1, "{}", stderr(&out));
}

/// An editor that deletes the temp file wrote nothing: `empty comment`, as
/// before read errors were reported.
#[cfg(unix)]
#[test]
fn comment_e_with_a_deleted_temp_file_is_an_empty_comment() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    let editor = fx.script("rmfile", "rm \"$1\"\n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["comment", "1", "-e"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(stderr(&out), "error: empty comment\n");
}

/// `rm` of a task with a hand edit is refused by `git rm`; it must stop before
/// it rewrites any other task's `related`.
#[test]
fn rm_of_a_hand_edited_task_leaves_others_untouched() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    fx.yman(&fx.a)
        .args(["add", "Other", "--relate", "1"])
        .assert()
        .success();
    let other = fx.task_dir(&fx.a, "2").join("m.yml");
    let before = std::fs::read(&other).unwrap();
    let rel = fx.task_rel(&fx.a, "1");
    let md = fx.task_dir(&fx.a, "1").join("t.md");
    let mut text = std::fs::read_to_string(&md).unwrap();
    text.push_str("hand edit\n");
    std::fs::write(&md, text).unwrap();

    let out = fx.yman(&fx.a).args(["rm", "-f", "1"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(stderr(&out).contains("git rm failed"), "{}", stderr(&out));
    assert_eq!(std::fs::read(&other).unwrap(), before);
    let porcelain = stdout(
        &fx.yman(&fx.a)
            .args(["git", "status", "--porcelain"])
            .output()
            .unwrap(),
    );
    assert_eq!(porcelain.trim_end(), format!(" M {rel}/t.md"));
    assert!(fx.has_task(&fx.a, "1"));
}

/// `edit` holds the user's own text: a failed commit unstages it but keeps it.
#[test]
fn a_failed_edit_keeps_the_users_text() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    fail_signing(&fx);
    let editor = fx.editor_writing("ed", "# One\n\nnew body\n");
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["edit", "1"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let md = std::fs::read_to_string(fx.task_dir(&fx.a, "1").join("t.md")).unwrap();
    assert!(md.contains("new body"), "{md}");
    let staged = stdout(
        &fx.yman(&fx.a)
            .args(["git", "diff", "--cached", "--name-only"])
            .output()
            .unwrap(),
    );
    assert_eq!(staged, "");
}

/// An editor that saves Latin-1 must not be read as "empty comment": the read
/// error is reported and the temp file, which holds the only copy, is kept.
#[cfg(unix)]
#[test]
fn comment_e_fails_on_unreadable_editor_text() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    let wt = fx.a.join(".yman");
    let before = fx.git(&fx.a, &["rev-parse", "refs/yman/local"]);

    let editor = fx.script("latin1", "printf 'caf\\351\\n' > \"$1\"\n");
    let tmpdir = fx.tmp.path().join("t");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .env("TMPDIR", &tmpdir)
        .args(["comment", "1", "-e"])
        .output()
        .unwrap();
    let err = stderr(&out);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(
        err.starts_with("error: cannot read the comment from "),
        "{err}"
    );
    assert!(err.contains("stream did not contain valid UTF-8"), "{err}");
    assert!(err.ends_with("; the file is kept\n"), "{err}");

    let kept: Vec<_> = std::fs::read_dir(&tmpdir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("yman-comment-1-")
        })
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(std::fs::read(&kept[0]).unwrap(), b"caf\xe9\n");
    assert_eq!(fx.git(&fx.a, &["rev-parse", "refs/yman/local"]), before);
    assert_eq!(fx.git(&wt, &["status", "--porcelain"]), "");
}

/// A `d.md` with a stray non-UTF-8 byte still counts and shows its comments,
/// with one warning per command on stderr.
#[test]
fn a_non_utf8_discussion_warns_and_keeps_its_comments() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    for m in ["first", "second"] {
        fx.yman(&fx.a)
            .args(["comment", "1", "-m", m])
            .assert()
            .success();
    }
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(fx.task_dir(&fx.a, "1").join("d.md"))
            .unwrap();
        f.write_all(b"\xe9\n").unwrap();
    }
    let w = format!(
        "warning: {}/d.md is not valid UTF-8; invalid bytes shown as U+FFFD\n",
        fx.task_rel(&fx.a, "1")
    );

    let out = fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("\"comments\":2"), "{}", stdout(&out));
    assert_eq!(stderr(&out).matches(&w).count(), 1, "{}", stderr(&out));

    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stderr(&out).matches(&w).count(), 1, "{}", stderr(&out));

    let out = fx
        .yman(&fx.a)
        .args(["show", "1", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(
        stdout(&out).contains("\"discussion_total\":2"),
        "{}",
        stdout(&out)
    );
    assert_eq!(stderr(&out).matches(&w).count(), 1, "{}", stderr(&out));

    let out = fx.yman(&fx.a).args(["show", "1"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("second"), "{}", stdout(&out));
    assert_eq!(stderr(&out).matches(&w).count(), 1, "{}", stderr(&out));
}

/// `yman.refresh` and `yman.autosync` match exactly. A value that is not a
/// policy name acts as the fallback (manual, off), and `status` shows that
/// fallback with a warning instead of echoing the raw value.
#[test]
fn status_shows_the_policy_in_effect_and_warns_on_an_invalid_value() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.git(&fx.a, &["config", "yman.refresh", "Lazy"]);
    let out = fx.yman(&fx.a).arg("status").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("(refresh: manual, hooks:"),
        "{}",
        stdout(&out)
    );
    assert!(
        stderr(&out).contains(
            "warning: git config yman.refresh \"Lazy\" is not lazy or manual; using manual"
        ),
        "{}",
        stderr(&out)
    );
    let json = fx.yman(&fx.a).args(["status", "--json"]).output().unwrap();
    assert!(
        stdout(&json).contains("\"refresh\":\"manual\""),
        "{}",
        stdout(&json)
    );

    fx.git(&fx.a, &["config", "yman.refresh", "lazy"]);
    fx.git(&fx.a, &["config", "yman.autosync", "Push"]);
    let out = fx.yman(&fx.a).arg("status").output().unwrap();
    let first = stdout(&out).lines().next().unwrap_or("").to_string();
    assert!(!first.contains("autosync:"), "{first}");
    assert!(
        stderr(&out)
            .contains("warning: git config yman.autosync \"Push\" is not off or push; using off"),
        "{}",
        stderr(&out)
    );
    let json = fx.yman(&fx.a).args(["status", "--json"]).output().unwrap();
    assert!(
        stdout(&json).contains("\"autosync\":\"off\""),
        "{}",
        stdout(&json)
    );
}

#[test]
fn a_mutation_under_an_invalid_autosync_warns() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.git(&fx.a, &["config", "yman.autosync", "Push"]);
    let out = fx.yman(&fx.a).args(["add", "X"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.contains("warning: git config yman.autosync \"Push\" is not off or push; using off"),
        "{err}"
    );
    assert!(!err.contains("note: pushed"), "{err}");
}

#[test]
fn status_reports_a_stale_merge_driver() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let out = fx.yman(&fx.a).arg("status").output().unwrap();
    assert!(!stderr(&out).contains("merge driver"), "{}", stderr(&out));

    fx.git(
        &fx.a,
        &[
            "config",
            "merge.ymanmeta.driver",
            "'/nonexistent/yman' merge-driver %O %A %B",
        ],
    );
    let out = fx.yman(&fx.a).arg("status").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(
            "warning: merge driver merge.ymanmeta.driver runs /nonexistent/yman, which does not exist; run: yman init"
        ),
        "{}",
        stderr(&out)
    );
    fx.yman(&fx.a).arg("init").assert().success();
    let out = fx.yman(&fx.a).arg("status").output().unwrap();
    assert!(!stderr(&out).contains("merge driver"), "{}", stderr(&out));

    fx.git(&fx.a, &["config", "--unset", "merge.ymanmeta.driver"]);
    let out = fx.yman(&fx.a).arg("status").output().unwrap();
    assert!(
        stderr(&out)
            .contains("warning: merge driver merge.ymanmeta.driver is not set; run: yman init"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn status_does_not_judge_a_merge_driver_it_cannot_resolve() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let spaced = fx.tmp.path().join("my tools");
    std::fs::create_dir_all(&spaced).unwrap();
    let exe = spaced.join("yman");
    std::fs::write(&exe, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let quoted = format!("\"{}\" merge-driver %O %A %B", exe.display());
    for driver in [
        "~/bin/yman merge-driver %O %A %B",
        "$HOME/bin/yman merge-driver %O %A %B",
        "bin/yman merge-driver %O %A %B",
        "'rel/my tools/yman' merge-driver %O %A %B",
        quoted.as_str(),
    ] {
        fx.git(&fx.a, &["config", "merge.ymanmeta.driver", driver]);
        let out = fx.yman(&fx.a).arg("status").output().unwrap();
        assert!(
            !stderr(&out).contains("merge driver"),
            "{driver}: {}",
            stderr(&out)
        );
    }
    fx.git(&fx.a, &["config", "merge.ymanmeta.driver", ""]);
    let out = fx.yman(&fx.a).arg("status").output().unwrap();
    assert!(
        stderr(&out)
            .contains("warning: merge driver merge.ymanmeta.driver is not set; run: yman init"),
        "{}",
        stderr(&out)
    );
}

#[cfg(unix)]
#[test]
fn status_reports_a_merge_driver_that_is_not_executable() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let file = fx.tmp.path().join("plain-yman");
    std::fs::write(&file, "#!/bin/sh\n").unwrap();
    fx.git(
        &fx.a,
        &[
            "config",
            "merge.ymanmeta.driver",
            &format!("'{}' merge-driver %O %A %B", file.display()),
        ],
    );
    let out = fx.yman(&fx.a).arg("status").output().unwrap();
    assert!(
        stderr(&out).contains(&format!(
            "warning: merge driver merge.ymanmeta.driver runs {}, which is not executable; run: yman init",
            file.display()
        )),
        "{}",
        stderr(&out)
    );
}

/// An unreadable (not merely absent) attempt log is an error, not zero runs.
#[test]
#[should_panic(expected = "read attempt log ")]
fn fx_runs_panics_on_unreadable_log() {
    let fx = Fx::new();
    fx.runs(fx.tmp.path());
}

#[test]
fn fx_runs_reads_a_missing_log_as_zero() {
    let fx = Fx::new();
    assert_eq!(fx.runs(&fx.tmp.path().join("never-written")), 0);
}

#[test]
fn show_several_ids() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "One"]).assert().success();
    fx.yman(&fx.a).args(["add", "Two"]).assert().success();
    let show = |args: &[&str]| fx.yman(&fx.a).arg("show").args(args).output().unwrap();

    let one = stdout(&show(&["1"]));
    let two = stdout(&show(&["2"]));

    // Text: each block as before, in the given order, one empty line between.
    assert_eq!(stdout(&show(&["2", "1"])), format!("{two}\n{one}"));
    // A repeated id prints once.
    assert_eq!(stdout(&show(&["1", "2", "1"])), format!("{one}\n{two}"));
    assert_eq!(stdout(&show(&["1", "1"])), one);

    // JSON: object for one id, array for two or more.
    let j1 = stdout(&show(&["1", "--json"]));
    let j2 = stdout(&show(&["2", "--json"]));
    assert!(j1.starts_with('{'), "{j1}");
    assert_eq!(
        stdout(&show(&["1", "2", "--json"])).trim_end(),
        format!("[{},{}]", j1.trim_end(), j2.trim_end())
    );

    // A missing id: earlier tasks print, then the error, exit 4.
    let out = show(&["1", "99", "2"]);
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(stdout(&out), one);
    assert_eq!(stderr(&out).trim(), "error: task 99 not found");
}

// ---- closed_at (task 114) ----

/// The raw JSON value of `closed_at` on the object of task `id`.
fn closed_at_of(json: &str, id: &str) -> String {
    let start = json
        .find(&format!("{{\"id\":\"{id}\","))
        .unwrap_or_else(|| panic!("no task {id} in {json}"));
    let rest = &json[start..];
    let key = rest.find("\"closed_at\":").expect("closed_at key") + "\"closed_at\":".len();
    let tail = &rest[key..];
    tail[..tail.find([',', '}']).unwrap()].to_string()
}

fn m_yml_value(fx: &Fx, clone: &Path, id: &str, key: &str) -> Option<String> {
    fx.read(&fx.task_dir(clone, id).join("m.yml"))
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}: ")))
        .map(str::to_string)
}

fn json_ts(ts: &str) -> String {
    format!("\"{ts}\"")
}

/// Make task `id` look closed by a yman older than this release: no `closed`
/// key, `created` far back and `updated` far ahead, committed by hand.
fn make_legacy(fx: &Fx, clone: &Path, id: &str) {
    let ydir = clone.join(".yman");
    let path = fx.task_dir(clone, id).join("m.yml");
    let text: Vec<String> = fx
        .read(&path)
        .lines()
        .filter(|l| !l.starts_with("closed:"))
        .map(|l| {
            if l.starts_with("created:") {
                "created: 2020-01-01T00:00:00Z".to_string()
            } else if l.starts_with("updated:") {
                "updated: 2030-01-01T00:00:00Z".to_string()
            } else {
                l.to_string()
            }
        })
        .collect();
    fx.write(&path, &(text.join("\n") + "\n"));
    fx.git(&ydir, &["add", "-A"]);
    fx.git(
        &ydir,
        &["commit", "-q", "--no-verify", "-m", "legacy rewrite"],
    );
}

fn close_commit_time(fx: &Fx, clone: &Path, id: &str) -> String {
    let at = fx.git(
        &clone.join(".yman"),
        &[
            "log",
            "-1",
            "--format=%at",
            "--fixed-strings",
            &format!("--grep=task({id}): set status="),
        ],
    );
    let ts = chrono::DateTime::from_timestamp(at.trim().parse().unwrap(), 0).unwrap();
    ts.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[test]
fn closed_at_is_stamped_by_done_and_shown_in_text() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Open one"]).assert().success();
    fx.yman(&fx.a).args(["add", "Closing"]).assert().success();
    fx.yman(&fx.a).args(["done", "2"]).assert().success();

    let updated = m_yml_value(&fx, &fx.a, "2", "updated").unwrap();
    assert_eq!(
        m_yml_value(&fx, &fx.a, "2", "closed"),
        Some(updated.clone())
    );
    assert_eq!(m_yml_value(&fx, &fx.a, "1", "closed"), None);

    let ls = stdout(
        &fx.yman(&fx.a)
            .args(["ls", "-a", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(closed_at_of(&ls, "2"), json_ts(&updated), "{ls}");
    assert_eq!(closed_at_of(&ls, "1"), "null", "{ls}");
    let show = stdout(
        &fx.yman(&fx.a)
            .args(["show", "2", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(closed_at_of(&show, "2"), json_ts(&updated), "{show}");

    let text = stdout(&fx.yman(&fx.a).args(["show", "2"]).output().unwrap());
    assert!(
        text.contains(&format!("   updated: {updated}   closed: {updated}\n")),
        "{text}"
    );
    let open = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
    assert!(!open.contains("closed:"), "{open}");
}

#[test]
fn closed_at_is_restamped_by_a_move_between_terminal_statuses() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "Task"]).assert().success();
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    let first = m_yml_value(&fx, &fx.a, "1", "closed").unwrap();

    std::thread::sleep(std::time::Duration::from_millis(1100));
    fx.yman(&fx.a).args(["cancel", "1"]).assert().success();
    let updated = m_yml_value(&fx, &fx.a, "1", "updated").unwrap();
    let second = m_yml_value(&fx, &fx.a, "1", "closed").unwrap();
    assert_ne!(first, second);
    assert_eq!(second, updated);
    let show = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(closed_at_of(&show, "1"), json_ts(&updated), "{show}");

    // A set that leaves the status alone keeps the value.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    fx.yman(&fx.a)
        .args(["set", "1", "--priority", "2"])
        .assert()
        .success();
    assert_eq!(m_yml_value(&fx, &fx.a, "1", "closed"), Some(second));
}

#[test]
fn closed_at_of_a_task_added_closed_is_its_creation_time() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Born done", "--status", "done"])
        .assert()
        .success();
    let created = m_yml_value(&fx, &fx.a, "1", "created").unwrap();
    let ls = stdout(
        &fx.yman(&fx.a)
            .args(["ls", "-a", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(closed_at_of(&ls, "1"), json_ts(&created), "{ls}");
    assert_eq!(m_yml_value(&fx, &fx.a, "1", "closed"), Some(created));
}

#[test]
fn closed_at_is_cleared_by_a_reopen_and_stamped_again_by_the_next_close() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Task"]).assert().success();
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    fx.yman(&fx.a).args(["reopen", "1"]).assert().success();
    assert_eq!(m_yml_value(&fx, &fx.a, "1", "closed"), None);
    let show = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(closed_at_of(&show, "1"), "null", "{show}");

    std::thread::sleep(std::time::Duration::from_millis(1100));
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    let updated = m_yml_value(&fx, &fx.a, "1", "updated").unwrap();
    let show = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(closed_at_of(&show, "1"), json_ts(&updated), "{show}");
}

#[test]
fn closed_at_travels_through_sync_and_the_later_close_wins() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.yman(&fx.a).args(["add", "One"]).assert().success();
        fx.yman(&fx.a).args(["add", "Two"]).assert().success();
    });
    fx.yman(&fx.b).arg("sync").assert().success();

    // One side closes, the other syncs and reports it.
    fx.yman(&fx.b).args(["done", "1"]).assert().success();
    let b_closed = m_yml_value(&fx, &fx.b, "1", "closed").unwrap();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let ls = stdout(
        &fx.yman(&fx.a)
            .args(["ls", "-a", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(closed_at_of(&ls, "1"), json_ts(&b_closed), "{ls}");

    // Both close the same task at different times, with no sync between.
    // b closes first and merges second, so it holds the earlier value as
    // `ours`: only max-wins (not ours-wins) yields the later close.
    fx.yman(&fx.b).args(["done", "2"]).assert().success();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    fx.yman(&fx.a).args(["done", "2"]).assert().success();
    let later = m_yml_value(&fx, &fx.a, "2", "closed").unwrap();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    for clone in [&fx.a, &fx.b] {
        fx.yman(clone).arg("sync").assert().success();
        assert_eq!(fx.git(&clone.join(".yman"), &["status", "--porcelain"]), "");
        let ls = stdout(
            &fx.yman(clone)
                .args(["ls", "-a", "--json"])
                .output()
                .unwrap(),
        );
        assert_eq!(closed_at_of(&ls, "2"), json_ts(&later), "{ls}");
    }
}

#[test]
fn closed_at_of_a_task_closed_by_an_older_yman_comes_from_history() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Old close"]).assert().success();
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    make_legacy(&fx, &fx.a, "1");
    let expected = close_commit_time(&fx, &fx.a, "1");

    let ls = stdout(
        &fx.yman(&fx.a)
            .args(["ls", "-a", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(closed_at_of(&ls, "1"), json_ts(&expected), "{ls}");
    let show = stdout(
        &fx.yman(&fx.a)
            .args(["show", "1", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(closed_at_of(&show, "1"), json_ts(&expected), "{show}");
    // Reading writes nothing.
    assert_eq!(m_yml_value(&fx, &fx.a, "1", "closed"), None);
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

#[test]
fn closed_at_in_a_version_1_tracker_comes_from_the_key_or_the_history() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v1_config(&fx.a);
    for title in ["Stored", "History", "Hand edited"] {
        fx.yman(&fx.a).args(["add", title]).assert().success();
    }
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    fx.yman(&fx.a).args(["done", "2"]).assert().success();
    let stored = m_yml_value(&fx, &fx.a, "1", "closed").unwrap();
    make_legacy(&fx, &fx.a, "2");
    let history = close_commit_time(&fx, &fx.a, "2");

    // A hand edit leaves no `set` subject: `updated` answers.
    let path = fx.task_dir(&fx.a, "3").join("m.yml");
    let text = fx.read(&path).replacen("status: todo", "status: done", 1);
    fx.write(&path, &text);
    let ydir = fx.a.join(".yman");
    fx.git(&ydir, &["add", "-A"]);
    fx.git(&ydir, &["commit", "-q", "--no-verify", "-m", "hand edit"]);
    let updated = m_yml_value(&fx, &fx.a, "3", "updated").unwrap();

    let ls = stdout(
        &fx.yman(&fx.a)
            .args(["ls", "-a", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(closed_at_of(&ls, "1"), json_ts(&stored), "{ls}");
    assert_eq!(closed_at_of(&ls, "2"), json_ts(&history), "{ls}");
    assert_eq!(closed_at_of(&ls, "3"), json_ts(&updated), "{ls}");
}

#[test]
fn closed_at_with_several_show_ids_walks_history_once() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    for title in ["Old A", "Old B", "Still open"] {
        fx.yman(&fx.a).args(["add", title]).assert().success();
    }
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    fx.yman(&fx.a).args(["done", "2"]).assert().success();
    make_legacy(&fx, &fx.a, "1");
    make_legacy(&fx, &fx.a, "2");
    let (one, two) = (
        close_commit_time(&fx, &fx.a, "1"),
        close_commit_time(&fx, &fx.a, "2"),
    );

    let out = fx
        .yman(&fx.a)
        .args(["show", "1", "2", "3", "--json"])
        .output()
        .unwrap();
    let json = stdout(&out);
    assert!(json.starts_with('['), "{json}");
    assert_eq!(closed_at_of(&json, "1"), json_ts(&one), "{json}");
    assert_eq!(closed_at_of(&json, "2"), json_ts(&two), "{json}");
    assert_eq!(closed_at_of(&json, "3"), "null", "{json}");

    let alone = fx.git_spawns(&fx.a, &["show", "3"]);
    assert_eq!(
        fx.git_spawns(&fx.a, &["show", "1", "2", "3", "--json"]),
        alone + 1
    );
}

#[test]
fn closed_at_costs_git_only_for_tasks_closed_before_the_key() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "A"]).assert().success();
    fx.yman(&fx.a).args(["add", "B"]).assert().success();
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();

    // Only tasks this binary closed: the key costs nothing.
    let text = fx.git_spawns(&fx.a, &["ls", "-a"]);
    assert_eq!(fx.git_spawns(&fx.a, &["ls", "-a", "--json"]), text);
    let text_before = text;

    // One legacy closed task: the walk costs one process, in JSON only.
    make_legacy(&fx, &fx.a, "1");
    fx.yman(&fx.a).arg("sync").assert().success();
    let text = fx.git_spawns(&fx.a, &["ls", "-a"]);
    assert_eq!(fx.git_spawns(&fx.a, &["ls", "-a", "--json"]), text + 1);
    assert_eq!(
        fx.git_spawns(&fx.a, &["ls", "-a"]),
        text_before,
        "text ls never walks"
    );
}

// ------------------------------------------------------------ task type (113)

fn type_ids(text: &str) -> Vec<String> {
    text.split(r#""id":""#)
        .skip(1)
        .map(|s| s.split('"').next().unwrap().to_string())
        .collect()
}

/// Task 1 with the tag `epic` and no `type` key, as an older yman wrote it,
/// committed to the task history.
fn legacy_epic(fx: &Fx) -> std::path::PathBuf {
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Old epic"]).assert().success();
    let m = fx.task_dir(&fx.a, "1").join("m.yml");
    let legacy = fx
        .read(&m)
        .replace("type: feature\n", "")
        .replace("tags: []", "tags:\n- epic");
    assert!(legacy.contains("- epic"), "{legacy}");
    fx.write(&m, &legacy);
    fx.yman(&fx.a).args(["git", "add", "-A"]).assert().success();
    fx.yman(&fx.a)
        .args(["git", "commit", "-q", "-m", "legacy epic"])
        .assert()
        .success();
    m
}

#[test]
fn add_type_is_stored_right_after_related_and_listed_in_json() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Crash", "--type", "bug"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["add", "Plain"]).assert().success();
    let m1 = fx.read(&fx.task_dir(&fx.a, "1").join("m.yml"));
    assert!(m1.contains("related: []\ntype: bug\n"), "{m1}");
    let m2 = fx.read(&fx.task_dir(&fx.a, "2").join("m.yml"));
    assert!(m2.contains("related: []\ntype: feature\n"), "{m2}");
    let ls = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(
        ls.contains(r#""title":"Crash","type":"bug","tags":[]"#),
        "{ls}"
    );
    assert!(
        ls.contains(r#""title":"Plain","type":"feature","tags":[]"#),
        "{ls}"
    );
}

#[test]
fn add_epic_tag_is_stored_as_the_epic_type_and_type_keeps_the_tag_plain() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["add", "Big", "-t", "epic", "-t", "keep"])
        .assert()
        .success();
    let m = fx.read(&fx.task_dir(&fx.a, "1").join("m.yml"));
    assert!(m.contains("type: epic\n"), "{m}");
    assert!(m.contains("tags:\n- keep\n"), "{m}");
    assert!(!m.contains("- epic"), "{m}");
    fx.yman(&fx.a)
        .args(["add", "Odd", "--type", "bug", "-t", "epic"])
        .assert()
        .success();
    let m = fx.read(&fx.task_dir(&fx.a, "2").join("m.yml"));
    assert!(m.contains("type: bug\n"), "{m}");
    assert!(m.contains("tags:\n- epic\n"), "{m}");
}

#[test]
fn legacy_epic_tag_reads_as_an_epic_and_the_next_write_migrates_it() {
    let fx = Fx::new();
    let m = legacy_epic(&fx);
    let ls = stdout(&fx.yman(&fx.a).args(["ls", "--json"]).output().unwrap());
    assert!(ls.contains(r#""type":"epic","tags":["epic"]"#), "{ls}");
    // Reads never write.
    assert!(!fx.read(&m).contains("type:"), "{}", fx.read(&m));

    fx.yman(&fx.a)
        .args(["add", "Step", "--relate", "1"])
        .assert()
        .success();
    let plan = stdout(&fx.yman(&fx.a).args(["plan", "1"]).output().unwrap());
    assert!(plan.contains("Step"), "{plan}");
    let out = fx.yman(&fx.a).args(["done", "1"]).output().unwrap();
    assert!(
        stderr(&out).contains("warning: 1 closed with open tasks relating to it: 2"),
        "{}",
        stderr(&out)
    );

    let fx = Fx::new();
    let m = legacy_epic(&fx);
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "hello"])
        .assert()
        .success();
    let text = fx.read(&m);
    assert!(text.contains("type: epic\n"), "{text}");
    assert!(!text.contains("- epic"), "{text}");
}

#[test]
fn removing_a_legacy_epic_does_not_free_its_steps() {
    let fx = Fx::new();
    legacy_epic(&fx);
    fx.v2_config(&fx.a);
    fx.yman(&fx.a)
        .args(["add", "Step", "--waits-on", "1"])
        .assert()
        .success();
    let out = fx.yman(&fx.a).args(["rm", "-f", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        !stderr(&out).contains("no longer waits"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn set_type_reports_the_move_and_a_repeat_is_no_change() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Thing"]).assert().success();
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--type", "epic"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim_end(), "1: type feature -> epic");
    let subject = fx.git(&fx.a.join(".yman"), &["log", "-1", "--format=%s"]);
    assert!(subject.contains("type=feature->epic"), "{subject}");
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--type", "epic"])
        .output()
        .unwrap();
    assert_eq!(stdout(&out).trim_end(), "no changes");
}

#[test]
fn set_type_on_a_legacy_epic_moves_the_tag_into_the_field() {
    let fx = Fx::new();
    let m = legacy_epic(&fx);
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--type", "bug", "--tag", "epic"])
        .output()
        .unwrap();
    assert_eq!(
        stdout(&out).trim_end().lines().next(),
        Some("1: type epic -> bug")
    );
    let text = fx.read(&m);
    assert!(text.contains("type: bug\n"), "{text}");
    assert!(text.contains("tags:\n- epic\n"), "{text}");
}

#[test]
fn ls_type_filters_by_read_type_and_ands_with_other_filters() {
    let fx = Fx::new();
    legacy_epic(&fx);
    for (title, ty) in [("Bug one", "bug"), ("Chore one", "chore")] {
        fx.yman(&fx.a)
            .args(["add", title, "--type", ty])
            .assert()
            .success();
    }
    fx.yman(&fx.a).args(["add", "Plain"]).assert().success();
    let ls = |args: &[&str]| {
        type_ids(&stdout(
            &fx.yman(&fx.a)
                .arg("ls")
                .args(args)
                .arg("--json")
                .output()
                .unwrap(),
        ))
    };
    assert_eq!(ls(&["--type", "bug", "--type", "chore"]), ["2", "3"]);
    assert_eq!(ls(&["--type", "epic"]), ["1"]);
    assert_eq!(ls(&["--type", "feature"]), ["4"]);
    assert_eq!(ls(&["--type", "bug", "--assignee", "-"]), ["2"]);
    assert_eq!(ls(&["--type", "bug", "-t", "nope"]), Vec::<String>::new());
}

#[test]
fn a_bad_type_value_is_a_usage_error() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    for args in [
        &["add", "X", "--type", "story"][..],
        &["ls", "--type", "story"][..],
    ] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err = stderr(&out);
        assert!(
            err.starts_with("error: invalid value 'story' for '--type <TYPE>'"),
            "{err}"
        );
        assert!(
            err.contains("\n  [possible values: bug, feature, chore, epic]"),
            "{err}"
        );
    }
}

#[test]
fn type_given_twice_is_a_usage_error_and_set_rejects_a_bad_value() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Thing"]).assert().success();
    for args in [
        &["add", "X", "--type", "bug", "--type", "chore"][..],
        &["set", "1", "--type", "bug", "--type", "chore"][..],
    ] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err = stderr(&out);
        assert!(
            err.contains("the argument '--type <TYPE>' cannot be used multiple times"),
            "{err}"
        );
    }
    let out = fx
        .yman(&fx.a)
        .args(["set", "1", "--type", "story"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert!(
        err.starts_with("error: invalid value 'story' for '--type <TYPE>'"),
        "{err}"
    );
}

#[test]
fn an_unknown_type_in_m_yml_is_a_broken_row() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Thing"]).assert().success();
    let m = fx.task_dir(&fx.a, "1").join("m.yml");
    let text = fx.read(&m).replace("type: feature", "type: story");
    fx.write(&m, &text);
    let out = fx.yman(&fx.a).arg("ls").output().unwrap();
    let all = format!("{}{}", stdout(&out), stderr(&out));
    assert!(
        all.contains(r#"unknown type "story"; allowed: bug, feature, chore, epic"#),
        "{all}"
    );
}

#[test]
fn type_set_on_one_clone_merges_with_a_comment_on_the_other() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Thing"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    fx.yman(&fx.a)
        .args(["set", "1", "--type", "bug"])
        .assert()
        .success();
    fx.yman(&fx.b)
        .args(["comment", "1", "-m", "only a comment"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let m = fx.read(&fx.task_dir(&fx.b, "1").join("m.yml"));
    assert!(m.contains("type: bug\n"), "{m}");
}

#[test]
fn type_set_on_a_clone_merges_with_the_other_clone_migrating_a_legacy_epic() {
    let fx = Fx::new();
    legacy_epic(&fx);
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();
    // A migrates the task incidentally: the write adds `type: epic`.
    fx.yman(&fx.a)
        .args(["comment", "1", "-m", "migrate"])
        .assert()
        .success();
    fx.yman(&fx.b)
        .args(["set", "1", "--type", "bug"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    fx.yman(&fx.a).arg("sync").assert().success();
    for c in [&fx.a, &fx.b] {
        let m = fx.read(&fx.task_dir(c, "1").join("m.yml"));
        assert!(m.contains("type: bug\n"), "{m}");
        let ls = stdout(&fx.yman(c).args(["ls", "--json"]).output().unwrap());
        assert!(ls.contains(r#""type":"bug""#), "{ls}");
    }
}

const OLD_ATTRS: &str = "**/d.md merge=union\n**/m.yml merge=ymanmeta\n";
const NEW_ATTRS: &str =
    "**/d.md merge=union\n**/m.yml merge=ymanmeta\n**/decisions.md merge=union\n";

#[test]
fn decide_records_and_commits() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let out = fx
        .yman(&fx.a)
        .args([
            "decide",
            "1",
            "-m",
            "use X",
            "--why",
            "Y",
            "--evidence",
            "measured: 3x",
            "--phase",
            "design",
            "--result",
            "keep",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "decided on 1\n");
    let f = fx.a.join(".yman/5.1.fix-login/decisions.md");
    let text = fx.read(&f);
    assert!(text.contains("phase: design\n"), "{text}");
    assert!(text.contains("decision: use X\n"), "{text}");
    assert!(text.contains("evidence: measured: 3x\n"), "{text}");
    assert!(text.contains("result: keep\n"), "{text}");
    let y = fx.a.join(".yman");
    assert_eq!(fx.git(&y, &["log", "-1", "--format=%s"]), "task(1): decide");
    assert_eq!(fx.git(&y, &["status", "--porcelain"]), "");

    fx.yman(&fx.a)
        .args([
            "decide",
            "1",
            "-m",
            "two",
            "--why",
            "w",
            "--evidence",
            "guess: g",
        ])
        .assert()
        .success();
    let text = fx.read(&f);
    assert!(text.contains("phase: -\n"), "{text}");
    assert!(text.contains("result: open\n"), "{text}");
    assert_eq!(fx.git(&y, &["status", "--porcelain"]), "");
}

#[test]
fn decide_rejects_bad_values() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let cases: Vec<(Vec<&str>, String)> = vec![
        (
            vec!["-m", "  ", "--why", "w", "--evidence", "guess: g"],
            "empty --message".into(),
        ),
        (
            vec!["-m", "m", "--why", "", "--evidence", "guess: g"],
            "empty --why".into(),
        ),
        (
            vec!["-m", "m", "--why", "w", "--evidence", " "],
            "empty --evidence".into(),
        ),
        (
            vec!["-m", "a\nb", "--why", "w", "--evidence", "guess: g"],
            format!(
                "invalid --message value {:?}; it must be one line with no control characters",
                "a\nb"
            ),
        ),
        (
            vec![
                "-m",
                "m",
                "--why",
                "w",
                "--evidence",
                "guess: g",
                "--phase",
                "x\ty",
            ],
            format!(
                "invalid --phase value {:?}; it must be one line with no control characters",
                "x\ty"
            ),
        ),
        (
            vec!["-m", "m", "--why", "w", "--evidence", "hunch: x"],
            format!(
                "invalid evidence {:?}; expected \"<class>: <text>\" with class measured, inferred or guess",
                "hunch: x"
            ),
        ),
        (
            vec!["-m", "m", "--why", "w", "--evidence", "measured:"],
            format!(
                "invalid evidence {:?}; expected \"<class>: <text>\" with class measured, inferred or guess",
                "measured:"
            ),
        ),
    ];
    for (args, msg) in cases {
        let out = fx
            .yman(&fx.a)
            .arg("decide")
            .arg("1")
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert_eq!(stderr(&out), format!("error: {msg}\n"), "{args:?}");
    }

    let out = fx
        .yman(&fx.a)
        .args(["decide", "1", "-m", "m", "--evidence", "guess: g"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    let out = fx
        .yman(&fx.a)
        .args([
            "decide",
            "1",
            "-m",
            "m",
            "--why",
            "w",
            "--evidence",
            "guess: g",
            "--result",
            "maybe",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    let out = fx
        .yman(&fx.a)
        .args([
            "decide",
            "99",
            "-m",
            "m",
            "--why",
            "w",
            "--evidence",
            "guess: g",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));

    assert!(!fx.a.join(".yman/5.1.fix-login/decisions.md").exists());
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

#[test]
fn decide_unknown_id_wins_over_bad_values() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();

    let out = fx
        .yman(&fx.a)
        .args(["decide", "99", "-m", " ", "--why", "w", "--evidence", "x"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert_eq!(stderr(&out), "error: task 99 not found\n");
}

#[test]
fn decide_on_a_closed_task() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).args(["done", "1"]).assert().success();
    fx.yman(&fx.a)
        .args([
            "decide",
            "1",
            "-m",
            "m",
            "--why",
            "w",
            "--evidence",
            "guess: g",
        ])
        .assert()
        .success();
    let p = stdout(&fx.yman(&fx.a).args(["path", "1"]).output().unwrap());
    assert!(Path::new(p.trim()).join("decisions.md").is_file(), "{p}");
}

#[test]
fn decide_backfills_gitattributes_in_old_trackers() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let y = fx.a.join(".yman");
    fx.write(&y.join(".gitattributes"), OLD_ATTRS);
    fx.git(&y, &["add", ".gitattributes"]);
    fx.git(&y, &["commit", "-m", "old attrs"]);

    let decide = || {
        fx.yman(&fx.a)
            .args([
                "decide",
                "1",
                "-m",
                "m",
                "--why",
                "w",
                "--evidence",
                "guess: g",
            ])
            .assert()
            .success();
    };
    decide();
    let files = fx.git(&y, &["show", "--name-only", "--format=", "HEAD"]);
    assert!(files.lines().any(|l| l == ".gitattributes"), "{files}");
    assert!(
        files.lines().any(|l| l == "5.1.fix-login/decisions.md"),
        "{files}"
    );
    assert_eq!(fx.read(&y.join(".gitattributes")), NEW_ATTRS);

    decide();
    let files = fx.git(&y, &["show", "--name-only", "--format=", "HEAD"]);
    assert!(!files.lines().any(|l| l == ".gitattributes"), "{files}");
}

#[test]
fn concurrent_decisions_union() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let ya = fx.a.join(".yman");
    fx.write(&ya.join(".gitattributes"), OLD_ATTRS);
    fx.git(&ya, &["add", ".gitattributes"]);
    fx.git(&ya, &["commit", "-m", "old attrs"]);
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("init").assert().success();

    for (clone, m) in [(&fx.a, "only A"), (&fx.b, "only B")] {
        fx.yman(clone)
            .args([
                "decide",
                "1",
                "-m",
                m,
                "--why",
                "w",
                "--evidence",
                "guess: g",
            ])
            .assert()
            .success();
    }
    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    fx.yman(&fx.a).arg("sync").assert().success();

    for clone in [&fx.a, &fx.b] {
        let d = fx.read(&clone.join(".yman/5.1.fix-login/decisions.md"));
        assert!(d.contains("decision: only A"), "{d}");
        assert!(d.contains("decision: only B"), "{d}");
        assert!(!d.contains("<<<<<<<"), "{d}");
        let attrs = fx.read(&clone.join(".yman/.gitattributes"));
        assert_eq!(
            attrs
                .lines()
                .filter(|l| *l == "**/decisions.md merge=union")
                .count(),
            1,
            "{attrs}"
        );
    }
}

fn decision_entry(ts: &str, author: &str, phase: &str, decision: &str, result: &str) -> String {
    format!(
        "## {ts} — {author}\n\nphase: {phase}\ndecision: {decision}\nwhy: because\nevidence: measured: 3x\nresult: {result}\n\n"
    )
}

#[test]
fn decisions_lists_every_task_by_time() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).args(["add", "Second"]).assert().success();
    fx.yman(&fx.a).args(["done", "2"]).assert().success();
    let y = fx.a.join(".yman");
    fx.write(
        &y.join("5.1.fix-login/decisions.md"),
        &(decision_entry("2026-01-01T10:00:02Z", "ann", "design", "t1 late", "keep")
            + &decision_entry("2026-01-01T10:00:00Z", "ann", "design", "t1 early", "open")),
    );
    fx.write(
        &y.join("done/5.2.second/decisions.md"),
        &(decision_entry("2026-01-01T10:00:01Z", "bob", "-", "t2 mid", "done")
            + &decision_entry("2026-01-01T10:00:02Z", "bob", "build", "t2 late", "revert")),
    );
    fx.git(&y, &["add", "-A"]);
    fx.git(&y, &["commit", "-m", "fixture"]);

    let b1 = "2026-01-01T10:00:00Z  1  ann  open  design\n  decision: t1 early\n  why: because\n  evidence: measured: 3x\n";
    let b2 = "2026-01-01T10:00:01Z  2  bob  done  -\n  decision: t2 mid\n  why: because\n  evidence: measured: 3x\n";
    let b3 = "2026-01-01T10:00:02Z  1  ann  keep  design\n  decision: t1 late\n  why: because\n  evidence: measured: 3x\n";
    let b4 = "2026-01-01T10:00:02Z  2  bob  revert  build\n  decision: t2 late\n  why: because\n  evidence: measured: 3x\n";

    let out = fx.yman(&fx.a).arg("decisions").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), format!("{b1}\n{b2}\n{b3}\n{b4}"));

    let out = fx
        .yman(&fx.a)
        .args(["decisions", "--tail", "2"])
        .output()
        .unwrap();
    assert_eq!(stdout(&out), format!("{b3}\n{b4}"));

    let out = fx
        .yman(&fx.a)
        .args(["decisions", "--task", "2"])
        .output()
        .unwrap();
    assert_eq!(stdout(&out), format!("{b2}\n{b4}"));

    let out = fx
        .yman(&fx.a)
        .args(["decisions", "--json"])
        .output()
        .unwrap();
    let json = stdout(&out);
    assert!(
        json.starts_with(r#"[{"id":"1","ts":"2026-01-01T10:00:00Z","author":"#),
        "{json}"
    );
    assert!(
        json.contains(r#""id":"2","ts":"2026-01-01T10:00:01Z","author":"bob","phase":null,"#),
        "{json}"
    );

    let out = fx
        .yman(&fx.a)
        .args(["decisions", "--task", "9"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("task 9 not found"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn decisions_empty_and_tail_zero() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    let out = fx.yman(&fx.a).arg("decisions").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let out = fx
        .yman(&fx.a)
        .args(["decisions", "--json"])
        .output()
        .unwrap();
    assert_eq!(stdout(&out), "[]\n");

    fx.yman(&fx.a)
        .args([
            "decide",
            "1",
            "-m",
            "m",
            "--why",
            "w",
            "--evidence",
            "guess: g",
        ])
        .assert()
        .success();
    let out = fx
        .yman(&fx.a)
        .args(["decisions", "--tail", "0"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let out = fx
        .yman(&fx.a)
        .args(["decisions", "--json", "--tail", "0"])
        .output()
        .unwrap();
    assert_eq!(stdout(&out), "[]\n");
}

#[test]
fn decisions_warns_and_skips_bad_input() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).args(["add", "Second"]).assert().success();
    let y = fx.a.join(".yman");
    fx.write(
        &y.join("5.1.fix-login/decisions.md"),
        &(decision_entry("2026-01-01T10:00:00Z", "ann", "-", "good", "keep")
            + "## not-a-time — x\n\nphase: -\n"),
    );
    fx.git(&y, &["add", "-A"]);
    fx.git(&y, &["commit", "-m", "fixture"]);

    let want = "warning: skipped 1 unreadable chunk(s) in 5.1.fix-login/decisions.md\n";
    let out = fx.yman(&fx.a).arg("decisions").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out).matches("decision: good").count(), 1);
    assert_eq!(stdout(&out).matches("evidence:").count(), 1);
    assert_eq!(stderr(&out), want);

    let out = fx.yman(&fx.a).args(["show", "1"]).output().unwrap();
    assert_eq!(stderr(&out), want);
    assert!(
        stdout(&out).contains("decisions: 1\nfolder:"),
        "{}",
        stdout(&out)
    );

    let mut bytes = decision_entry("2026-01-01T10:00:01Z", "bob", "-", "second", "open")
        .replace("why: because", "why: be@cause")
        .into_bytes();
    let at = bytes.iter().position(|b| *b == b'@').unwrap();
    bytes[at] = 0xff;
    std::fs::write(y.join("5.2.second/decisions.md"), bytes).unwrap();
    let out = fx.yman(&fx.a).arg("decisions").output().unwrap();
    assert!(
        stderr(&out).contains(
            "warning: 5.2.second/decisions.md is not valid UTF-8; invalid bytes shown as U+FFFD"
        ),
        "{}",
        stderr(&out)
    );
    assert!(
        stdout(&out).contains("decision: second"),
        "{}",
        stdout(&out)
    );

    std::fs::remove_file(y.join("5.2.second/m.yml")).unwrap();
    let out = fx.yman(&fx.a).arg("decisions").output().unwrap();
    assert!(
        stdout(&out).contains("decision: second"),
        "{}",
        stdout(&out)
    );
}

#[test]
fn show_counts_decisions() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();
    fx.yman(&fx.a).args(["add", "Other"]).assert().success();
    let before = fx.yman(&fx.a).args(["show", "2"]).output().unwrap();
    let before_json = fx
        .yman(&fx.a)
        .args(["show", "2", "--json"])
        .output()
        .unwrap();
    for _ in 0..2 {
        fx.yman(&fx.a)
            .args([
                "decide",
                "1",
                "-m",
                "m",
                "--why",
                "w",
                "--evidence",
                "guess: g",
            ])
            .assert()
            .success();
    }
    let out = fx.yman(&fx.a).args(["show", "1"]).output().unwrap();
    assert!(
        stdout(&out).contains("decisions: 2\nfolder:"),
        "{}",
        stdout(&out)
    );
    let out = fx
        .yman(&fx.a)
        .args(["show", "1", "--json"])
        .output()
        .unwrap();
    assert!(
        stdout(&out).contains(r#""discussion_total":0,"decisions":2}"#),
        "{}",
        stdout(&out)
    );
    let after = fx.yman(&fx.a).args(["show", "2"]).output().unwrap();
    assert_eq!(stdout(&after), stdout(&before));
    assert!(!stdout(&after).contains("decisions:"));
    let after_json = fx
        .yman(&fx.a)
        .args(["show", "2", "--json"])
        .output()
        .unwrap();
    assert_eq!(stdout(&after_json), stdout(&before_json));
}

/// The git-mode build has no HTTP client: `[mirror] poke_url` is read and
/// ignored after a sync, so nothing leaves the machine (git-mirror §5).
#[cfg(not(feature = "cloud"))]
#[test]
fn a_build_without_cloud_ignores_poke_url_on_sync() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    let stub = common::stub::Stub::start(vec![]);
    let url = format!("{}/api/mirror/poke/k", stub.url());
    let text = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(&fx.a, &format!("{text}\n[mirror]\npoke_url = \"{url}\"\n"));

    let out = fx.yman(&fx.a).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

/// `claim <id>` as `who`, in `clone`.
fn claim(fx: &Fx, clone: &Path, id: &str, who: &str) -> std::process::Output {
    fx.yman(clone)
        .args(["claim", id, "-a", who])
        .output()
        .unwrap()
}

fn local_tasks(fx: &Fx, clone: &Path) -> String {
    fx.git(clone, &["rev-parse", "refs/yman/local"])
}

/// One claim is one published commit, and the other clone sees it.
#[test]
fn claim_starts_assigns_and_publishes_in_one_commit() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);
    let before = origin_tasks(&fx);

    let out = fx
        .yman(&fx.a)
        .env("YMAN_ACTOR", "ann")
        .args(["claim", "1", "-m", "on it"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "1: status todo -> doing\n1: assignee - -> ann\n1: commented\n"
    );
    assert_eq!(stderr(&out), "note: pushed 1 task commit(s)\n");
    assert_eq!(origin_tasks(&fx), local_tasks(&fx, &fx.a));
    let range = format!("{before}..refs/yman/local");
    assert_eq!(fx.git(&fx.a, &["rev-list", "--count", &range]), "1");

    fx.yman(&fx.b).arg("sync").assert().success();
    let shown = stdout(&fx.yman(&fx.b).args(["show", "1"]).output().unwrap());
    assert!(shown.contains("status: doing"), "{shown}");
    assert!(shown.contains("assignee: ann"), "{shown}");
    assert!(shown.contains("on it"), "{shown}");
}

/// Every way a task can be taken: exit 6, the status and the assignee on
/// stderr, and no commit, the comment included.
#[test]
fn claim_refuses_a_taken_task_and_changes_nothing() {
    let fx = Fx::new();
    fx.shared_titles(&["One", "Two", "Three", "Four", "Five"]);
    let config = fx.read(&fx.a.join(".yman/config.toml"));
    fx.set_config(
        &fx.a,
        &config.replacen("\"doing\"", "\"doing\", \"blocked\"", 1),
    );
    for args in [
        &["set", "1", "--status", "doing", "-a", "mira"][..],
        &["set", "2", "--status", "doing", "-a", "ann"],
        &["set", "3", "--status", "blocked"],
        &["done", "4"],
        &["set", "5", "-a", "mira"],
        &["sync"],
    ] {
        fx.yman(&fx.a).args(args).assert().success();
    }
    let (local, origin) = (local_tasks(&fx, &fx.a), origin_tasks(&fx));

    for (id, why) in [
        ("1", "doing, assigned to mira"),
        ("2", "doing, assigned to ann"),
        ("3", "blocked, unassigned"),
        ("4", "done, unassigned"),
        ("5", "todo, assigned to mira"),
    ] {
        let out = fx
            .yman(&fx.a)
            .args(["claim", id, "-a", "ann", "-m", "on it"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(6), "{id}: {}", stderr(&out));
        assert_eq!(stderr(&out), format!("error: task {id} is taken: {why}\n"));
        assert_eq!(stdout(&out), "", "{id}");
    }
    assert_eq!(local_tasks(&fx, &fx.a), local);
    assert_eq!(origin_tasks(&fx), origin);

    let out = claim(&fx, &fx.a, "5", "mira");
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), "5: status todo -> doing\n");
}

/// The second clone never ran `sync`: `claim` itself finds the first claim.
#[test]
fn claim_sees_a_claim_this_clone_has_not_synced() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);
    assert!(claim(&fx, &fx.b, "1", "bob").status.success());

    let out = claim(&fx, &fx.a, "1", "ann");
    assert_eq!(out.status.code(), Some(6), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        "error: task 1 is taken: doing, assigned to bob\n"
    );
    assert_eq!(local_tasks(&fx, &fx.a), origin_tasks(&fx));
}

/// Bob's claim lands between Ann's fetch and Ann's push. Ann's push is
/// rejected, her commit is dropped, and the second check finds Bob.
#[test]
fn claim_that_loses_the_race_leaves_no_trace() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);
    fx.yman(&fx.b)
        .args(["set", "1", "--status", "doing", "-a", "bob"])
        .assert()
        .success();
    fx.git(
        &fx.b,
        &["push", "-q", "origin", "refs/yman/local:refs/race/b"],
    );
    let pushes = fx.wrap_origin_program(&fx.a, "receive-pack", ADVANCE_TO_B_ONCE);

    let out = claim(&fx, &fx.a, "1", "ann");
    assert_eq!(out.status.code(), Some(6), "{}", stderr(&out));
    assert_eq!(fx.runs(&pushes), 1);
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "error: task 1 is taken: doing, assigned to bob\n"
    );
    assert_eq!(local_tasks(&fx, &fx.a), local_tasks(&fx, &fx.b));
    assert_eq!(origin_tasks(&fx), local_tasks(&fx, &fx.b));
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

/// Origin moved for another task: the claim is made again on top of it.
#[test]
fn claim_retries_when_an_unrelated_change_wins_the_race() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login", "Other"]);
    fx.yman(&fx.b).args(["done", "2"]).assert().success();
    fx.git(
        &fx.b,
        &["push", "-q", "origin", "refs/yman/local:refs/race/b"],
    );
    let pushes = fx.wrap_origin_program(&fx.a, "receive-pack", ADVANCE_TO_B_ONCE);

    let out = claim(&fx, &fx.a, "1", "ann");
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(fx.runs(&pushes), 2);
    assert_eq!(
        stdout(&out),
        "1: status todo -> doing\n1: assignee - -> ann\n"
    );
    assert_eq!(origin_tasks(&fx), local_tasks(&fx, &fx.a));
    let log = fx.git(&fx.a, &["log", "--format=%s", "refs/yman/local"]);
    assert_eq!(log.matches("assignee=-->ann").count(), 1, "{log}");
}

/// A claim that cannot be published is not kept: origin keeps moving, origin
/// refuses the push, or origin is gone.
#[test]
fn claim_that_cannot_be_published_is_dropped() {
    let moving = Fx::new();
    moving.shared_titles(&["Fix login"]);
    let pushes = moving.wrap_origin_program(&moving.a, "receive-pack", ADVANCE_ALWAYS);
    let out = claim(&moving, &moving.a, "1", "ann");
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(moving.runs(&pushes), 3);
    assert_eq!(
        stderr(&out),
        "error: nothing claimed: origin keeps moving; retry yman claim 1\n"
    );

    let refusing = Fx::new();
    refusing.shared_titles(&["Fix login"]);
    let hooks = refusing.pre_receive_hook("exit 1");
    let out = claim(&refusing, &refusing.a, "1", "ann");
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(refusing.runs(&hooks), 1);
    let err = stderr(&out);
    assert!(
        err.ends_with("error: nothing claimed: push failed\n"),
        "{err}"
    );

    let gone = Fx::new();
    gone.shared_titles(&["Fix login"]);
    let nowhere = gone.tmp.path().join("nowhere.git");
    gone.git(
        &gone.a,
        &["remote", "set-url", "origin", nowhere.to_str().unwrap()],
    );
    let before = local_tasks(&gone, &gone.a);
    let out = claim(&gone, &gone.a, "1", "ann");
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.ends_with("error: nothing claimed: fetch failed\n"),
        "{err}"
    );
    assert_eq!(local_tasks(&gone, &gone.a), before);

    for fx in [&moving, &refusing, &gone] {
        let shown = stdout(&fx.yman(&fx.a).args(["show", "1"]).output().unwrap());
        assert!(shown.contains("status: todo"), "{shown}");
        assert!(shown.contains("assignee: -"), "{shown}");
        assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
    }
}

/// Without an origin the clone is the whole tracker.
#[test]
fn claim_without_an_origin_checks_this_clone() {
    let fx = Fx::new();
    fx.git(&fx.a, &["remote", "remove", "origin"]);
    fx.yman(&fx.a).arg("init").assert().success();
    fx.yman(&fx.a).args(["add", "Fix login"]).assert().success();

    let out = claim(&fx, &fx.a, "1", "ann");
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    let out = claim(&fx, &fx.a, "1", "bob");
    assert_eq!(out.status.code(), Some(6), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        "error: task 1 is taken: doing, assigned to ann\n"
    );
}

/// The merge `claim` starts can conflict. It stays in progress, with the
/// markers in the files, for `sync --continue` or `--abort`.
#[test]
fn claim_that_hits_a_conflict_exits_3_and_keeps_the_merge() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);
    fx.yman(&fx.a)
        .args(["set", "1", "--title", "Ours"])
        .assert()
        .success();
    fx.yman(&fx.b)
        .args(["set", "1", "--title", "Theirs"])
        .assert()
        .success();
    fx.yman(&fx.b).arg("sync").assert().success();
    let before = local_tasks(&fx, &fx.a);

    let out = claim(&fx, &fx.a, "1", "ann");
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(stderr(&out).contains("yman sync --continue"));
    let status = fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]);
    assert_ne!(status, "", "the merge was thrown away");
    fx.yman(&fx.a).args(["sync", "--abort"]).assert().success();
    assert_eq!(local_tasks(&fx, &fx.a), before);
}

/// The id meant a task made here, which the merge renumbered. Claiming the
/// task that has the id now would take somebody else's.
#[test]
fn claim_of_a_renumbered_id_claims_nothing() {
    let fx = Fx::new();
    fx.shared_titles(&["Shared"]);
    fx.yman(&fx.b).args(["add", "Theirs"]).assert().success();
    fx.yman(&fx.b).arg("sync").assert().success();
    fx.yman(&fx.a).args(["add", "Ours"]).assert().success();

    let out = claim(&fx, &fx.a, "2", "ann");
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).ends_with("error: nothing claimed: task 2 is now 3; run: yman claim 3\n"),
        "{}",
        stderr(&out)
    );
    assert_eq!(fx.title(&fx.a, "2"), "Theirs");
    let rows = stdout(&fx.yman(&fx.a).args(["ls", "-s", "doing"]).output().unwrap());
    assert_eq!(rows, "");

    let out = claim(&fx, &fx.a, "3", "ann");
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(origin_tasks(&fx), local_tasks(&fx, &fx.a));
}

/// Bad arguments fail before anything is fetched or written.
#[test]
fn claim_checks_its_arguments() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);
    let before = local_tasks(&fx, &fx.a);
    for (args, code, want) in [
        (
            &["claim", "1", "-a", "-"][..],
            1,
            "error: claim needs an assignee; pass -a <who>\n",
        ),
        (&["claim", "1", "-m", " "], 1, "error: empty comment\n"),
        (&["claim", "9"], 4, "error: task 9 not found\n"),
    ] {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?}: {}", stderr(&out));
        assert_eq!(stderr(&out), want, "{args:?}");
    }
    let out = fx.yman(&fx.a).args(["claim", "1", "2"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "one id only");
    assert_eq!(local_tasks(&fx, &fx.a), before);
}

/// `claim` publishes by itself, so `yman.autosync = push` adds no second push.
#[test]
fn claim_pushes_once_with_autosync() {
    let fx = Fx::new();
    fx.shared_titles(&["Fix login"]);
    fx.git(&fx.a, &["config", "yman.autosync", "push"]);
    let hooks = fx.pre_receive_hook("exit 0");

    let out = claim(&fx, &fx.a, "1", "ann");
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(fx.runs(&hooks), 1);
    assert_eq!(stderr(&out), "note: pushed 1 task commit(s)\n");
}

/// Cloud mode refuses `-a` on `claim`, so an agent that copies a claim line
/// with it must see that the line is git mode's, and must find the cloud one.
#[test]
fn claim_lines_name_their_mode() {
    for name in ["docs/agents.md", "skills/yman/SKILL.md"] {
        let text =
            std::fs::read_to_string(format!("{}/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let with_a: Vec<&str> = text
            .lines()
            .filter(|l| l.contains("claim <id> -a"))
            .collect();
        assert!(!with_a.is_empty(), "{name}: no claim line with -a");
        for line in with_a {
            assert!(line.contains("git mode"), "{name}: {line}");
        }
        assert!(
            text.lines()
                .any(|l| l.contains("yman claim <id> -m \"on it\"") && l.contains("cloud mode")),
            "{name}: no cloud claim line"
        );
    }
}

/// Put task `id` where yman 0.16.0 leaves a task closed under a status whose
/// name is not usable: under `<status>/`, with that status in `m.yml`.
/// Returns the new path relative to `.yman`.
fn archive_as(fx: &Fx, clone: &std::path::Path, id: &str, status: &str) -> String {
    fx.yman(clone).args(["done", id]).assert().success();
    let from = fx.task_rel(clone, id);
    let to = from.replacen("done", status, 1);
    let ydir = clone.join(".yman");
    std::fs::create_dir_all(ydir.join(status)).unwrap();
    fx.git(&ydir, &["mv", "--", &from, &to]);
    let meta = ydir.join(&to).join("m.yml");
    let yml = std::fs::read_to_string(&meta).unwrap();
    assert!(yml.contains("status: done\n"), "{yml}");
    fx.write(
        &meta,
        &yml.replace("status: done\n", &format!("status: {status}\n")),
    );
    fx.yman(clone).args(["git", "add", "-A"]).assert().success();
    fx.yman(clone)
        .args(["git", "commit", "-q", "-m", &format!("archive {id}")])
        .assert()
        .success();
    to
}

#[test]
fn a_task_archived_under_an_unusable_status_is_found_and_moved() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    let ydir = fx.a.join(".yman");
    for title in ["one", "two", "three", "four"] {
        fx.yman(&fx.a).args(["add", title]).assert().success();
    }
    let run = |args: &[&str]| {
        let out = fx.yman(&fx.a).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        stdout(&out)
    };
    let meta = |rel: &str| std::fs::read_to_string(ydir.join(rel).join("m.yml")).unwrap();

    let one = archive_as(
        &fx,
        &fx.a,
        "1",
        "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}",
    );
    let two = archive_as(&fx, &fx.a, "2", "won't fix");
    let three = archive_as(&fx, &fx.a, "3", "a/b");
    for (id, title, status, rel) in [
        (
            "1",
            "one",
            "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}",
            &one,
        ),
        ("2", "two", "won't fix", &two),
        ("3", "three", "a/b", &three),
    ] {
        assert!(run(&["show", id]).contains(title), "show {id}");
        let json = run(&["ls", "--all", "--json"]);
        assert!(json.contains(&format!("\"status\":\"{status}\"")), "{json}");
        assert!(json.contains(&format!("\"dir\":\"{rel}\"")), "{json}");
        assert!(run(&["path", id]).trim_end().ends_with(rel.as_str()));
        let log = run(&["log", id]);
        assert!(log.contains(&format!("archive {id}")), "{log}");
        run(&["comment", id, "-m", "still here"]);
        assert!(ydir.join(rel).join("d.md").exists(), "comment {id}");
        assert!(meta(rel).contains(&format!("status: {status}\n")));
    }

    // An untracked file travels with the folder, and an attachment joins it.
    fx.write(&ydir.join(&one).join("note.txt"), "by hand\n");
    let src = fx.a.join("trace.txt");
    fx.write(&src, "trace\n");
    run(&["attach", "1", src.to_str().unwrap()]);
    run(&["move", "1", "done"]);
    let done = fx.task_rel(&fx.a, "1");
    assert!(done.starts_with("done/"), "{done}");
    assert!(ydir.join(&done).join("note.txt").exists());
    assert!(ydir.join(&done).join("f/trace.txt").exists());
    assert!(
        !ydir
            .join("\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}")
            .exists()
    );
    assert_eq!(run(&["move", "1", "done"]), "no changes\n");

    // Any other change keeps the status and moves the folder where it belongs.
    run(&["prio", "2", "2"]);
    let top = fx.task_rel(&fx.a, "2");
    assert_eq!(top, "2.2.two");
    assert!(meta(&top).contains("status: won't fix\n"));
    assert!(!ydir.join("won't fix").exists());
    run(&["move", "2", "done"]);
    assert_eq!(fx.task_rel(&fx.a, "2"), "done/2.2.two");

    // Both directories of a nested name are gone once they are empty.
    fx.write(&ydir.join(&three).join("note.txt"), "by hand\n");
    run(&["move", "3", "done"]);
    let done = fx.task_rel(&fx.a, "3");
    assert!(ydir.join(&done).join("note.txt").exists());
    assert!(!ydir.join("a").exists());

    let four = archive_as(&fx, &fx.a, "4", "a/b");
    let editor = fx.editor_writing("retitle", "# four again\n");
    fx.yman(&fx.a)
        .env("EDITOR", &editor)
        .env("VISUAL", &editor)
        .args(["edit", "4"])
        .assert()
        .success();
    assert!(!ydir.join(&four).exists());
    assert!(ydir.join("a/b/5.4.four-again/m.yml").exists());
    run(&["rm", "-f", "4"]);
    fx.yman(&fx.a).args(["show", "4"]).assert().code(4);
}

#[test]
fn a_reused_id_keeps_the_visible_task_working() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v2_config(&fx.a);
        for title in ["one", "two", "four"] {
            fx.yman(&fx.a).args(["add", title]).assert().success();
        }
        fx.yman(&fx.a)
            .args(["git", "mv", "5.3.four", "5.9.four"])
            .assert()
            .success();
        fx.yman(&fx.a)
            .args(["git", "commit", "-q", "-m", "free id 3"])
            .assert()
            .success();
    });
    let ydir = fx.a.join(".yman");
    // `add` would never hand out 3 twice; 0.16.0 did, after a task it hid.
    fx.yman(&fx.a)
        .args(["git", "mv", "5.9.four", "5.3.four"])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["git", "commit", "-q", "-m", "reuse id 3"])
        .assert()
        .success();
    let before = stdout(
        &fx.yman(&fx.a)
            .args(["ls", "--all", "--json"])
            .output()
            .unwrap(),
    );

    let hidden = "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}";
    let three = ydir.join(hidden).join("5.3.three");
    std::fs::create_dir_all(&three).unwrap();
    fx.write(&three.join("t.md"), "# three\n");
    let meta = std::fs::read_to_string(ydir.join("5.3.four/m.yml")).unwrap();
    // `./` and `//` are dropped when a status is turned into a directory.
    fx.write(
        &three.join("m.yml"),
        &meta.replace("status: todo\n", &format!("status: ./{hidden}\n")),
    );
    fx.yman(&fx.a).args(["git", "add", "-A"]).assert().success();
    fx.yman(&fx.a)
        .args(["git", "commit", "-q", "-m", "hidden three"])
        .assert()
        .success();

    let warning = format!(
        "warning: {hidden}/5.3.three is hidden: id 3 is also used by 5.3.four; \
         rename the folder to a free id\n"
    );
    let out = fx
        .yman(&fx.a)
        .args(["ls", "--all", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), before);
    assert_eq!(
        stderr(&out).matches(&warning).count(),
        1,
        "{}",
        stderr(&out)
    );
    let out = fx.yman(&fx.a).arg("status").output().unwrap();
    assert_eq!(
        stderr(&out).matches(&warning).count(),
        1,
        "{}",
        stderr(&out)
    );

    let out = fx.yman(&fx.a).args(["show", "3"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("four"), "{}", stdout(&out));
    assert!(!stderr(&out).contains("is hidden"), "{}", stderr(&out));
    fx.yman(&fx.a)
        .args(["set", "3", "-m", "note"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    assert!(ydir.join("5.3.four/d.md").exists());
    assert!(!three.join("d.md").exists());
    assert!(three.join("t.md").exists() && three.join("m.yml").exists());

    let free = format!("{hidden}/5.8.three");
    fx.yman(&fx.a)
        .args(["git", "mv", &format!("{hidden}/5.3.three"), &free])
        .assert()
        .success();
    fx.yman(&fx.a)
        .args(["git", "commit", "-q", "-m", "rename"])
        .assert()
        .success();
    let out = fx.yman(&fx.a).args(["show", "8"]).output().unwrap();
    assert!(stdout(&out).contains("three"), "{}", stdout(&out));
}

#[test]
fn sync_keeps_files_added_to_a_task_under_an_unusable_status() {
    let fx = Fx::new();
    let status = "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}";
    fx.shared(|| {
        fx.v2_config(&fx.a);
        // Distinct metadata: git pairs renamed files by content, and five
        // `m.yml` written in one second would otherwise be interchangeable.
        for title in ["both", "comment", "attach", "remove", "old"] {
            let tag = |n: u8| format!("{title}-{n}");
            let who = format!("{title}-owner");
            fx.yman(&fx.a)
                .args(["add", title, "-a", &who])
                .args(["-t", &tag(1), "-t", &tag(2), "-t", &tag(3)])
                .assert()
                .success();
        }
        for id in ["1", "2", "3", "4"] {
            archive_as(&fx, &fx.a, id, status);
        }
    });
    let src = fx.b.join("trace.txt");
    fx.write(&src, "trace\n");
    let src = src.to_str().unwrap();

    fx.yman(&fx.a)
        .args(["move", "1", "2", "3", "done"])
        .assert()
        .success();
    fx.yman(&fx.a).args(["rm", "-f", "4"]).assert().success();
    // What a 0.16.0 clone does to an open task.
    archive_as(&fx, &fx.a, "5", status);

    fx.yman(&fx.b)
        .args(["move", "1", "done"])
        .assert()
        .success();
    fx.yman(&fx.b)
        .args(["comment", "2", "-m", "from b"])
        .assert()
        .success();
    for id in ["3", "5"] {
        fx.yman(&fx.b).args(["attach", id, src]).assert().success();
    }
    // A file with no `m.yml` change, which the removal can take with it.
    let files = fx.b.join(".yman").join(status).join("5.4.remove/f");
    std::fs::create_dir_all(&files).unwrap();
    fx.write(&files.join("trace.txt"), "trace\n");
    // A person's own directory, which no task ever lived in.
    let keep = fx.b.join(".yman/keep notes/5.50.draft");
    std::fs::create_dir_all(&keep).unwrap();
    fx.write(&keep.join("draft.txt"), "draft\n");

    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(&format!(
            "note: dropped {status}/5.4.remove: task 4 was removed on one side"
        )),
        "{}",
        stderr(&out)
    );
    fx.yman(&fx.a).arg("sync").assert().success();

    for clone in [&fx.a, &fx.b] {
        let ydir = clone.join(".yman");
        for rel in [
            "done/5.1.both/m.yml",
            "done/5.2.comment/d.md",
            "done/5.3.attach/f/trace.txt",
        ] {
            assert!(ydir.join(rel).exists(), "{rel}");
        }
        for leaf in ["5.1.both", "5.2.comment", "5.3.attach", "5.4.remove"] {
            assert!(!ydir.join(status).join(leaf).exists(), "{leaf}");
        }
        assert!(!ydir.join("5.5.old").exists());
        assert!(ydir.join(status).join("5.5.old/f/trace.txt").exists());
        assert!(ydir.join("keep notes/5.50.draft/draft.txt").exists());
        let out = fx.yman(clone).args(["ls", "--all"]).output().unwrap();
        assert!(!stderr(&out).contains("is hidden"), "{}", stderr(&out));
        assert!(!stdout(&out).contains("broken"), "{}", stdout(&out));
        fx.yman(clone).args(["show", "5"]).assert().success();
    }
}

/// Every file of the tree under `dir`, `.git` aside, as path and content.
fn files_under(dir: &std::path::Path) -> std::collections::BTreeMap<std::path::PathBuf, String> {
    let mut out = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() == ".git" {
            continue;
        }
        if entry.file_type().unwrap().is_dir() {
            out.extend(files_under(&entry.path()));
        } else {
            let bytes = std::fs::read(entry.path()).unwrap();
            out.insert(entry.path(), String::from_utf8_lossy(&bytes).into_owned());
        }
    }
    out
}

/// Each task of `clone`, as title and folder: those `ls --all` lists, and
/// those its hidden warning names. Fails unless the titles are `expected`,
/// each exactly once.
fn accounted(
    fx: &Fx,
    clone: &std::path::Path,
    expected: &[String],
    stage: &str,
) -> std::collections::BTreeMap<String, String> {
    let out = fx
        .yman(clone)
        .args(["ls", "--all", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{stage}: {}", stderr(&out));
    let json = stdout(&out);
    let until_quote = |s: &str| s.split('"').next().unwrap().to_string();
    let mut found: Vec<(String, String)> = json
        .split("\"title\":\"")
        .skip(1)
        .map(|item| {
            let (_, dir) = item.split_once("\"dir\":\"").unwrap();
            (until_quote(item), until_quote(dir))
        })
        .collect();
    for line in stderr(&out).lines() {
        let Some((rel, _)) = line
            .strip_prefix("warning: ")
            .and_then(|l| l.split_once(" is hidden: "))
        else {
            continue;
        };
        let md = std::fs::read_to_string(clone.join(".yman").join(rel).join("t.md")).unwrap();
        let title = md.lines().next().unwrap().trim_start_matches("# ");
        found.push((title.to_string(), rel.to_string()));
    }
    let mut titles: Vec<&String> = found.iter().map(|(title, _)| title).collect();
    titles.sort();
    let mut want: Vec<&String> = expected.iter().collect();
    want.sort();
    assert_eq!(titles, want, "{stage} in {}", clone.display());
    found.into_iter().collect()
}

#[test]
fn no_task_is_lost_under_an_unusable_status_name() {
    const KINDS: [&str; 5] = [
        "done",
        "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}",
        "won't fix",
        "a/b",
        ".hid",
    ];
    // B only attaches to A's task of these kinds, and that task has no file
    // yet: with nothing else added, git leaves the attachment behind under the
    // old name. To the others B adds a comment too.
    let attach_only = [KINDS[1], "a/b"];
    let fx = Fx::new();
    let mut titles: Vec<String> = Vec::new();
    // What must still be in the folder of each task at the end.
    let mut texts: Vec<Vec<String>> = Vec::new();

    // `add`, with a text of its own in the title, the body and, when `attach`,
    // an attachment.
    // The metadata is distinct too: git pairs renamed files by content.
    let mut create = |attach: bool| {
        let n = titles.len() + 1;
        let title = format!("title[{n}]");
        let body = format!("body[{n}]");
        let attached = format!("attached[{n}]");
        let tag = |i: u8| format!("tag-{n}-{i}");
        fx.yman(&fx.a)
            .args(["add", &title, "-m", &body, "-a", &format!("owner-{n}")])
            .args(["-t", &tag(1), "-t", &tag(2), "-t", &tag(3)])
            .assert()
            .success();
        titles.push(title.clone());
        texts.push(vec![title, body]);
        if attach {
            let src = fx.a.join(format!("a{n}.txt"));
            fx.write(&src, &format!("{attached}\n"));
            fx.yman(&fx.a)
                .args(["attach", &n.to_string(), src.to_str().unwrap()])
                .assert()
                .success();
            texts[n - 1].push(attached);
        }
        n.to_string()
    };

    // Per kind one task that A will move and B edit, and one left alone.
    let mut moved: Vec<String> = Vec::new();
    fx.shared(|| {
        fx.v2_config(&fx.a);
        for kind in KINDS {
            for edited in [true, false] {
                let id = create(!(edited && attach_only.contains(&kind)));
                if kind == "done" {
                    fx.yman(&fx.a).args(["done", &id]).assert().success();
                } else {
                    archive_as(&fx, &fx.a, &id, kind);
                }
                if edited {
                    moved.push(id);
                }
            }
        }
        // A task under a reused id, as a 0.16.0 clone leaves it: it takes the
        // id of a task in a usual directory, so it is hidden.
        let id = create(true);
        let rel = archive_as(&fx, &fx.a, &id, KINDS[1]);
        let reused = rel.replacen(&format!(".{id}."), &format!(".{}.", moved[0]), 1);
        fx.yman(&fx.a)
            .args(["git", "mv", &rel, &reused])
            .assert()
            .success();
        fx.yman(&fx.a)
            .args(["git", "commit", "-q", "-m", "reuse an id"])
            .assert()
            .success();
    });
    for clone in [&fx.a, &fx.b] {
        accounted(&fx, clone, &titles, "fixture");
    }

    // A closes its half; the one already in `done/` changes status instead.
    for (kind, id) in KINDS.iter().zip(&moved) {
        let to = if *kind == "done" { "cancelled" } else { "done" };
        fx.yman(&fx.a).args(["move", id, to]).assert().success();
    }
    // B attaches to the same tasks, and comments on some of them.
    for (kind, id) in KINDS.iter().zip(&moved) {
        let n: usize = id.parse().unwrap();
        let text = format!("from-b[{n}]");
        let src = fx.b.join(format!("b{n}.txt"));
        fx.write(&src, &format!("{text}\n"));
        fx.yman(&fx.b)
            .args(["attach", id, src.to_str().unwrap()])
            .assert()
            .success();
        texts[n - 1].push(text);
        if !attach_only.contains(kind) {
            let text = format!("comment[{n}]");
            fx.yman(&fx.b)
                .args(["comment", id, "-m", &text])
                .assert()
                .success();
            texts[n - 1].push(text);
        }
    }
    // Uncommitted on B when it syncs: an edit and a new file in folders left
    // alone, and a new file in one that A moved.
    for (n, path) in [
        (4, format!("{}/5.4.title-4/t.md", KINDS[1])),
        (8, "a/b/5.8.title-8/note.txt".to_string()),
        (5, "won't fix/5.5.title-5/note.txt".to_string()),
    ] {
        let path = fx.b.join(".yman").join(path);
        let text = format!("dirty[{n}]");
        let before = std::fs::read_to_string(&path).unwrap_or_default();
        fx.write(&path, &format!("{before}\n{text}\n"));
        texts[n - 1].push(text);
    }
    for clone in [&fx.a, &fx.b] {
        accounted(&fx, clone, &titles, "edited");
    }

    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("snapshotted 3 local change(s)"),
        "{}",
        stdout(&out)
    );
    fx.yman(&fx.a).arg("sync").assert().success();

    // The second round has nothing new to carry.
    let mut trees = Vec::new();
    for stage in ["synced", "synced twice"] {
        if stage == "synced twice" {
            for clone in [&fx.a, &fx.b] {
                fx.yman(clone).arg("sync").assert().success();
            }
        }
        for (i, clone) in [&fx.a, &fx.b].into_iter().enumerate() {
            let ydir = clone.join(".yman");
            let folders = accounted(&fx, clone, &titles, stage);
            for (title, texts) in titles.iter().zip(&texts) {
                let files = files_under(&ydir.join(&folders[title]));
                for text in texts {
                    assert!(
                        files.values().any(|f| f.contains(text)),
                        "{stage} in {}: {text} is not in {}",
                        clone.display(),
                        folders[title]
                    );
                }
            }
            if stage == "synced" {
                trees.push(files_under(&ydir));
            } else {
                assert_eq!(files_under(&ydir), trees[i], "{}", clone.display());
            }
        }
    }
}

const UNUSABLE: &str = "\u{433}\u{43e}\u{442}\u{43e}\u{432}\u{43e}";

/// Give the task at `rel` a `created` of its own. Tasks added within one
/// second share it, and it is what tells two tasks of one id apart.
fn born(fx: &Fx, clone: &std::path::Path, rel: &str, day: u8) {
    let path = clone.join(".yman").join(rel).join("m.yml");
    let yml: String = fx
        .read(&path)
        .lines()
        .map(|l| {
            if l.starts_with("created: ") {
                format!("created: 2020-01-0{day}T00:00:00Z\n")
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    fx.write(&path, &yml);
}

/// Commit what is in `.yman` by hand, as a person would.
fn commit_by_hand(fx: &Fx, clone: &std::path::Path) {
    fx.yman(clone).args(["git", "add", "-A"]).assert().success();
    fx.yman(clone)
        .args(["git", "commit", "-q", "-m", "by hand"])
        .assert()
        .success();
}

/// `four`, visible, reuses the id of `three`, which 0.16.0 archived under
/// [`UNUSABLE`] and which is hidden behind it.
fn reused_id(fx: &Fx) {
    fx.v2_config(&fx.a);
    for title in ["one", "two", "three", "four"] {
        fx.yman(&fx.a).args(["add", title]).assert().success();
    }
    archive_as(fx, &fx.a, "3", UNUSABLE);
    fx.yman(&fx.a)
        .args(["git", "mv", "5.4.four", "5.3.four"])
        .assert()
        .success();
    born(fx, &fx.a, &format!("{UNUSABLE}/5.3.three"), 3);
    born(fx, &fx.a, "5.3.four", 4);
    commit_by_hand(fx, &fx.a);
    fx.yman(&fx.a)
        .args(["comment", "3", "-m", "of four"])
        .assert()
        .success();
}

/// `a` publishes what it did, then `b` syncs and must succeed, as must a
/// second sync of `a`. Returns what `b`'s sync said on stderr.
fn sync_b_after_a(fx: &Fx) -> String {
    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    fx.yman(&fx.a).arg("sync").assert().success();
    stderr(&out)
}

#[test]
fn a_removed_task_does_not_give_its_new_files_to_a_hidden_task_of_its_id() {
    let fx = Fx::new();
    fx.shared(|| reused_id(&fx));
    fx.yman(&fx.a).args(["rm", "-f", "3"]).assert().success();
    fx.write(&fx.b.join(".yman/5.3.four/f/x"), "for four\n");

    let err = sync_b_after_a(&fx);
    assert!(
        err.contains("note: dropped 5.3.four: task 3 was removed on one side"),
        "{err}"
    );
    for clone in [&fx.a, &fx.b] {
        let three = clone.join(".yman").join(UNUSABLE).join("5.3.three");
        assert!(three.join("m.yml").exists());
        assert!(!three.join("f/x").exists());
        assert!(!clone.join(".yman/5.3.four").exists());
    }
}

#[test]
fn a_hand_broken_task_is_not_moved_into_another_folder_of_its_id() {
    for other in [format!("{UNUSABLE}/5.3.three"), "old copies/5.3.x".into()] {
        let fx = Fx::new();
        fx.shared(|| {
            reused_id(&fx);
            let hidden = fx.a.join(".yman").join(UNUSABLE).join("5.3.three");
            let copy = fx.a.join(".yman").join(&other);
            if hidden != copy {
                std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
                std::fs::rename(&hidden, &copy).unwrap();
                commit_by_hand(&fx, &fx.a);
            }
        });
        let four = fx.b.join(".yman/5.3.four");
        std::fs::remove_file(four.join("m.yml")).unwrap();
        let there = files_under(&fx.b.join(".yman").join(&other));
        let mine = files_under(&four);
        fx.yman(&fx.a).args(["add", "unrelated"]).assert().success();

        let err = sync_b_after_a(&fx);
        assert!(
            !err.contains("note: moved") && !err.contains("is split"),
            "{other}: {err}"
        );
        assert_eq!(files_under(&four), mine, "{other}");
        assert_eq!(
            files_under(&fx.b.join(".yman").join(&other)),
            there,
            "{other}"
        );
    }
}

#[test]
fn files_added_to_a_removed_hidden_task_do_not_reach_the_task_of_its_id() {
    let fx = Fx::new();
    fx.shared(|| reused_id(&fx));
    let rel = format!("{UNUSABLE}/5.3.three");
    fx.yman(&fx.a)
        .args(["git", "rm", "-rq", "--", &rel])
        .assert()
        .success();
    commit_by_hand(&fx, &fx.a);
    fx.write(&fx.b.join(".yman").join(&rel).join("f/x"), "for three\n");

    let err = sync_b_after_a(&fx);
    assert!(!err.contains("note: moved"), "{err}");
    assert!(
        err.contains(&format!(
            "note: dropped {rel}: task 3 was removed on one side"
        )),
        "{err}"
    );
    for clone in [&fx.a, &fx.b] {
        assert!(!clone.join(".yman/5.3.four/f/x").exists());
        assert!(!clone.join(".yman").join(&rel).exists());
    }
}

/// git quotes such a name unless asked for NUL-separated paths.
#[cfg(unix)]
#[test]
fn a_left_behind_file_with_a_quoted_name_follows_its_task() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.v2_config(&fx.a);
        fx.yman(&fx.a).args(["add", "one"]).assert().success();
        archive_as(&fx, &fx.a, "1", UNUSABLE);
    });
    fx.yman(&fx.a)
        .args(["move", "1", "done"])
        .assert()
        .success();
    let old = fx.b.join(".yman").join(UNUSABLE).join("5.1.one");
    for name in ["a\"b.png", "c\\d.txt"] {
        fx.write(&old.join("f").join(name), "by hand\n");
    }

    sync_b_after_a(&fx);
    for clone in [&fx.a, &fx.b] {
        for name in ["a\"b.png", "c\\d.txt"] {
            assert!(
                clone.join(".yman/done/5.1.one/f").join(name).exists(),
                "{name}"
            );
        }
    }
}

/// A folder that is not the removed task, though it has its id, does not
/// keep the task's remnant alive.
#[test]
fn a_removal_wins_beside_a_folder_of_the_same_id() {
    for case in [".trash", "notes", "hidden"] {
        let fx = Fx::new();
        fx.shared(|| {
            if case == "hidden" {
                reused_id(&fx);
                return;
            }
            fx.v2_config(&fx.a);
            fx.yman(&fx.a).args(["add", "one"]).assert().success();
            if case == "notes" {
                fx.write(&fx.a.join(".yman/notes/5.1.draft/draft.txt"), "draft\n");
            }
        });
        let leaf = if case == "hidden" {
            "5.3.four"
        } else {
            "5.1.one"
        };
        if case == ".trash" {
            std::fs::create_dir_all(fx.a.join(".yman/.trash")).unwrap();
            fx.yman(&fx.a)
                .args(["git", "mv", "5.1.one", ".trash/5.1.x"])
                .assert()
                .success();
            commit_by_hand(&fx, &fx.a);
        } else if case == "notes" {
            // `rm` refuses the id: `notes` is a status directory to yman.
            fx.yman(&fx.a)
                .args(["git", "rm", "-rq", "--", leaf])
                .assert()
                .success();
            commit_by_hand(&fx, &fx.a);
        } else {
            fx.yman(&fx.a).args(["rm", "-f", "3"]).assert().success();
        }
        fx.write(&fx.b.join(".yman").join(leaf).join("f/a"), "late\n");

        let err = sync_b_after_a(&fx);
        assert!(
            err.contains(&format!("note: dropped {leaf}: task ")),
            "{case}: {err}"
        );
        assert!(!fx.b.join(".yman").join(leaf).exists(), "{case}");
    }
}

#[test]
fn a_task_named_folder_of_a_person_renumbers_nothing() {
    let fx = Fx::new();
    fx.shared_titles(&["one"]);
    fx.write(
        &fx.a.join(".yman/keep notes/5.2.draft/draft.txt"),
        "draft\n",
    );
    fx.yman(&fx.b).args(["add", "two"]).assert().success();

    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        !stdout(&out).contains("renumbered 2 ->"),
        "{}",
        stdout(&out)
    );
    assert!(fx.b.join(".yman/5.2.two/m.yml").exists());
}

#[test]
fn a_task_named_folder_of_a_person_in_the_base_hides_no_collision() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.write(
            &fx.a.join(".yman/keep notes/5.2.draft/draft.txt"),
            "draft\n",
        );
    });
    // Both clones give id 2 to a task, as clones that never saw the draft do.
    for (clone, title) in [(&fx.a, "from-a"), (&fx.b, "from-b")] {
        fx.yman(clone).args(["add", title]).assert().success();
        let rel = fx.task_rel(clone, "3");
        fx.yman(clone)
            .args(["git", "mv", &rel, &format!("5.2.{title}")])
            .assert()
            .success();
        commit_by_hand(&fx, clone);
    }

    fx.yman(&fx.a).arg("sync").assert().success();
    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("renumbered 2 ->"), "{}", stdout(&out));
}

#[test]
fn rm_of_a_task_outside_the_status_directories_does_not_promise_a_broken_listing() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "one"]).assert().success();
    let rel = archive_as(&fx, &fx.a, "1", UNUSABLE);
    let swap = fx.a.join(".yman").join(&rel).join(".t.md.swp");
    fx.write(&swap, "vim swap\n");

    let out = fx.yman(&fx.a).args(["rm", "-f", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        format!(
            "warning: {rel} still holds what git does not track; move out what you need and \
             delete {rel} before the next yman sync\n"
        )
    );
    assert!(swap.exists());
}

#[test]
fn one_id_in_two_outside_directories_is_a_duplicate() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    fx.yman(&fx.a).args(["add", "one"]).assert().success();
    let rel = archive_as(&fx, &fx.a, "1", UNUSABLE);
    let copy = fx.a.join(".yman/old copies/5.1.x");
    std::fs::create_dir_all(&copy).unwrap();
    for file in ["t.md", "m.yml"] {
        std::fs::copy(fx.a.join(".yman").join(&rel).join(file), copy.join(file)).unwrap();
    }

    let out = fx.yman(&fx.a).args(["show", "1"]).output().unwrap();
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains(&format!("duplicate task id 1: old copies/5.1.x, {rel}")),
        "{}",
        stderr(&out)
    );
}

/// The other half: a status that `statuses.list` still names.
#[test]
fn a_task_under_an_unusable_status_that_is_still_listed_is_shown_with_it() {
    let fx = Fx::new();
    fx.yman(&fx.a).arg("init").assert().success();
    fx.v2_config(&fx.a);
    let config = fx.a.join(".yman/config.toml");
    let listed = fx.read(&config).replace(
        "\"cancelled\"]\ndefault",
        "\"cancelled\", \"won't fix\"]\ndefault",
    );
    assert!(listed.contains("won't fix"), "{listed}");
    fx.set_config(&fx.a, &listed);
    fx.yman(&fx.a).args(["add", "one"]).assert().success();
    archive_as(&fx, &fx.a, "1", "won't fix");

    let out = fx
        .yman(&fx.a)
        .args(["ls", "--all", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("\"status\":\"won't fix\""),
        "{}",
        stdout(&out)
    );
}

/// A folder `scan` leaves out is nobody's task, so it need not load.
#[test]
fn a_folder_that_is_no_task_does_not_have_to_load_in_a_stopped_merge() {
    let fx = Fx::new();
    fx.shared_titles(&["one"]);
    fx.write(&fx.a.join(".yman/.trash/5.22.gone/m.yml"), "nonsense\n");
    for (clone, body) in [(&fx.a, "from A"), (&fx.b, "from B")] {
        fx.write(
            &clone.join(".yman/5.1.one/t.md"),
            &format!("# one\n\n{body}\n"),
        );
    }
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b).arg("sync").assert().code(3);
    fx.write(&fx.b.join(".yman/5.1.one/t.md"), "# one\n\nfrom both\n");

    let out = fx
        .yman(&fx.b)
        .args(["sync", "--continue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
}

/// `rm` tells the person that the file stays, and it is committed by the next
/// `sync`; that commit is no reason to delete it.
#[test]
fn sync_keeps_a_draft_that_rm_left_in_the_folder() {
    let fx = Fx::new();
    fx.shared_titles(&["one"]);
    let draft = fx.b.join(".yman/5.1.one/draft.txt");
    fx.write(&draft, "unsaved\n");
    fx.yman(&fx.b).args(["rm", "-f", "1"]).assert().success();
    fx.yman(&fx.a).args(["add", "two"]).assert().success();

    let err = sync_b_after_a(&fx);
    assert!(!err.contains("note: dropped"), "{err}");
    assert_eq!(fx.read(&draft), "unsaved\n");
}

#[test]
fn sync_leaves_a_folder_that_lost_its_task_files_by_hand() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.yman(&fx.a).args(["add", "one"]).assert().success();
        fx.yman(&fx.a)
            .args(["comment", "1", "-m", "kept"])
            .assert()
            .success();
    });
    let dir = fx.b.join(".yman/5.1.one");
    for file in ["t.md", "m.yml"] {
        std::fs::remove_file(dir.join(file)).unwrap();
    }
    fx.yman(&fx.a).args(["add", "two"]).assert().success();

    let err = sync_b_after_a(&fx);
    assert!(!err.contains("note: dropped"), "{err}");
    assert!(fx.read(&dir.join("d.md")).contains("kept"));
}

/// What the warning about a hidden task tells the person to do, with and
/// without a new title.
#[test]
fn sync_keeps_files_added_to_a_hidden_task_that_got_a_new_id() {
    for leaf in ["5.9.three", "5.9.drei"] {
        let fx = Fx::new();
        fx.shared(|| reused_id(&fx));
        let old = format!("{UNUSABLE}/5.3.three");
        let new = format!("{UNUSABLE}/{leaf}");
        let ydir = fx.a.join(".yman");
        std::fs::rename(ydir.join(&old), ydir.join(&new)).unwrap();
        commit_by_hand(&fx, &fx.a);
        fx.write(&fx.b.join(".yman").join(&old).join("f/x"), "for three\n");

        let err = sync_b_after_a(&fx);
        assert!(
            err.contains(&format!(
                "warning: {old} holds 1 file(s) of a task that may now be {new}; move out what \
                 you need and delete {old}\n"
            )),
            "{err}"
        );
        assert!(!err.contains("note: dropped"), "{err}");
        for clone in [&fx.a, &fx.b] {
            let ydir = clone.join(".yman");
            assert_eq!(fx.read(&ydir.join(&old).join("f/x")), "for three\n");
            assert!(!ydir.join("5.3.four/f/x").exists());
        }
    }
}

/// An id the base had once needs no `created` to tell tasks apart, and a
/// person may have corrected that field.
#[test]
fn files_of_a_moved_task_whose_created_was_corrected_are_kept() {
    for outside in [false, true] {
        let fx = Fx::new();
        let mut old = "5.1.one".to_string();
        fx.shared(|| {
            fx.v2_config(&fx.a);
            fx.yman(&fx.a).args(["add", "one"]).assert().success();
            if outside {
                old = archive_as(&fx, &fx.a, "1", UNUSABLE);
            }
        });
        born(&fx, &fx.a, &old, 1);
        commit_by_hand(&fx, &fx.a);
        fx.yman(&fx.a)
            .args(["move", "1", "done"])
            .assert()
            .success();
        fx.write(&fx.b.join(".yman").join(&old).join("f/x"), "late\n");

        let err = sync_b_after_a(&fx);
        assert!(!err.contains("note: dropped"), "{old}: {err}");
        // Outside the status directories `created` is the only proof that the
        // two folders are one task, so there the file stays where it was.
        let dir = if outside {
            old.as_str()
        } else {
            "done/5.1.one"
        };
        for clone in [&fx.a, &fx.b] {
            let kept = clone.join(".yman").join(dir).join("f/x");
            assert_eq!(fx.read(&kept), "late\n", "{old}");
        }
    }
}

/// git takes the new task for the removed one under another name, and the
/// merged `m.yml` then has the `created` of the removed one.
#[test]
fn a_removed_task_does_not_give_its_files_to_a_new_task_of_the_same_title() {
    let fx = Fx::new();
    fx.shared(|| {
        fx.yman(&fx.a).args(["add", "one"]).assert().success();
        born(&fx, &fx.a, "5.1.one", 1);
        commit_by_hand(&fx, &fx.a);
    });
    fx.yman(&fx.a).args(["rm", "-f", "1"]).assert().success();
    fx.yman(&fx.a).args(["add", "one"]).assert().success();
    let file = fx.tmp.path().join("x.txt");
    fx.write(&file, "for the first\n");
    fx.yman(&fx.b)
        .args(["attach", "1"])
        .arg(&file)
        .assert()
        .success();

    let err = sync_b_after_a(&fx);
    assert!(err.contains("note: dropped 5.1.one: task 1"), "{err}");
    assert!(!fx.b.join(".yman/5.2.one/f/x.txt").exists());
}

/// The moved task cannot be read, so whether it is gone is not known.
#[test]
fn sync_deletes_nothing_while_the_task_may_still_be_there() {
    for case in ["broken m.yml", "no m.yml"] {
        let fx = Fx::new();
        fx.shared(|| {
            fx.v2_config(&fx.a);
            fx.yman(&fx.a).args(["add", "one"]).assert().success();
            archive_as(&fx, &fx.a, "1", ".hid");
        });
        let ydir = fx.a.join(".yman");
        std::fs::rename(ydir.join(".hid/5.1.one"), ydir.join(".hid/5.1.new")).unwrap();
        let meta = ydir.join(".hid/5.1.new/m.yml");
        if case == "no m.yml" {
            std::fs::remove_file(meta).unwrap();
        } else {
            fx.write(&meta, "nonsense\n");
        }
        commit_by_hand(&fx, &fx.a);
        fx.write(&fx.b.join(".yman/.hid/5.1.one/f/x"), "late\n");

        let err = sync_b_after_a(&fx);
        assert!(!err.contains("note: dropped"), "{case}: {err}");
        let kept = files_under(&fx.b.join(".yman/.hid"));
        assert!(format!("{kept:?}").contains("f/x"), "{case}: {kept:?}");
    }
}

/// Both folders are visible ones after the merge, and still two tasks.
#[test]
fn a_removed_task_does_not_give_its_files_to_a_closed_task_of_its_id() {
    let fx = Fx::new();
    fx.shared(|| reused_id(&fx));
    fx.yman(&fx.a).args(["rm", "-f", "3"]).assert().success();
    fx.yman(&fx.a)
        .args(["move", "3", "done"])
        .assert()
        .success();
    fx.write(&fx.b.join(".yman/5.3.four/f/x"), "for four\n");

    let err = sync_b_after_a(&fx);
    assert!(err.contains("note: dropped 5.3.four: task 3"), "{err}");
    for clone in [&fx.a, &fx.b] {
        assert!(clone.join(".yman/done/5.3.three/m.yml").exists());
        assert!(!clone.join(".yman/done/5.3.three/f/x").exists());
    }
}

#[test]
fn files_follow_a_moved_task_of_a_reused_id_whose_created_was_corrected() {
    let fx = Fx::new();
    fx.shared(|| reused_id(&fx));
    born(&fx, &fx.a, "5.3.four", 5);
    commit_by_hand(&fx, &fx.a);
    fx.yman(&fx.a).args(["done", "3"]).assert().success();
    fx.write(&fx.b.join(".yman/5.3.four/f/x"), "for four\n");

    let err = sync_b_after_a(&fx);
    assert!(!err.contains("note: dropped"), "{err}");
    for clone in [&fx.a, &fx.b] {
        let ydir = clone.join(".yman");
        assert_eq!(fx.read(&ydir.join("done/5.3.four/f/x")), "for four\n");
        assert!(!ydir.join("5.3.four").exists());
    }
}

/// The base had the id once; the other task of it came from a side.
#[test]
fn files_of_a_hidden_task_do_not_reach_a_task_that_a_side_brought_in() {
    let fx = Fx::new();
    let mut old = String::new();
    fx.shared(|| {
        fx.v2_config(&fx.a);
        fx.yman(&fx.a).args(["add", "three"]).assert().success();
        old = archive_as(&fx, &fx.a, "1", UNUSABLE);
        born(&fx, &fx.a, &old, 3);
        commit_by_hand(&fx, &fx.a);
    });
    let ydir = fx.a.join(".yman");
    std::fs::rename(ydir.join(&old), ydir.join(UNUSABLE).join("5.9.three")).unwrap();
    fx.yman(&fx.a).args(["add", "mine"]).assert().success();
    let mine = fx.task_rel(&fx.a, "10");
    std::fs::rename(ydir.join(mine), ydir.join("5.1.mine")).unwrap();
    born(&fx, &fx.a, "5.1.mine", 4);
    commit_by_hand(&fx, &fx.a);
    fx.write(&fx.b.join(".yman").join(&old).join("f/x"), "for three\n");

    let err = sync_b_after_a(&fx);
    assert!(!err.contains("note: moved"), "{err}");
    assert!(!err.contains("note: dropped"), "{err}");
    for clone in [&fx.a, &fx.b] {
        let ydir = clone.join(".yman");
        assert!(!ydir.join("5.1.mine/f/x").exists());
        assert_eq!(fx.read(&ydir.join(&old).join("f/x")), "for three\n");
    }
}

#[test]
fn two_different_tasks_of_one_id_are_told_to_be_renamed_not_deleted() {
    let fx = Fx::new();
    fx.shared(|| {
        reused_id(&fx);
        let ydir = fx.a.join(".yman");
        std::fs::create_dir_all(ydir.join("old tasks")).unwrap();
        std::fs::rename(ydir.join("5.3.four"), ydir.join("old tasks/5.3.four")).unwrap();
        commit_by_hand(&fx, &fx.a);
    });
    fx.yman(&fx.a).args(["add", "here"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.yman(&fx.b)
        .args(["comment", "1", "-m", "there"])
        .assert()
        .success();

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(&format!(
            "duplicate task id 3: old tasks/5.3.four, {UNUSABLE}/5.3.three; they are different \
             tasks, rename one folder to a free id, then: yman sync --continue"
        )),
        "{}",
        stderr(&out)
    );
    let ydir = fx.b.join(".yman");
    std::fs::rename(
        ydir.join("old tasks/5.3.four"),
        ydir.join("old tasks/5.30.four"),
    )
    .unwrap();
    fx.yman(&fx.b)
        .args(["sync", "--continue"])
        .assert()
        .success();
    fx.yman(&fx.a).arg("sync").assert().success();
    for clone in [&fx.a, &fx.b] {
        assert!(fx.has_task(clone, "3") && fx.has_task(clone, "30"));
    }
}

/// As above, but the task moved where a changed `created` proves nothing, so
/// its file is neither moved nor dropped.
#[test]
fn a_file_stays_when_its_task_was_corrected_and_archived_outside() {
    let fx = Fx::new();
    fx.shared(|| reused_id(&fx));
    let ydir = fx.a.join(".yman");
    std::fs::rename(ydir.join("5.3.four"), ydir.join(UNUSABLE).join("5.3.four")).unwrap();
    born(&fx, &fx.a, &format!("{UNUSABLE}/5.3.four"), 5);
    commit_by_hand(&fx, &fx.a);
    fx.write(&fx.b.join(".yman/5.3.four/f/x"), "for four\n");

    let err = sync_b_after_a(&fx);
    assert!(!err.contains("note: dropped"), "{err}");
    for clone in [&fx.a, &fx.b] {
        let ydir = clone.join(".yman");
        assert_eq!(fx.read(&ydir.join("5.3.four/f/x")), "for four\n");
        assert!(ydir.join(UNUSABLE).join("5.3.four/m.yml").exists());
    }
}

/// An `m.yml` that does not parse proves nothing where the base had the id
/// twice: the file stays, and the stop does not advise deleting it.
#[test]
fn a_file_is_not_given_to_an_unreadable_task_of_a_reused_id() {
    let fx = Fx::new();
    fx.shared(|| reused_id(&fx));
    fx.yman(&fx.a).args(["rm", "-f", "3"]).assert().success();
    fx.yman(&fx.a)
        .args(["move", "3", "done"])
        .assert()
        .success();
    fx.write(&fx.a.join(".yman/done/5.3.three/m.yml"), "nonsense\n");
    commit_by_hand(&fx, &fx.a);
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.write(&fx.b.join(".yman/5.3.four/f/x"), "for four\n");

    let out = fx.yman(&fx.b).arg("sync").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(
            "duplicate task id 3: 5.3.four, done/5.3.three; 5.3.four has no m.yml, move out what \
             you need and delete it, then: yman sync --continue"
        ),
        "{}",
        stderr(&out)
    );
    let ydir = fx.b.join(".yman");
    assert_eq!(fx.read(&ydir.join("5.3.four/f/x")), "for four\n");
    assert!(!ydir.join("done/5.3.three/f/x").exists());
    // The command `exit-3.md` gives for finding a free id.
    for (id, used) in [("3", true), ("77", false)] {
        let spec = format!(":(glob)**/[0-9].{id}.*/**");
        let log = fx.git(
            &ydir,
            &["log", "--oneline", "HEAD", "MERGE_HEAD", "--", &spec],
        );
        assert_eq!(!log.trim().is_empty(), used, "{id}: {log}");
    }
}

/// The error lines that follow `note: your text is kept in <path>`, after the
/// file it names is checked to hold `text`. The test sets `TMPDIR` to the
/// fixture's directory, so the file goes with it.
fn kept_text(fx: &Fx, err: &str, text: &str) -> String {
    let (note, rest) = err.split_once('\n').unwrap();
    let path = note
        .strip_prefix("note: your text is kept in ")
        .unwrap_or_else(|| panic!("{err}"));
    assert!(Path::new(path).starts_with(fx.tmp.path()), "{path}");
    assert_eq!(fx.read(Path::new(path)), text);
    rest.to_string()
}

/// `yman` in `dir`, running with its output piped, for a test that acts while
/// it waits.
fn start(fx: &Fx, dir: &Path, args: &[&str], stdin: std::process::Stdio) -> std::process::Child {
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_yman"));
    fx.sandbox(&mut cmd);
    cmd.current_dir(dir)
        .args(args)
        .stdin(stdin)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

/// Wait at most 20 s for `child`; one that is still running then is killed and
/// fails the test.
fn ends(mut child: std::process::Child) -> std::process::Output {
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed().as_secs() >= 20 {
            child.kill().unwrap();
            panic!(
                "still running: {}",
                stderr(&child.wait_with_output().unwrap())
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

/// A fresh tracker in clone A with the tasks `One` (tag `x`) and `Two`.
fn one_and_two() -> Fx {
    let fx = Fx::new();
    for args in [&["init"][..], &["add", "One", "-t", "x"], &["add", "Two"]] {
        fx.yman(&fx.a).args(args).assert().success();
    }
    fx
}

/// `yman <args>` in clone A, which must succeed while another command waits.
fn meanwhile(fx: &Fx, args: &[&str]) -> std::process::Output {
    fx.yman(&fx.a)
        .args(args)
        .timeout(std::time::Duration::from_secs(20))
        .output()
        .unwrap()
}

#[test]
fn a_writer_reading_stdin_does_not_block_another() {
    use std::io::Write;
    for args in [
        &["comment", "1"][..],
        &["add", "Three", "--body-file", "-"],
        &["add", "--sections", "-"],
        &["set", "1", "--body-file", "-"],
        &["state", "set", "--body-file", "-"],
    ] {
        let fx = one_and_two();
        let mut child = start(&fx, &fx.a, args, std::process::Stdio::piped());
        let mut pipe = child.stdin.take().unwrap();
        // More than a pipe holds: once the write returns, yman is reading.
        pipe.write_all(b"# Typed\n").unwrap();
        pipe.write_all("word \n".repeat(40_000).as_bytes()).unwrap();
        let done = meanwhile(&fx, &["done", "2"]);
        drop(pipe);
        let out = ends(child);
        assert!(done.status.success(), "{args:?}: {}", stderr(&done));
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        let log = fx.git(&fx.a.join(".yman"), &["log", "--format=%s"]);
        assert!(
            log.lines().nth(1).unwrap().starts_with("task(2)"),
            "{args:?}: {log}"
        );
    }
}

#[test]
fn comment_written_while_others_worked_lands_in_the_task() {
    let fx = one_and_two();
    let editor = fx.script(
        "ed",
        &format!(
            "echo typed > \"$1\"\ncd '{}' && timeout 20 '{yman}' done 1 && \
             timeout 20 '{yman}' set 1 --title New\n",
            fx.a.display(),
            yman = env!("CARGO_BIN_EXE_yman"),
        ),
    );
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["comment", "1", "-e"])
        .timeout(std::time::Duration::from_secs(60))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.title(&fx.a, "1"), "New");
    assert!(
        fx.read(&fx.task_dir(&fx.a, "1").join("d.md"))
            .contains("typed")
    );
    assert_eq!(fx.git(&fx.a.join(".yman"), &["status", "--porcelain"]), "");
}

#[test]
fn comment_text_is_kept_when_the_task_is_removed_meanwhile() {
    let fx = one_and_two();
    let editor = fx.script(
        "ed",
        &format!(
            "echo typed > \"$1\"\ncd '{}' && timeout 20 '{}' rm 2 -f\n",
            fx.a.display(),
            env!("CARGO_BIN_EXE_yman"),
        ),
    );
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .env("TMPDIR", fx.tmp.path())
        .args(["comment", "2", "-e"])
        .timeout(std::time::Duration::from_secs(60))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    // The editor's own `rm` prints before the note.
    let err = stderr(&out);
    let note = &err[err.find("note: your text is kept in ").expect(&err)..];
    assert_eq!(kept_text(&fx, note, "typed\n"), "error: task 2 not found\n");
}

#[test]
fn add_with_a_merge_started_during_the_editor_keeps_the_text() {
    let fx = one_and_two();
    let editor = fx.script(
        "ed",
        &format!(
            "echo '# typed' > \"$1\"\ncd '{}' && \
             git -C .yman rev-parse HEAD~1 > \"$(git -C .yman rev-parse --git-path MERGE_HEAD)\"\n",
            fx.a.display()
        ),
    );
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .env("TMPDIR", fx.tmp.path())
        .args(["add", "P", "-e"])
        .timeout(std::time::Duration::from_secs(60))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let error = kept_text(&fx, &stderr(&out), "# typed\n");
    assert!(error.starts_with("error: "), "{error}");
    assert_eq!(fx.task_dirs(&fx.a).len(), 2, "{:?}", fx.task_dirs(&fx.a));
}

#[cfg(unix)]
#[test]
fn a_prompt_holds_no_lock_and_only_for_what_it_said() {
    use std::io::{Read, Write};
    for (args, other, answer, code, want) in [
        (&["rm", "1"][..], &["done", "2"][..], "y\n", 0, ""),
        (
            &["rm", "1"],
            &["set", "1", "--title", "New"],
            "y\n",
            1,
            "error: task 1 is now \"New\", not \"One\"; nothing removed, run it again\n",
        ),
        (
            &["rm", "1"],
            &["rm", "1", "-f"],
            "y\n",
            4,
            "error: task 1 not found\n",
        ),
        (&["rm", "1"], &["done", "2"], "n\n", 1, "error: aborted\n"),
        (&["tags", "rm", "x"], &["done", "2"], "y\n", 0, ""),
        (
            &["tags", "rm", "x"],
            &["set", "2", "--tag", "x"],
            "y\n",
            1,
            "error: tag \"x\" is now on 2 tasks, not 1; nothing removed, run it again\n",
        ),
    ] {
        let fx = one_and_two();
        let (mut keys, terminal) = common::pty();
        let mut child = start(&fx, &fx.a, args, terminal.into());
        let mut err = child.stderr.take().unwrap();
        let (mut seen, mut byte) = (Vec::new(), [0]);
        while !seen.ends_with(b"[y/N] ") {
            err.read_exact(&mut byte)
                .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&seen)));
            seen.push(byte[0]);
        }
        let done = meanwhile(&fx, other);
        if !done.status.success() {
            child.kill().unwrap();
        }
        assert!(
            done.status.success(),
            "{args:?} {other:?}: {}",
            stderr(&done)
        );
        let head = fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]);
        keys.write_all(answer.as_bytes()).unwrap();
        let status = ends(child).status;
        let mut rest = String::new();
        err.read_to_string(&mut rest).unwrap();
        assert_eq!(status.code(), Some(code), "{args:?} {other:?}: {rest}");
        if code == 0 {
            assert_ne!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), head);
        } else {
            assert_eq!(rest, want, "{args:?} {other:?}");
            assert_eq!(fx.git(&fx.a.join(".yman"), &["rev-parse", "HEAD"]), head);
        }
    }
}

#[test]
fn a_refused_command_reads_nothing_first() {
    let fx = one_and_two();
    let mark = fx.tmp.path().join("editor-ran");
    let editor = fx.script("ed", &format!(": > '{}'\n", mark.display()));
    for (args, code) in [
        (&["comment", "9"][..], 4),
        (&["set", "9", "--body-file", "-"], 4),
        (&["set", "1", "--status", "nope", "--body-file", "-"], 1),
        (&["set", "1", "-m", " ", "--body-file", "-"], 1),
        (&["add", "X", "-s", "nope", "--body-file", "-"], 1),
        (&["add", "X", "-s", "nope", "-e"], 1),
    ] {
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_yman"));
        fx.sandbox(&mut cmd);
        let mut child = cmd
            .current_dir(&fx.a)
            .env("EDITOR", &editor)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // Held open: a command that reads it never ends.
        let pipe = child.stdin.take();
        let out = ends(child);
        drop(pipe);
        assert_eq!(out.status.code(), Some(code), "{args:?}: {}", stderr(&out));
    }
    assert!(!mark.exists(), "the editor ran");
}

#[test]
fn a_refusal_under_a_held_lock_is_checked_again() {
    use std::io::{BufRead, Read, Write};
    let fx = one_and_two();
    let held = std::fs::File::options()
        .write(true)
        .open(lock_file(&fx.a))
        .unwrap();
    held.lock().unwrap();
    // Another writer is moving the folder: the first look cannot find it.
    let dir = fx.task_dir(&fx.a, "1");
    let aside = fx.tmp.path().join("aside");
    std::fs::rename(&dir, &aside).unwrap();
    let mut child = start(&fx, &fx.a, &["comment", "1"], std::process::Stdio::piped());
    let mut err = std::io::BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    err.read_line(&mut line).unwrap();
    assert_eq!(
        line,
        "note: waiting for another yman command in this clone to finish\n"
    );
    std::fs::rename(&aside, &dir).unwrap();
    drop(held);
    child.stdin.take().unwrap().write_all(b"hi").unwrap();
    let out = ends(child);
    let mut rest = String::new();
    err.read_to_string(&mut rest).unwrap();
    assert!(out.status.success(), "{rest}");
}

/// Clone A pushes a task that clone B has fetched but not fast-forwarded to.
fn fetched_only() -> Fx {
    let fx = Fx::new();
    fx.shared_titles(&[]);
    fx.yman(&fx.a).args(["add", "Fetched"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.git(&fx.b, &["fetch", "origin"]);
    fx
}

/// `yman comment 1` in clone B with its text on stdin.
fn comment_from_stdin_in_b(fx: &Fx) -> std::process::Output {
    use std::io::Write;
    let mut child = start(fx, &fx.b, &["comment", "1"], std::process::Stdio::piped());
    // A refusal closes the pipe before the text is written.
    let _ = child.stdin.take().unwrap().write_all(b"hi");
    ends(child)
}

#[test]
fn comment_finds_a_task_that_is_only_fetched() {
    let fx = fetched_only();
    assert!(fx.task_dirs(&fx.b).is_empty());
    let out = comment_from_stdin_in_b(&fx);
    assert!(out.status.success(), "{}", stderr(&out));
}

#[test]
fn comment_from_stdin_warns_about_the_refresh_policy_once() {
    let fx = fetched_only();
    // B holds the first task and is behind by a second change.
    fx.yman(&fx.b).arg("ls").assert().success();
    fx.yman(&fx.a).args(["add", "Later"]).assert().success();
    fx.yman(&fx.a).arg("sync").assert().success();
    fx.git(&fx.b, &["fetch", "origin"]);
    fx.git(&fx.b, &["config", "yman.refresh", "never"]);
    let out = comment_from_stdin_in_b(&fx);
    assert!(out.status.success(), "{}", stderr(&out));
    let warning = "warning: git config yman.refresh \"never\" is not lazy or manual";
    assert_eq!(stderr(&out).matches(warning).count(), 1, "{}", stderr(&out));
}

#[test]
fn edit_alone_keeps_the_lock_while_its_editor_is_open() {
    let fx = one_and_two();
    let err = fx.tmp.path().join("err");
    let editor = fx.script(
        "ed",
        &format!(
            "echo '# Edited' > \"$1\"\ncd '{}' || exit 1\n'{}' done 2 2>'{err}' &\nn=0\n\
             until grep -q 'waiting for another' '{err}'; do\n\
             n=$((n+1)); [ $n -lt 200 ] || exit 1; sleep 0.1\ndone\n",
            fx.a.display(),
            env!("CARGO_BIN_EXE_yman"),
            err = err.display(),
        ),
    );
    let out = fx
        .yman(&fx.a)
        .env("EDITOR", &editor)
        .args(["edit", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fx.title(&fx.a, "1"), "Edited");
    // `done 2` goes on once `edit` releases the lock.
    let started = std::time::Instant::now();
    while fx.status(&fx.a, "2") != "done" {
        assert!(started.elapsed().as_secs() < 20, "{}", fx.read(&err));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
