//! Two clones of one bare remote, on local disk. Nothing here touches the
//! network or the developer's real git configuration, except the loopback stub
//! in `stub.rs`, which listens on `127.0.0.1` only.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

pub mod stub;

/// Removed from every child's environment: what `LEAKY_ENV` in `src/git.rs`
/// strips (keep the two in step), the author and committer overrides, which
/// would beat the `user.name` the scenarios assert, and the ref-format
/// override, which would beat the fixture's `init.defaultRefFormat`. A test in
/// `tests/cli.rs` checks this list against `LEAKY_ENV` and the scripts.
pub const SCRUBBED_ENV: [&str; 23] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_AUTHOR_DATE",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
    "GIT_COMMITTER_DATE",
    "GIT_DEFAULT_REF_FORMAT",
];

/// The variables that steer yman: with `YMAN_URL` and `YMAN_PROJECT` set, a
/// command outside a tracker talks to the cloud server they name. Removed from
/// every child's environment and unset by the scripts that start yman. A test
/// in `tests/cli.rs` checks the copies.
pub const YMAN_ENV: [&str; 5] = [
    "YMAN_AUTHOR",
    "YMAN_ACTOR",
    "YMAN_URL",
    "YMAN_PROJECT",
    "YMAN_TOKEN",
];

/// Proxy variables removed from every child, so a developer's proxy cannot
/// divert a cloud scenario away from its loopback stub. Kept out of
/// `SCRUBBED_ENV`: no `src/` list mirrors these.
pub const PROXY_ENV: [&str; 8] = [
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
];

pub struct Fx {
    pub tmp: TempDir,
    pub remote: PathBuf,
    pub a: PathBuf,
    pub b: PathBuf,
    home: PathBuf,
    gitconfig: PathBuf,
}

impl Fx {
    pub fn new() -> Fx {
        let tmp = TempDir::new().expect("tempdir");
        let base = tmp.path().to_path_buf();
        let home = base.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let gitconfig = home.join(".gitconfig");
        std::fs::write(
            &gitconfig,
            "[user]\n\tname = Test\n\temail = test@example.invalid\n\
             [init]\n\tdefaultBranch = main\n\tdefaultRefFormat = files\n[advice]\n\tdetachedHead = false\n",
        )
        .unwrap();

        let fx = Fx {
            remote: base.join("remote.git"),
            a: base.join("a"),
            b: base.join("b"),
            tmp,
            home,
            gitconfig,
        };

        fx.git_at(&base, &["init", "--bare", "-b", "main", "remote.git"]);
        // Seed the default branch so cloning produces a normal checkout.
        let seed = base.join("seed");
        fx.git_at(&base, &["clone", fx.remote.to_str().unwrap(), "seed"]);
        std::fs::write(seed.join("README.md"), "# project\n").unwrap();
        fx.git_at(&seed, &["add", "-A"]);
        fx.git_at(&seed, &["commit", "-m", "initial"]);
        fx.git_at(&seed, &["push", "origin", "main"]);
        std::fs::remove_dir_all(&seed).unwrap();

        for (dir, who) in [(&fx.a, "A"), (&fx.b, "B")] {
            let name = dir.file_name().unwrap().to_str().unwrap().to_string();
            fx.git_at(&base, &["clone", fx.remote.to_str().unwrap(), &name]);
            fx.git_at(dir, &["config", "user.name", &format!("Test {who}")]);
            fx.git_at(
                dir,
                &[
                    "config",
                    "user.email",
                    &format!("{}@example.invalid", who.to_lowercase()),
                ],
            );
        }
        fx
    }

    /// Apply the sandboxed environment to `cmd`. Every process a test starts
    /// — the fixture's own git calls, `yman`, and a raw `git pull` that fires
    /// hooks — goes through here, so none of them sees the outer repository,
    /// the developer's identity or their git configuration. That includes the
    /// XDG `git/ignore` and `git/attributes` (`XDG_CONFIG_HOME` points into the
    /// tempdir) and the system attributes file (`GIT_ATTR_NOSYSTEM`).
    pub fn sandbox<'c>(&self, cmd: &'c mut Command) -> &'c mut Command {
        // Tracing (`GIT_TRACE*`), templates (`GIT_TEMPLATE_DIR`), editors,
        // pagers, ssh: none of them may reach a scenario. The fixture sets
        // what it needs below.
        for (key, _) in std::env::vars_os() {
            if key.to_str().is_some_and(|k| k.starts_with("GIT_")) {
                cmd.env_remove(&key);
            }
        }
        for key in SCRUBBED_ENV {
            cmd.env_remove(key);
        }
        for key in PROXY_ENV {
            cmd.env_remove(key);
        }
        for key in YMAN_ENV {
            cmd.env_remove(key);
        }
        // Discovery stops before the tempdir's parent, so a scenario that runs
        // outside any clone cannot find a repository the tempdir sits in.
        let ceiling = self.tmp.path().parent().unwrap_or(self.tmp.path());
        cmd.env("HOME", &self.home)
            .env("GIT_CONFIG_GLOBAL", &self.gitconfig)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_CEILING_DIRECTORIES", ceiling)
            .env("EDITOR", "true")
            .env("VISUAL", "")
            .env("TERM", "dumb")
            .env("LC_ALL", "C")
            .env("PATH", self.path())
    }

    /// The `PATH` every sandboxed process sees: the directory of the built
    /// `yman` first, then the inherited one. Whether `yman` is on `PATH` is
    /// then the same on a developer machine and in CI.
    pub fn path(&self) -> String {
        let bin = Path::new(env!("CARGO_BIN_EXE_yman"));
        let dir = bin.parent().unwrap_or(bin);
        format!(
            "{}:{}",
            dir.display(),
            std::env::var("PATH").unwrap_or_default()
        )
    }

    /// The `HOME` every sandboxed process sees, so `~` in a git config value
    /// expands to a directory inside the tempdir.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Append `text` (gitconfig syntax) to the global config every sandboxed
    /// process reads, standing in for the user's `~/.gitconfig`.
    pub fn global_config(&self, text: &str) {
        let mut cur = std::fs::read_to_string(&self.gitconfig).unwrap();
        cur.push_str(text);
        std::fs::write(&self.gitconfig, cur).unwrap();
    }

    /// A `yman` invocation in `dir`, with the sandboxed environment applied.
    pub fn yman(&self, dir: &Path) -> assert_cmd::Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_yman"));
        cmd.current_dir(dir);
        self.sandbox(&mut cmd);
        assert_cmd::Command::from_std(cmd)
    }

    /// [`Fx::yman`] pointed at `stub`: cloud mode with a test token.
    pub fn cloud(&self, dir: &Path, stub: &stub::Stub) -> assert_cmd::Command {
        let mut cmd = self.yman(dir);
        cmd.env("YMAN_URL", stub.url())
            .env("YMAN_PROJECT", "LGT")
            .env("YMAN_TOKEN", "yms_test");
        cmd
    }

    /// The setup most two-clone scenarios start from: `init` in `a`, then
    /// `prepare` (config edits, adds, hand commits, in the order they ran
    /// inline), then `sync` in `a`, then `init` in `b`, each asserted to
    /// succeed.
    pub fn shared(&self, prepare: impl FnOnce()) {
        self.yman(&self.a).arg("init").assert().success();
        prepare();
        self.yman(&self.a).arg("sync").assert().success();
        self.yman(&self.b).arg("init").assert().success();
    }

    /// `shared` whose `prepare` adds each title in `a`.
    pub fn shared_titles(&self, titles: &[&str]) {
        self.shared(|| {
            for title in titles {
                self.yman(&self.a).args(["add", title]).assert().success();
            }
        });
    }

    /// How many `git` processes one `yman` invocation spawns.
    ///
    /// A shim earlier on `PATH` records each spawn and execs the real binary —
    /// the same trick `scripts/synthetic-project.sh` uses, so the number here
    /// is the number the performance notes quote.
    #[cfg(unix)]
    pub fn git_spawns(&self, dir: &Path, args: &[&str]) -> usize {
        self.git_spawn_log(dir, args).len()
    }

    /// The git subcommand of every spawn `git_spawns` counts, in order: the
    /// first argument that is not an option (`-c k=v` and `-C dir` skipped).
    #[cfg(unix)]
    pub fn git_spawn_log(&self, dir: &Path, args: &[&str]) -> Vec<String> {
        use std::os::unix::fs::PermissionsExt;

        let shim_dir = self.tmp.path().join("shim");
        std::fs::create_dir_all(&shim_dir).unwrap();
        let shim = shim_dir.join("git");
        std::fs::write(
            &shim,
            "#!/bin/sh\n\
             sub=; skip=0\n\
             for a in \"$@\"; do\n\
             \tif [ $skip = 1 ]; then skip=0; continue; fi\n\
             \tcase $a in -c|-C) skip=1;; -*) ;; *) sub=$a; break;; esac\n\
             done\n\
             printf '%s\\n' \"$sub\" >> \"$GIT_SPAWN_LOG\"\n\
             PATH=\"$YMAN_REAL_PATH\"\nexport PATH\nexec git \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();

        let log = self.tmp.path().join("git-spawns");
        std::fs::write(&log, "").unwrap();
        let path = self.path();
        self.yman(dir)
            .env("YMAN_REAL_PATH", &path)
            .env("PATH", format!("{}:{path}", shim_dir.display()))
            .env("GIT_SPAWN_LOG", &log)
            .args(args)
            .assert()
            .success();
        self.read(&log).lines().map(str::to_string).collect()
    }

    /// `yman` with a `git` shim first on `PATH`. The shim sets `$sub` to the
    /// git subcommand (the first argument that is not an option; `-c k=v` and
    /// `-C dir` skipped), runs `body` (which may `exit` to fail the call),
    /// then execs the real git with the original arguments. Used to log every
    /// call or to make one fail.
    #[cfg(unix)]
    pub fn yman_shimmed(&self, dir: &Path, body: &str) -> assert_cmd::Command {
        use std::os::unix::fs::PermissionsExt;

        let shim_dir = self.tmp.path().join("shim-body");
        std::fs::create_dir_all(&shim_dir).unwrap();
        let shim = shim_dir.join("git");
        std::fs::write(
            &shim,
            format!(
                "#!/bin/sh\n\
                 sub=; skip=0\n\
                 for a in \"$@\"; do\n\
                 \tif [ $skip = 1 ]; then skip=0; continue; fi\n\
                 \tcase $a in -c|-C) skip=1;; -*) ;; *) sub=$a; break;; esac\n\
                 done\n\
                 {body}\n\
                 PATH=\"$YMAN_REAL_PATH\"\nexport PATH\nexec git \"$@\"\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();

        let path = self.path();
        let mut cmd = self.yman(dir);
        cmd.env("YMAN_REAL_PATH", &path)
            .env("PATH", format!("{}:{path}", shim_dir.display()));
        cmd
    }

    /// Run git, panic on failure, return trimmed stdout.
    pub fn git(&self, dir: &Path, args: &[&str]) -> String {
        self.git_at(dir, args)
    }

    fn git_at(&self, dir: &Path, args: &[&str]) -> String {
        let mut cmd = Command::new("git");
        cmd.current_dir(dir).args(args);
        self.sandbox(&mut cmd);
        let out = cmd.output().expect("git runs");
        if !out.status.success() {
            panic!(
                "git {:?} in {} failed:\n{}",
                args,
                dir.display(),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        String::from_utf8_lossy(&out.stdout).trim_end().to_string()
    }

    /// Same as `git`, but returns the whole output instead of panicking.
    pub fn git_try(&self, dir: &Path, args: &[&str]) -> (bool, String, String) {
        let mut cmd = Command::new("git");
        cmd.current_dir(dir).args(args);
        self.sandbox(&mut cmd);
        let out = cmd.output().expect("git runs");
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).trim_end().to_string(),
            String::from_utf8_lossy(&out.stderr).trim_end().to_string(),
        )
    }

    /// Rewrite `.yman/config.toml` and commit it. There is no CLI for this:
    /// the status roles and the terminal set are a hand edit by design.
    pub fn set_config(&self, clone: &Path, text: &str) {
        let ydir = clone.join(".yman");
        std::fs::write(ydir.join("config.toml"), text).expect("write config.toml");
        self.git(&ydir, &["add", "--", "config.toml"]);
        self.git(
            &ydir,
            &["commit", "-q", "--no-verify", "-m", "yman: config"],
        );
    }

    /// A version 1 config: three statuses, no roles, nothing archived.
    pub fn v1_config(&self, clone: &Path) {
        self.set_config(
            clone,
            "version = 1\n\n\
             [ids]\nscheme = \"seq\"\nrandom_len = 4\n\n\
             [statuses]\n\
             list = [\"todo\", \"doing\", \"done\"]\n\
             default = \"todo\"\n\n\
             [priorities]\ndefault = 5\n\n\
             [slug]\nmax_bytes = 200\n",
        );
    }

    /// A version 2 config with five statuses, two of them closed.
    pub fn v2_config(&self, clone: &Path) {
        self.set_config(
            clone,
            "version = 2\n\n\
             [ids]\nscheme = \"seq\"\nrandom_len = 4\n\n\
             [statuses]\n\
             list = [\"todo\", \"doing\", \"blocked\", \"done\", \"cancelled\"]\n\
             default = \"todo\"\n\
             start = \"doing\"\n\
             done = \"done\"\n\
             cancel = \"cancelled\"\n\
             terminal = [\"done\", \"cancelled\"]\n\n\
             [priorities]\ndefault = 5\n\n\
             [slug]\nmax_bytes = 200\n",
        );
    }

    /// Every task folder in a clone, top level and one directory down, as
    /// paths relative to `.yman`.
    pub fn task_dirs(&self, clone: &Path) -> Vec<PathBuf> {
        let ydir = clone.join(".yman");
        let mut out: Vec<PathBuf> = Vec::new();
        // `{priority}.{id}.{slug}`: a digit, then at least two more parts.
        let is_task =
            |n: &str| n.starts_with(|c: char| c.is_ascii_digit()) && n.split('.').count() >= 3;
        for e in std::fs::read_dir(&ydir).expect("read .yman") {
            let e = e.unwrap();
            if !e.file_type().unwrap().is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if is_task(&name) {
                out.push(PathBuf::from(&name));
                continue;
            }
            if name.starts_with('.') {
                continue;
            }
            // A status directory: archived tasks live one level down.
            for nested in std::fs::read_dir(e.path()).expect("read status dir") {
                let nested = nested.unwrap();
                if !nested.file_type().unwrap().is_dir() {
                    continue;
                }
                let leaf = nested.file_name().to_string_lossy().into_owned();
                if is_task(&leaf) {
                    out.push(PathBuf::from(&name).join(leaf));
                }
            }
        }
        out.sort();
        out
    }

    /// The folder of a task, by id, wherever it currently sits.
    pub fn task_dir(&self, clone: &Path, id: &str) -> PathBuf {
        let ydir = clone.join(".yman");
        let mut hits: Vec<PathBuf> = self
            .task_dirs(clone)
            .into_iter()
            .filter(|rel| {
                let leaf = rel.file_name().unwrap().to_string_lossy().into_owned();
                leaf.split('.').nth(1) == Some(id)
            })
            .map(|rel| ydir.join(rel))
            .collect();
        match hits.len() {
            1 => hits.pop().unwrap(),
            0 => panic!("no task {id} in {}", ydir.display()),
            _ => panic!("several folders for task {id}: {hits:?}"),
        }
    }

    /// Path of a task relative to `.yman`, e.g. `done/5.1.fix-login`.
    pub fn task_rel(&self, clone: &Path, id: &str) -> String {
        self.task_dir(clone, id)
            .strip_prefix(clone.join(".yman"))
            .expect("inside .yman")
            .to_string_lossy()
            .replace('\\', "/")
    }

    pub fn has_task(&self, clone: &Path, id: &str) -> bool {
        self.task_dirs(clone).iter().any(|rel| {
            rel.file_name()
                .map(|n| n.to_string_lossy().split('.').nth(1) == Some(id))
                .unwrap_or(false)
        })
    }

    /// An `$EDITOR` that overwrites whatever file it is handed with
    /// `content`, so editor-driven commands can be driven from a test.
    pub fn editor_writing(&self, name: &str, content: &str) -> PathBuf {
        self.script(
            name,
            &format!("cat > \"$1\" <<'YMAN_FIXTURE_EOF'\n{content}YMAN_FIXTURE_EOF\n"),
        )
    }

    /// An `$EDITOR` that leaves the file alone and exits with `code`.
    pub fn editor_failing(&self, name: &str, code: i32) -> PathBuf {
        self.script(name, &format!("exit {code}\n"))
    }

    /// Stand in for `program` (`receive-pack` or `upload-pack`) whenever
    /// `clone` talks to origin, through `remote.origin.receivepack` or
    /// `remote.origin.uploadpack`. The script runs `body` first, then the real
    /// program, so `body` can move origin's refs at exactly the point another
    /// clone's push would: after this clone's last fetch, before its push sees
    /// the ref advertisement. It runs inside git spawned by the local
    /// transport, so it uses absolute paths and sets its own identity.
    ///
    /// `body` sees `$R` (the bare remote), `$MARK` (a path that does not exist
    /// until `body` creates it, for "only the first time") and `$ID` (an
    /// author/committer environment prefix for `commit-tree`). Every run
    /// appends a line to the returned log, so a scenario can count attempts.
    pub fn wrap_origin_program(&self, clone: &Path, program: &str, body: &str) -> PathBuf {
        let log = self.tmp.path().join(format!("{program}.log"));
        let script = self.script(
            &format!("wrap-{program}"),
            &format!(
                "{}{body}\nexec git {program} \"$@\"\n",
                self.remote_prelude(program, &log)
            ),
        );
        let key = format!("remote.origin.{}", program.replace('-', ""));
        self.git(clone, &["config", &key, script.to_str().unwrap()]);
        log
    }

    /// Install `body` as the bare remote's `pre-receive` hook, with the same
    /// `$R`, `$MARK`, `$ID` and attempt log as [`Fx::wrap_origin_program`].
    /// `body` decides the exit status. The hook runs in git's quarantine, where
    /// ref updates are refused, so moving a ref from here needs
    /// `(unset GIT_QUARANTINE_PATH; git ...)`.
    pub fn pre_receive_hook(&self, body: &str) -> PathBuf {
        let log = self.tmp.path().join("pre-receive.log");
        let text = format!(
            "#!/bin/sh\n{}cat >/dev/null\n{body}\n",
            self.remote_prelude("pre-receive", &log)
        );
        let hook = self.remote.join("hooks/pre-receive");
        std::fs::write(&hook, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        log
    }

    fn remote_prelude(&self, name: &str, log: &Path) -> String {
        let mark = self.tmp.path().join(format!("{name}.mark"));
        format!(
            "R='{}'\nMARK='{}'\n\
             ID='GIT_AUTHOR_NAME=race GIT_AUTHOR_EMAIL=race@example.invalid \
             GIT_COMMITTER_NAME=race GIT_COMMITTER_EMAIL=race@example.invalid'\n\
             printf 'x\\n' >> '{}'\n",
            self.remote.display(),
            mark.display(),
            log.display()
        )
    }

    /// Lines in an attempt log written by a wrapper or hook; 0 if it never
    /// ran (the log does not exist). Any other read error panics: an
    /// unreadable log is not "zero runs".
    pub fn runs(&self, log: &Path) -> usize {
        match std::fs::read_to_string(log) {
            Ok(t) => t.lines().count(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => panic!("read attempt log {}: {e}", log.display()),
        }
    }

    /// An executable `#!/bin/sh` script in the tempdir.
    pub fn script(&self, name: &str, body: &str) -> PathBuf {
        let path = self.tmp.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    pub fn write(&self, path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    pub fn read(&self, path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
    }

    /// Title of a task, read straight off disk.
    pub fn title(&self, clone: &Path, id: &str) -> String {
        let md = self.read(&self.task_dir(clone, id).join("t.md"));
        md.lines()
            .find(|l| l.starts_with("# "))
            .map(|l| l[2..].to_string())
            .unwrap_or_default()
    }

    /// `status` field of a task's m.yml.
    pub fn status(&self, clone: &Path, id: &str) -> String {
        let yml = self.read(&self.task_dir(clone, id).join("m.yml"));
        yml.lines()
            .find_map(|l| l.strip_prefix("status:"))
            .map(|v| v.trim().trim_matches('"').to_string())
            .unwrap_or_default()
    }
}

/// A `pre-receive` hook body that moves origin's `target` to `to`, the first
/// time only. Hooks run in git's quarantine, where ref updates are refused,
/// hence the subshell that leaves it.
pub fn move_once(target: &str, to: &str) -> String {
    format!(
        "[ -e \"$MARK\" ] || {{ touch \"$MARK\"; (unset GIT_QUARANTINE_PATH; \
         git --git-dir=\"$R\" update-ref {target} {to}); }}\nexit 0"
    )
}

/// stdout of a successful yman run.
pub fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Report a scenario that cannot run here. The line goes through the handle,
/// not `eprintln!`, because libtest captures only the print macros: written
/// this way it reaches the terminal above the `ok`. With `YMAN_TEST_NO_SKIP`
/// set and non-empty the skip panics instead, so a run that must not skip
/// (for example CI on a machine known to have the prerequisites) fails.
/// Use as `skip("..."); return;`.
pub fn skip(reason: &str) {
    use std::io::Write;
    if std::env::var_os("YMAN_TEST_NO_SKIP").is_some_and(|v| !v.is_empty()) {
        panic!("skipped: {reason} (YMAN_TEST_NO_SKIP is set)");
    }
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("?");
    let _ = writeln!(std::io::stderr().lock(), "SKIPPED {name}: {reason}");
}

/// The two ends of a new pseudo-terminal: what is written to the first is
/// typed on the second. Declared without a crate, like `src/signal.rs`.
#[cfg(unix)]
pub fn pty() -> (std::fs::File, std::fs::File) {
    use std::ffi::{CStr, c_char, c_int};
    use std::os::fd::FromRawFd;
    unsafe extern "C" {
        fn posix_openpt(flags: c_int) -> c_int;
        fn grantpt(fd: c_int) -> c_int;
        fn unlockpt(fd: c_int) -> c_int;
        fn ptsname(fd: c_int) -> *const c_char;
    }
    // `ptsname` answers from one static buffer, and tests run in threads.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    const O_RDWR: c_int = 2;
    // SAFETY: the descriptor is fresh and owned by the returned file; the
    // name is copied before the lock that guards its buffer is released.
    unsafe {
        let fd = posix_openpt(O_RDWR);
        assert!(fd >= 0, "{}", std::io::Error::last_os_error());
        let master = std::fs::File::from_raw_fd(fd);
        assert_eq!((grantpt(fd), unlockpt(fd)), (0, 0));
        let name = CStr::from_ptr(ptsname(fd)).to_str().unwrap().to_string();
        let slave = std::fs::File::options()
            .read(true)
            .write(true)
            .open(name)
            .unwrap();
        (master, slave)
    }
}
