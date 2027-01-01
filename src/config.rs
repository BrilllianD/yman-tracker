//! `.yman/config.toml` — committed, shared by everyone on the project.

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::Path;

pub const CONFIG_FILE: &str = "config.toml";

/// Marker error for "this history was converted by a server": a tombstone
/// `config.toml` (`version = 0` and a top-level `moved_to`, mirror section
/// 12). Every load path returns it, so plain commands, `sync` and `init` all
/// print the same hint; it has no exit code of its own.
#[derive(Debug)]
pub struct TrackerMoved {
    pub url: String,
    pub project: String,
}

impl fmt::Display for TrackerMoved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "this tracker moved to {} (project {}); pull the repository to get .yman.toml",
            self.url, self.project
        )
    }
}

impl std::error::Error for TrackerMoved {}

/// `[mirror] poke_url` from the raw TOML: a string kept exactly as written,
/// so an unusable URL fails at poke time with a warning rather than at load.
/// A missing table, a non-table `mirror`, a missing key or text that is not
/// TOML (the typed parse already reported that) gives `None`; a key of any
/// other type fails the load, since the skipped field cannot report it.
fn poke_url(text: &str) -> Result<Option<String>> {
    let Ok(table) = text.parse::<toml::Table>() else {
        return Ok(None);
    };
    let Some(mirror) = table.get("mirror").and_then(|value| value.as_table()) else {
        return Ok(None);
    };
    match mirror.get("poke_url") {
        None => Ok(None),
        Some(value) => match value.as_str() {
            Some(url) => Ok(Some(url.to_string())),
            None => bail!("invalid .yman/config.toml: mirror.poke_url must be a string"),
        },
    }
}

/// The tombstone `text` describes, if it is one: `version` is the integer
/// `0`, and `moved_to` is a string whose last `#` splits it into a non-empty
/// URL and a non-empty project key. Read off the raw TOML, before the typed
/// parse, because `version = 0` fails that parse's schema.
pub(crate) fn tombstone(text: &str) -> Option<TrackerMoved> {
    let table = text.parse::<toml::Table>().ok()?;
    if table.get("version")?.as_integer() != Some(0) {
        return None;
    }
    let (url, project) = table.get("moved_to")?.as_str()?.rsplit_once('#')?;
    if url.is_empty() || project.is_empty() {
        return None;
    }
    Some(TrackerMoved {
        url: url.to_string(),
        project: project.to_string(),
    })
}

/// Refuse an integer `version` this yman does not understand, read off the raw
/// TOML before the typed parse so that a future version is named even when its
/// schema omits or retypes a key. A missing or non-integer version, or text
/// that is not TOML, falls through to the typed parse.
fn check_version(text: &str) -> Result<()> {
    let Ok(table) = text.parse::<toml::Table>() else {
        return Ok(());
    };
    let Some(version) = table.get("version").and_then(|value| value.as_integer()) else {
        return Ok(());
    };
    if version != 1 && version != 2 {
        bail!(
            "invalid .yman/config.toml: unsupported version {version} (this yman understands 1 and 2)"
        );
    }
    Ok(())
}

/// Hard upper bound on `slug.max_bytes`, independent of what the file says.
pub const SLUG_MAX_BYTES_CAP: usize = 240;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    pub version: u32,
    pub ids: IdsCfg,
    pub statuses: StatusesCfg,
    #[serde(default)]
    pub priorities: PrioCfg,
    #[serde(default)]
    pub slug: SlugCfg,
    /// Keys of the file this schema does not define, dotted and sorted.
    /// Not part of the file: `parse` fills it, `warn_unknown` reports it.
    #[serde(skip)]
    pub unknown: Vec<String>,
    /// `[mirror] poke_url`; `parse` fills it, `sync` pokes it.
    #[serde(skip)]
    pub mirror_poke_url: Option<String>,
}

/// Every key `config.toml` defines: top-level keys, and for a table the
/// keys allowed inside it.
const KNOWN_KEYS: [(&str, &[&str]); 6] = [
    ("version", &[]),
    ("ids", &["scheme", "random_len"]),
    (
        "statuses",
        &["list", "default", "start", "done", "cancel", "terminal"],
    ),
    ("priorities", &["default"]),
    ("slug", &["max_bytes"]),
    ("mirror", &["poke_url"]),
];

/// Keys in `text` that `KNOWN_KEYS` does not list. Empty when `text` is not
/// TOML at all: the typed parse has already reported that.
fn unknown_keys(text: &str) -> Vec<String> {
    let Ok(table) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (key, value) in &table {
        let Some((_, subs)) = KNOWN_KEYS.iter().find(|(k, _)| k == key) else {
            found.push(key.clone());
            continue;
        };
        if let Some(inner) = value.as_table() {
            for sub in inner.keys().filter(|s| !subs.contains(&s.as_str())) {
                found.push(format!("{key}.{sub}"));
            }
        }
    }
    found
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct IdsCfg {
    pub scheme: Scheme,
    #[serde(default = "default_random_len")]
    pub random_len: u8,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    Random,
    Seq,
    Author,
}

impl Scheme {
    pub fn as_str(&self) -> &'static str {
        match self {
            Scheme::Random => "random",
            Scheme::Seq => "seq",
            Scheme::Author => "author",
        }
    }
}

impl std::fmt::Display for Scheme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct StatusesCfg {
    pub list: Vec<String>,
    pub default: String,
    /// Status `yman start` moves to. `None` falls back to `list[1]`.
    #[serde(default)]
    pub start: Option<String>,
    /// Status `yman done` moves to. `None` falls back to `list.last()`.
    #[serde(default)]
    pub done: Option<String>,
    /// Status `yman cancel` moves to. No fallback; the command needs it set.
    #[serde(default)]
    pub cancel: Option<String>,
    /// Closed statuses: hidden by `ls`, and archived one directory down.
    /// `None` means "just the done status", which is what version 1 did.
    #[serde(default)]
    pub terminal: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PrioCfg {
    pub default: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SlugCfg {
    pub max_bytes: usize,
}

fn default_random_len() -> u8 {
    4
}

impl Default for PrioCfg {
    fn default() -> Self {
        PrioCfg { default: 5 }
    }
}

impl Default for SlugCfg {
    fn default() -> Self {
        SlugCfg { max_bytes: 200 }
    }
}

impl Config {
    /// The config written by `yman init`.
    pub fn new(scheme: Scheme) -> Config {
        Config {
            version: 2,
            ids: IdsCfg {
                scheme,
                random_len: default_random_len(),
            },
            statuses: StatusesCfg {
                list: vec![
                    "todo".into(),
                    "doing".into(),
                    "done".into(),
                    "cancelled".into(),
                ],
                default: "todo".into(),
                start: Some("doing".into()),
                // Explicit: with two terminal statuses the last list entry
                // would be "cancelled".
                done: Some("done".into()),
                cancel: Some("cancelled".into()),
                terminal: Some(vec!["done".into(), "cancelled".into()]),
            },
            priorities: PrioCfg::default(),
            slug: SlugCfg::default(),
            unknown: Vec::new(),
            mirror_poke_url: None,
        }
    }

    /// Status that `yman start` moves a task to: `statuses.start`, or the
    /// second entry in the list.
    pub fn start_status(&self) -> &str {
        match &self.statuses.start {
            Some(s) => s,
            None => self
                .statuses
                .list
                .get(1)
                .expect("validated: list has >= 2 entries"),
        }
    }

    /// Status that `yman done` moves a task to: `statuses.done`, or the last
    /// entry in the list.
    pub fn done_status(&self) -> &str {
        match &self.statuses.done {
            Some(s) => s,
            None => self
                .statuses
                .list
                .last()
                .expect("validated: list has >= 2 entries"),
        }
    }

    /// Status that `yman cancel` moves a task to. There is no fallback: a
    /// project that wants the verb says which status it means.
    pub fn cancel_status(&self) -> Option<&str> {
        self.statuses.cancel.as_deref()
    }

    /// Is this a closed status? `ls` hides these, and version 2 archives them.
    pub fn is_terminal(&self, s: &str) -> bool {
        match &self.statuses.terminal {
            Some(t) => t.iter().any(|x| x == s),
            None => s == self.done_status(),
        }
    }

    pub fn has_status(&self, s: &str) -> bool {
        self.statuses.list.iter().any(|x| x == s)
    }

    /// Refuse a status `statuses.list` does not carry, with the one wording
    /// every command uses.
    pub fn check_status(&self, s: &str) -> Result<()> {
        if !self.has_status(s) {
            bail!(
                "unknown status \"{s}\"; allowed: {}",
                self.statuses_joined()
            );
        }
        Ok(())
    }

    /// Index of a status in the configured order; unknown statuses sort last.
    pub fn status_index(&self, s: &str) -> usize {
        self.statuses
            .list
            .iter()
            .position(|x| x == s)
            .unwrap_or(self.statuses.list.len())
    }

    /// Directory under `.yman` that a task with this status belongs in, or
    /// `None` for the top level.
    ///
    /// This is the *only* place the archive layout is decided. Putting every
    /// closed task in one shared directory instead of one per status is a
    /// change to this function and to the validation rules behind it.
    pub fn archive_dir<'a>(&self, status: &'a str) -> Option<&'a str> {
        if self.version >= 2 && self.is_terminal(status) {
            Some(status)
        } else {
            None
        }
    }

    /// The effective terminal set, in `statuses.list` order.
    pub fn terminal_joined(&self) -> String {
        self.statuses
            .list
            .iter()
            .map(String::as_str)
            .filter(|s| self.is_terminal(s))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn statuses_joined(&self) -> String {
        self.statuses.list.join(", ")
    }

    pub fn validate(&self) -> Result<()> {
        if self.statuses.list.len() < 2 {
            bail!("invalid .yman/config.toml: statuses.list needs at least 2 entries");
        }
        // A status is written into `m.yml` and matched as typed: a blank one
        // reads back as a missing field, an edge space never matches `-s`,
        // and a repeat is two keys in `status --json`.
        for (i, e) in self.statuses.list.iter().enumerate() {
            if e.trim().is_empty() {
                bail!("invalid .yman/config.toml: statuses.list has an empty entry");
            }
            if e.trim() != e || e.chars().any(char::is_control) {
                bail!(
                    "invalid .yman/config.toml: statuses.list entry \"{}\" has edge \
                     whitespace or a control character",
                    e.escape_debug()
                );
            }
            if self.statuses.list[..i].contains(e) {
                bail!("invalid .yman/config.toml: statuses.list lists \"{e}\" twice");
            }
        }
        if !self.has_status(&self.statuses.default) {
            bail!(
                "invalid .yman/config.toml: statuses.default \"{}\" is not in statuses.list",
                self.statuses.default
            );
        }
        self.validate_statuses()?;
        if self.priorities.default > 9 {
            bail!(
                "invalid .yman/config.toml: priorities.default {} is not in 0..=9",
                self.priorities.default
            );
        }
        if self.slug.max_bytes < 1 || self.slug.max_bytes > SLUG_MAX_BYTES_CAP {
            bail!(
                "invalid .yman/config.toml: slug.max_bytes {} is not in 1..={SLUG_MAX_BYTES_CAP}",
                self.slug.max_bytes
            );
        }
        if self.ids.random_len < 2 || self.ids.random_len > 16 {
            bail!(
                "invalid .yman/config.toml: ids.random_len {} is not in 2..=16",
                self.ids.random_len
            );
        }
        Ok(())
    }

    /// The `[statuses]` rules that arrived with version 2. Split out because
    /// `validate` was already long enough.
    fn validate_statuses(&self) -> Result<()> {
        // The roles and the terminal set are a version 2 feature. A version 1
        // config must keep meaning exactly what it meant before they existed.
        for (key, set) in [
            ("start", self.statuses.start.is_some()),
            ("done", self.statuses.done.is_some()),
            ("cancel", self.statuses.cancel.is_some()),
            ("terminal", self.statuses.terminal.is_some()),
        ] {
            if set && self.version < 2 {
                bail!(
                    "invalid .yman/config.toml: statuses.{key} needs version = 2; \
                     bump version in .yman/config.toml"
                );
            }
        }

        for (key, value) in [
            ("start", &self.statuses.start),
            ("done", &self.statuses.done),
            ("cancel", &self.statuses.cancel),
        ] {
            if let Some(v) = value
                && !self.has_status(v)
            {
                bail!("invalid .yman/config.toml: statuses.{key} \"{v}\" is not in statuses.list");
            }
        }

        if let Some(terminal) = &self.statuses.terminal {
            for (i, e) in terminal.iter().enumerate() {
                if !self.has_status(e) {
                    bail!(
                        "invalid .yman/config.toml: statuses.terminal entry \"{e}\" \
                         is not in statuses.list"
                    );
                }
                check_terminal_dir(e)?;
                for prev in &terminal[..i] {
                    if prev == e {
                        bail!("invalid .yman/config.toml: statuses.terminal lists \"{e}\" twice");
                    }
                    // Two names differing only in case are one directory on
                    // macOS and Windows, so the tasks would silently merge.
                    if prev.eq_ignore_ascii_case(e) {
                        bail!(
                            "invalid .yman/config.toml: statuses.terminal entries \"{prev}\" and \
                             \"{e}\" differ only in case; they would collide on a \
                             case-insensitive filesystem"
                        );
                    }
                }
            }
            // With one closed status, `done` in `terminal` pins it down. With
            // two, deriving it from `list.last()` is a coin flip that passes
            // validation and then quietly makes `yman done` mean "cancelled" —
            // the positional surprise the roles exist to remove.
            if terminal.len() > 1 && self.statuses.done.is_none() {
                bail!(
                    "invalid .yman/config.toml: statuses.terminal lists more than one closed \
                     status, so statuses.done must say which one `yman done` means"
                );
            }
            if !self.is_terminal(self.done_status()) {
                bail!(
                    "invalid .yman/config.toml: statuses.done \"{}\" is not in statuses.terminal",
                    self.done_status()
                );
            }
        } else if self.version >= 2 {
            // No `statuses.terminal`: the done status is the closed one, and
            // version 2 archives it under its own name.
            check_terminal_dir(self.done_status())?;
        }
        if let Some(c) = self.cancel_status()
            && !self.is_terminal(c)
        {
            bail!("invalid .yman/config.toml: statuses.cancel \"{c}\" is not in statuses.terminal");
        }

        // Only version 2 archives, and only version 2 can name these roles, so
        // gating here keeps every legal version 1 config legal. A list of
        // ["todo", "done"] derives start == done == the terminal status, which
        // would trip all three rules below while working perfectly well.
        if self.version >= 2 {
            if self.is_terminal(&self.statuses.default) {
                bail!(
                    "invalid .yman/config.toml: statuses.terminal must not contain \
                     statuses.default \"{}\"",
                    self.statuses.default
                );
            }
            if self.is_terminal(self.start_status()) {
                bail!(
                    "invalid .yman/config.toml: statuses.terminal must not contain the start \
                     status \"{}\"",
                    self.start_status()
                );
            }
            // No "every status is terminal" check: `default` is listed and not
            // terminal (above), so one status always stays open.
        }
        Ok(())
    }

    pub fn parse(text: &str) -> Result<Config> {
        if let Some(moved) = tombstone(text) {
            return Err(moved.into());
        }
        check_version(text)?;
        let mut cfg: Config = match toml::from_str(text) {
            Ok(c) => c,
            Err(e) => bail!("invalid .yman/config.toml: {}", first_line(&e.to_string())),
        };
        cfg.validate()?;
        cfg.mirror_poke_url = poke_url(text)?;
        cfg.unknown = unknown_keys(text);
        Ok(cfg)
    }

    /// Print `warning: .yman/config.toml: unknown key <k> ignored` for each
    /// key in `unknown`, so a typo is seen instead of silently doing nothing.
    pub fn warn_unknown(&self) {
        for key in &self.unknown {
            eprintln!("warning: .yman/config.toml: unknown key {key} ignored");
        }
    }

    pub fn load(ydir: &Path) -> Result<Config> {
        let path = ydir.join(CONFIG_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                bail!("invalid .yman/config.toml: file is missing")
            }
            Err(e) => bail!("invalid .yman/config.toml: {e}"),
        };
        Config::parse(&text)
    }

    pub fn render(&self) -> String {
        // Hand-rolled so the committed file keeps its comments and section
        // order; `toml::to_string` would drop both.
        format!(
            "version = {}\n\n\
             [ids]\n\
             scheme = \"{}\"        # \"random\" | \"seq\" | \"author\"\n\
             random_len = {}        # hex chars, random scheme only\n\n\
             [statuses]\n\
             list = [{}]\n\
             default = \"{}\"\n{}\n\
             [priorities]\n\
             default = {}           # 0..=9\n\n\
             [slug]\n\
             max_bytes = {}         # hard cap {}\n",
            self.version,
            self.ids.scheme,
            self.ids.random_len,
            self.statuses
                .list
                .iter()
                .map(|s| format!("\"{s}\""))
                .collect::<Vec<_>>()
                .join(", "),
            self.statuses.default,
            self.render_status_roles(),
            self.priorities.default,
            self.slug.max_bytes,
            SLUG_MAX_BYTES_CAP,
        )
    }

    /// The optional `[statuses]` keys, as lines to append after `default`.
    /// Empty for version 1, so a version 1 file renders byte for byte as it
    /// did before these keys existed.
    fn render_status_roles(&self) -> String {
        if self.version < 2 {
            return String::new();
        }
        let mut out = String::new();
        if let Some(v) = &self.statuses.start {
            out.push_str(&format!(
                "start = \"{v}\"        # default: second entry in list\n"
            ));
        }
        if let Some(v) = &self.statuses.done {
            out.push_str(&format!(
                "done = \"{v}\"         # default: last entry in list\n"
            ));
        }
        if let Some(v) = &self.statuses.cancel {
            out.push_str(&format!(
                "cancel = \"{v}\"       # no default; `yman cancel` needs it\n"
            ));
        }
        if let Some(v) = &self.statuses.terminal {
            let joined = v
                .iter()
                .map(|s| format!("\"{s}\""))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!(
                "terminal = [{joined}]  # closed; archived under .yman/<status>/\n"
            ));
        }
        out
    }

    pub fn save(&self, ydir: &Path) -> Result<()> {
        std::fs::write(ydir.join(CONFIG_FILE), self.render())?;
        Ok(())
    }
}

/// A terminal status doubles as a directory name under `.yman`; refuse one
/// that cannot be one.
fn check_terminal_dir(status: &str) -> Result<()> {
    if !is_status_dir_name(status) {
        bail!(
            "invalid .yman/config.toml: statuses.terminal entry \"{status}\" is not a usable \
             directory name; use letters, digits, \"_\" and \"-\""
        );
    }
    Ok(())
}

/// A terminal status doubles as a directory name under `.yman`, so it has to
/// survive being one. Checked by hand; there is no `regex` dependency.
///
/// The grammar also does the work of a reserved-name list: `config.toml`,
/// `.git`, `.gitignore`, `t.md` and any `{priority}.{id}.{slug}` folder all
/// contain `.`, which this rejects. A leading `-` is out because `git mv -x`
/// would read it as a flag.
pub fn is_status_dir_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version 1 config: what older trackers hold, since `Config::new` is v2.
    fn base() -> String {
        let mut cfg = Config::new(Scheme::Seq);
        cfg.version = 1;
        cfg.statuses.list.pop();
        cfg.statuses.start = None;
        cfg.statuses.done = None;
        cfg.statuses.cancel = None;
        cfg.statuses.terminal = None;
        cfg.render()
    }

    #[test]
    fn check_status_names_the_allowed_list() {
        let cfg = Config::parse(&Config::new(Scheme::Seq).render()).unwrap();
        assert!(cfg.check_status("todo").is_ok());
        let err = cfg.check_status("nope").unwrap_err().to_string();
        assert_eq!(
            err,
            format!(
                r#"unknown status "nope"; allowed: {}"#,
                cfg.statuses_joined()
            )
        );
        assert_eq!(
            err,
            r#"unknown status "nope"; allowed: todo, doing, done, cancelled"#
        );
    }

    #[test]
    fn round_trip_default() {
        let cfg = Config::parse(&Config::new(Scheme::Seq).render()).unwrap();
        assert_eq!(cfg.version, 2);
        assert_eq!(cfg.cancel_status(), Some("cancelled"));
        assert!(cfg.is_terminal("cancelled"));
        assert_eq!(cfg.done_status(), "done");
    }

    #[test]
    fn round_trip_v1() {
        let cfg = Config::parse(&base()).unwrap();
        assert_eq!(cfg.version, 1);
        assert_eq!(cfg.ids.scheme, Scheme::Seq);
        assert_eq!(cfg.ids.random_len, 4);
        assert_eq!(cfg.statuses.default, "todo");
        assert_eq!(cfg.start_status(), "doing");
        assert_eq!(cfg.done_status(), "done");
        assert_eq!(cfg.priorities.default, 5);
        assert_eq!(cfg.slug.max_bytes, 200);
    }

    #[test]
    fn optional_sections_default() {
        let cfg = Config::parse(
            "version = 1\n[ids]\nscheme = \"random\"\n\
             [statuses]\nlist = [\"a\", \"b\"]\ndefault = \"a\"\n",
        )
        .unwrap();
        assert_eq!(cfg.priorities.default, 5);
        assert_eq!(cfg.slug.max_bytes, 200);
        assert_eq!(cfg.ids.random_len, 4);
    }

    fn reject(text: &str, needle: &str) {
        let err = Config::parse(text).unwrap_err().to_string();
        assert!(
            err.starts_with("invalid .yman/config.toml: "),
            "bad prefix: {err}"
        );
        assert!(err.contains(needle), "{err} does not mention {needle}");
    }

    fn moved(text: &str) -> TrackerMoved {
        Config::parse(text)
            .unwrap_err()
            .downcast::<TrackerMoved>()
            .unwrap()
    }

    #[test]
    fn a_tombstone_config_reports_where_the_tracker_moved() {
        let text = base().replace(
            "version = 1\n",
            "version = 0\nmoved_to = \"https://ymc.example.test#LGT\"\n",
        );
        let moved = moved(&text);
        assert_eq!(moved.url, "https://ymc.example.test");
        assert_eq!(moved.project, "LGT");
        assert_eq!(
            moved.to_string(),
            "this tracker moved to https://ymc.example.test (project LGT); pull the \
             repository to get .yman.toml"
        );
    }

    #[test]
    fn a_tombstone_with_no_tables_is_recognised() {
        let moved = moved("version = 0\nmoved_to = \"https://h#K\"\n");
        assert_eq!(moved.url, "https://h");
        assert_eq!(moved.project, "K");
    }

    #[test]
    fn the_last_hash_splits_the_tombstone() {
        let moved = moved("version = 0\nmoved_to = \"https://ymc.example.test/x#y#LGT\"\n");
        assert_eq!(moved.url, "https://ymc.example.test/x#y");
        assert_eq!(moved.project, "LGT");
    }

    #[test]
    fn a_version_zero_config_that_is_not_a_tombstone_keeps_the_old_error() {
        let needle = "unsupported version 0 (this yman understands 1 and 2)";
        reject(&base().replace("version = 1\n", "version = 0\n"), needle);
        for moved_to in [
            "moved_to = \"https://h\"",
            "moved_to = \"https://h#\"",
            "moved_to = \"#LGT\"",
            "moved_to = 5",
        ] {
            let text = base().replace("version = 1\n", &format!("version = 0\n{moved_to}\n"));
            reject(&text, needle);
        }
    }

    #[test]
    fn a_moved_to_on_any_other_version_is_an_unknown_key() {
        let text = base().replace(
            "version = 1\n",
            "version = 1\nmoved_to = \"https://ymc.example.test#LGT\"\n",
        );
        let cfg = Config::parse(&text).unwrap();
        assert_eq!(cfg.unknown, ["moved_to"]);
    }

    #[test]
    fn rejects_bad_version() {
        reject(
            &base().replace("version = 1", "version = 3"),
            "unsupported version 3 (this yman understands 1 and 2)",
        );
    }

    /// An integer version this yman does not understand is named from the raw
    /// TOML, before the typed parse can complain about a missing or retyped
    /// key.
    #[test]
    fn an_unsupported_version_is_named_before_the_rest_is_read() {
        for (text, version) in [
            ("version = 3\n[statuses]\nlist = [\"todo\", \"doing\"]\n", 3),
            ("version = 3\nstatuses = 5\n", 3),
            ("version = 3\n", 3),
            ("version = -1\n", -1),
            ("version = 4294967296\n", 4294967296_i64),
        ] {
            reject(
                text,
                &format!("unsupported version {version} (this yman understands 1 and 2)"),
            );
        }
        // A missing or non-integer version, or text that is not TOML, still
        // goes through the typed parse.
        reject(
            "[ids]\nscheme = \"seq\"\n",
            "TOML parse error at line 1, column 1",
        );
        reject("version = \"2\"\n", "TOML parse error at line 1, column 11");
        reject("version = 2.0\n", "TOML parse error at line 1, column 11");
        reject(
            "this is not toml at all {",
            "TOML parse error at line 1, column 6",
        );
        // A tombstone is still reported as a moved tracker, not version 0.
        let moved = moved("version = 0\nmoved_to = \"https://h#K\"\n");
        assert_eq!(moved.url, "https://h");
        assert_eq!(moved.project, "K");
    }

    #[test]
    fn rejects_short_status_list() {
        reject(
            &base().replace(
                "list = [\"todo\", \"doing\", \"done\"]",
                "list = [\"todo\"]",
            ),
            "at least 2",
        );
    }

    #[test]
    fn rejects_bad_status_list_entries() {
        let list = "list = [\"todo\", \"doing\", \"done\"]";
        reject(
            &base().replace(list, "list = [\"todo\", \"\", \"done\"]"),
            "statuses.list has an empty entry",
        );
        reject(
            &base().replace(list, "list = [\"todo\", \"  \", \"done\"]"),
            "statuses.list has an empty entry",
        );
        reject(
            &base().replace(list, "list = [\"todo\", \" doing\", \"done\"]"),
            "entry \" doing\" has edge whitespace",
        );
        reject(
            &base().replace(list, "list = [\"todo\", \"do\\ting\", \"done\"]"),
            "entry \"do\\ting\" has edge whitespace or a control character",
        );
        reject(
            &base().replace(list, "list = [\"todo\", \"done\", \"todo\"]"),
            "statuses.list lists \"todo\" twice",
        );
        // A space inside a name is fine; only terminal names become folders.
        let ok = base().replace(list, "list = [\"todo\", \"in review\", \"done\"]");
        Config::parse(&ok).unwrap();
    }

    #[test]
    fn rejects_default_outside_list() {
        reject(
            &base().replace("default = \"todo\"", "default = \"nope\""),
            "nope",
        );
    }

    #[test]
    fn rejects_priority_out_of_range() {
        reject(&base().replace("default = 5 ", "default = 10 "), "0..=9");
    }

    #[test]
    fn rejects_slug_cap() {
        reject(
            &base().replace("max_bytes = 200", "max_bytes = 241"),
            "1..=240",
        );
        reject(
            &base().replace("max_bytes = 200", "max_bytes = 0"),
            "1..=240",
        );
    }

    #[test]
    fn rejects_random_len() {
        reject(
            &base().replace("random_len = 4", "random_len = 1"),
            "2..=16",
        );
        reject(
            &base().replace("random_len = 4", "random_len = 17"),
            "2..=16",
        );
    }

    #[test]
    fn rejects_unknown_scheme() {
        reject(&base().replace("\"seq\"", "\"uuid\""), "");
    }

    #[test]
    fn rejects_garbage() {
        reject("this is not toml at all {", "");
    }

    /// A version 2 config with the roles and the terminal set spelled out.
    fn v2() -> String {
        "version = 2\n[ids]\nscheme = \"seq\"\n\
         [statuses]\n\
         list = [\"todo\", \"doing\", \"blocked\", \"done\", \"cancelled\"]\n\
         default = \"todo\"\n\
         start = \"doing\"\n\
         done = \"done\"\n\
         cancel = \"cancelled\"\n\
         terminal = [\"done\", \"cancelled\"]\n"
            .to_string()
    }

    #[test]
    fn version_two_names_its_roles() {
        let cfg = Config::parse(&v2()).unwrap();
        assert_eq!(cfg.start_status(), "doing");
        assert_eq!(cfg.done_status(), "done");
        assert_eq!(cfg.cancel_status(), Some("cancelled"));
        assert!(cfg.is_terminal("done"));
        assert!(cfg.is_terminal("cancelled"));
        assert!(!cfg.is_terminal("blocked"));
        assert!(!cfg.is_terminal("todo"));
    }

    /// Positional fallbacks, so an untouched file keeps its meaning.
    #[test]
    fn version_one_derives_the_roles_positionally() {
        let cfg = Config::parse(&base()).unwrap();
        assert_eq!(cfg.start_status(), "doing");
        assert_eq!(cfg.done_status(), "done");
        assert_eq!(cfg.cancel_status(), None);
        assert!(cfg.is_terminal("done"));
        assert!(!cfg.is_terminal("doing"));
    }

    #[test]
    fn version_two_round_trips() {
        let cfg = Config::parse(&v2()).unwrap();
        let again = Config::parse(&cfg.render()).unwrap();
        assert_eq!(again.statuses.start.as_deref(), Some("doing"));
        assert_eq!(again.statuses.done.as_deref(), Some("done"));
        assert_eq!(again.statuses.cancel.as_deref(), Some("cancelled"));
        assert_eq!(
            again.statuses.terminal.as_deref(),
            Some(["done".to_string(), "cancelled".to_string()].as_slice())
        );
    }

    #[test]
    fn rejects_new_keys_on_a_version_one_config() {
        for key in ["start = \"doing\"", "done = \"done\"", "cancel = \"done\""] {
            reject(
                &base().replace("default = \"todo\"", &format!("default = \"todo\"\n{key}")),
                "needs version = 2",
            );
        }
        reject(
            &base().replace(
                "default = \"todo\"",
                "default = \"todo\"\nterminal = [\"done\"]",
            ),
            "needs version = 2",
        );
    }

    /// `["todo", "done"]` derives start == done == terminal. It is legal today
    /// and must stay legal, which is why three of the rules are version-gated.
    #[test]
    fn a_two_status_version_one_list_stays_legal() {
        let text = base().replace(
            "list = [\"todo\", \"doing\", \"done\"]",
            "list = [\"todo\", \"done\"]",
        );
        let cfg = Config::parse(&text).unwrap();
        assert_eq!(cfg.start_status(), "done");
        assert_eq!(cfg.done_status(), "done");
    }

    #[test]
    fn rejects_roles_outside_the_list() {
        for (key, needle) in [
            ("start", "statuses.start"),
            ("done", "statuses.done"),
            ("cancel", "statuses.cancel"),
        ] {
            let text = v2().replace(&format!("{key} = "), &format!("{key} = \"nope\" # "));
            reject(&text, needle);
            reject(&text, "is not in statuses.list");
        }
    }

    #[test]
    fn rejects_a_terminal_entry_outside_the_list() {
        reject(
            &v2().replace(
                "terminal = [\"done\", \"cancelled\"]",
                "terminal = [\"nope\"]",
            ),
            "statuses.terminal entry \"nope\" is not in statuses.list",
        );
    }

    #[test]
    fn rejects_a_terminal_entry_that_is_not_a_directory_name() {
        let text = v2()
            .replace(
                "list = [\"todo\", \"doing\", \"blocked\", \"done\", \"cancelled\"]",
                "list = [\"todo\", \"doing\", \"done\", \"won't fix\"]",
            )
            .replace("cancel = \"cancelled\"\n", "")
            .replace(
                "terminal = [\"done\", \"cancelled\"]",
                "terminal = [\"done\", \"won't fix\"]",
            );
        reject(&text, "is not a usable directory name");
    }

    /// With no `statuses.terminal` in version 2, the done status is the
    /// terminal status, so it must pass the directory-name rule too.
    #[test]
    fn rejects_an_implicit_terminal_status_that_is_not_a_directory_name() {
        reject(
            "version = 2\n[ids]\nscheme = \"seq\"\n\
             [statuses]\n\
             list = [\"todo\", \"doing\", \"готово\"]\n\
             default = \"todo\"\n",
            "statuses.terminal entry \"готово\" is not a usable directory name",
        );
        reject(
            "version = 2\n[ids]\nscheme = \"seq\"\n\
             [statuses]\n\
             list = [\"todo\", \"doing\", \"won't fix\", \"done\"]\n\
             default = \"todo\"\n\
             done = \"won't fix\"\n",
            "statuses.terminal entry \"won't fix\" is not a usable directory name",
        );
        let cfg = Config::parse(
            "version = 2\n[ids]\nscheme = \"seq\"\n\
             [statuses]\n\
             list = [\"todo\", \"doing\", \"готово\", \"done\"]\n\
             default = \"todo\"\n\
             done = \"done\"\n",
        )
        .unwrap();
        assert_eq!(cfg.done_status(), "done");
        assert!(cfg.is_terminal("done"));
        assert!(!cfg.is_terminal("готово"));

        let cfg = Config::parse(
            "version = 2\n[ids]\nscheme = \"seq\"\n\
             [statuses]\n\
             list = [\"todo\", \"doing\", \"done\"]\n\
             default = \"todo\"\n",
        )
        .unwrap();
        assert_eq!(cfg.done_status(), "done");
        assert!(cfg.is_terminal("done"));

        let cfg = Config::parse(
            "version = 1\n[ids]\nscheme = \"seq\"\n\
             [statuses]\n\
             list = [\"todo\", \"doing\", \"готово\"]\n\
             default = \"todo\"\n",
        )
        .unwrap();
        assert_eq!(cfg.done_status(), "готово");
        assert!(cfg.archive_dir("готово").is_none());
    }

    #[test]
    fn rejects_a_repeated_terminal_entry() {
        reject(
            &v2().replace("cancel = \"cancelled\"\n", "").replace(
                "terminal = [\"done\", \"cancelled\"]",
                "terminal = [\"done\", \"done\"]",
            ),
            "lists \"done\" twice",
        );
    }

    #[test]
    fn rejects_terminal_entries_differing_only_in_case() {
        reject(
            &v2()
                .replace(
                    "list = [\"todo\", \"doing\", \"blocked\", \"done\", \"cancelled\"]",
                    "list = [\"todo\", \"doing\", \"done\", \"DONE\"]",
                )
                .replace("cancel = \"cancelled\"\n", "")
                .replace(
                    "terminal = [\"done\", \"cancelled\"]",
                    "terminal = [\"done\", \"DONE\"]",
                ),
            "differ only in case",
        );
    }

    #[test]
    fn rejects_a_done_status_outside_the_terminal_set() {
        reject(
            &v2().replace("cancel = \"cancelled\"\n", "").replace(
                "terminal = [\"done\", \"cancelled\"]",
                "terminal = [\"cancelled\"]",
            ),
            "statuses.done \"done\" is not in statuses.terminal",
        );
    }

    /// Two closed statuses and no `statuses.done`: `list.last()` would decide
    /// what `yman done` means, and get it wrong without saying so.
    #[test]
    fn rejects_several_terminal_statuses_without_a_named_done() {
        reject(
            &v2().replace("done = \"done\"\n", ""),
            "statuses.terminal lists more than one closed status, so statuses.done must say \
             which one `yman done` means",
        );
    }

    #[test]
    fn rejects_a_cancel_status_outside_the_terminal_set() {
        reject(
            &v2().replace(
                "terminal = [\"done\", \"cancelled\"]",
                "terminal = [\"done\"]",
            ),
            "statuses.cancel \"cancelled\" is not in statuses.terminal",
        );
    }

    #[test]
    fn rejects_a_terminal_default_or_start() {
        reject(
            &v2().replace(
                "terminal = [\"done\", \"cancelled\"]",
                "terminal = [\"todo\", \"done\", \"cancelled\"]",
            ),
            "must not contain statuses.default \"todo\"",
        );
        reject(
            &v2().replace(
                "terminal = [\"done\", \"cancelled\"]",
                "terminal = [\"doing\", \"done\", \"cancelled\"]",
            ),
            "must not contain the start status \"doing\"",
        );
    }

    #[test]
    fn rejects_a_config_with_no_open_status() {
        reject(
            "version = 2\n[ids]\nscheme = \"seq\"\n\
             [statuses]\nlist = [\"todo\", \"done\"]\ndefault = \"todo\"\n\
             done = \"done\"\nterminal = [\"todo\", \"done\"]\n",
            "must not contain statuses.default",
        );
    }

    /// The grammar is also the reserved-name list: everything yman keeps in
    /// `.yman` contains a `.`, and so does every task folder.
    #[test]
    fn status_dir_grammar_excludes_reserved_and_task_names() {
        for n in [
            "config.toml",
            "state.md",
            ".git",
            ".gitignore",
            ".gitattributes",
            "t.md",
            "m.yml",
            "d.md",
            "decisions.md",
            "5.1.slug",
            "in progress",
            "-done",
            "done/x",
            "",
        ] {
            assert!(!is_status_dir_name(n), "accepted {n}");
        }
        for n in ["done", "cancelled", "wont_fix", "on-hold", "Done2", "f"] {
            assert!(is_status_dir_name(n), "rejected {n}");
        }
    }

    #[test]
    fn a_misspelled_key_still_parses_and_is_recorded() {
        let text = base().replace("[statuses]\n", "[statuses]\nstrat = \"doing\"\n");
        let cfg = Config::parse(&text).unwrap();
        assert_eq!(cfg.unknown, ["statuses.strat"]);
    }

    #[test]
    fn unknown_top_level_keys_and_tables_are_sorted() {
        let text = format!("foo = 1\n{}\n[extra]\nx = 1\n", base());
        let cfg = Config::parse(&text).unwrap();
        assert_eq!(cfg.unknown, ["extra", "foo"]);
    }

    #[test]
    fn a_written_config_has_no_unknown_keys() {
        assert!(Config::parse(&base()).unwrap().unknown.is_empty());
        let fresh = Config::new(Scheme::Seq).render();
        assert!(Config::parse(&fresh).unwrap().unknown.is_empty());
    }

    #[test]
    fn a_mirror_poke_url_is_a_known_key() {
        let text = format!(
            "{}\n[mirror]\npoke_url = \"http://127.0.0.1:9/api/mirror/poke/k\"\n",
            base()
        );
        assert!(Config::parse(&text).unwrap().unknown.is_empty());
    }

    #[test]
    fn a_mirror_poke_url_is_read() {
        let url = " HTTP://127.0.0.1:9/api/Mirror/poke/Key ";
        let text = format!("{}\n[mirror]\npoke_url = \"{url}\"\n", base());
        let cfg = Config::parse(&text).unwrap();
        assert_eq!(cfg.mirror_poke_url.as_deref(), Some(url));
    }

    #[test]
    fn no_mirror_table_reads_as_no_poke_url() {
        let fresh = Config::new(Scheme::Seq).render();
        assert!(Config::parse(&fresh).unwrap().mirror_poke_url.is_none());
    }

    #[test]
    fn a_non_string_poke_url_fails_the_load() {
        let text = format!("{}\n[mirror]\npoke_url = 1\n", base());
        let err = Config::parse(&text).unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid .yman/config.toml: mirror.poke_url must be a string"
        );
    }

    #[test]
    fn another_key_under_mirror_is_still_unknown() {
        let text = format!(
            "{}\n[mirror]\npoke_url = \"http://127.0.0.1:9/api/mirror/poke/k\"\npoke = 1\n",
            base()
        );
        assert_eq!(Config::parse(&text).unwrap().unknown, ["mirror.poke"]);
    }
}
