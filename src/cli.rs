//! clap derive types. No logic lives here.

use crate::config::Scheme;
use crate::repo::MergeConfig;
use crate::task::TaskType;
use clap::{ArgAction, ArgGroup, Args, Parser, Subcommand, ValueEnum, ValueHint};

#[derive(Parser, Debug)]
#[command(
    name = "yman",
    version,
    about = "Task tracker that lives next to the code and syncs through the project's own git remote",
    disable_help_subcommand = true,
    color = clap::ColorChoice::Never,
    after_help = "\
stdout is data; errors, warnings and notes go to stderr.
Exit codes: 0 ok, 1 error, 2 usage, 3 sync merge unresolved, 4 no such task, 5 cloud server down, 6 task taken.
start/done/move/cancel/reopen/prio take several ids and -m <comment>.
Bodies without an editor: add -m <text>, set --body <text>, either --body-file <path|->.
Cloud mode (.yman.toml, YMAN_TOKEN): init --cloud <URL> --project <KEY>, login, inbox [read].
Scripts and agents:  yman guide"
)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// Set up .yman in this repository
    Init(InitArgs),
    /// Create a task
    Add(AddArgs),
    /// List tasks
    #[command(visible_alias = "list")]
    Ls(LsArgs),
    /// Show one task in full
    Show(ShowArgs),
    /// Show a task and the tasks relating to it, with progress
    Plan(PlanArgs),
    /// Open a task's t.md in $VISUAL or $EDITOR
    Edit(IdArgs),
    /// Change fields of a task
    Set(SetArgs),
    /// Take a task: start it and assign it, or fail when it is taken
    Claim(ClaimArgs),
    /// Move a task to the start status
    Start(VerbArgs),
    /// Move a task to the done status
    #[command(visible_alias = "close")]
    Done(VerbArgs),
    /// Move a task to any status
    Move(MoveArgs),
    /// Move a task to the cancel status
    Cancel(VerbArgs),
    /// Move a closed task back to the default status
    Reopen(VerbArgs),
    /// Change a task's priority
    Prio(PrioArgs),
    /// Delete a task
    Rm(RmArgs),
    /// Attach files to a task
    Attach(AttachArgs),
    /// Remove an attachment from a task
    Detach(DetachArgs),
    /// Write an attachment's bytes to stdout
    Cat(CatArgs),
    /// Append a comment to a task's discussion
    Comment(CommentArgs),
    /// Record a decision on a task
    Decide(DecideArgs),
    /// List recorded decisions, one task or all
    Decisions(DecisionsArgs),
    /// Print the absolute path of a task folder
    Path(IdArgs),
    /// List the tags in use
    Tags(TagsArgs),
    /// Print or rewrite the project state summary
    State(StateArgs),
    /// Show the task history log
    Log(LogArgs),
    /// Report the state of .yman and its remote
    Status(StatusArgs),
    /// Store a cloud token for this server (cloud mode only)
    Login(LoginArgs),
    /// List your cloud notifications (cloud mode only)
    Inbox(InboxArgs),
    /// Fast-forward .yman onto the already-fetched remote state
    Refresh(RefreshArgs),
    /// Manage the git hooks that refresh .yman automatically
    Hooks(HooksArgs),
    /// Fetch, merge and push the task history
    Sync(SyncArgs),
    /// Point the old clones of a converted tracker to its server
    Retire(RetireArgs),
    /// Run a raw git command inside .yman
    Git(GitArgs),
    /// Print the short manual for scripts and agents (works anywhere)
    Guide,
    /// Print a shell completion script (works anywhere)
    Completions(CompletionsArgs),
    /// Print the man page in roff, or write every page to a directory (works anywhere)
    Man(ManArgs),
    /// git merge driver for m.yml (called by git, not by people)
    #[command(hide = true)]
    MergeDriver(MergeDriverArgs),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lower")]
pub enum SchemeArg {
    Random,
    Seq,
    Author,
}

impl From<SchemeArg> for Scheme {
    fn from(s: SchemeArg) -> Scheme {
        match s {
            SchemeArg::Random => Scheme::Random,
            SchemeArg::Seq => Scheme::Seq,
            SchemeArg::Author => Scheme::Author,
        }
    }
}

/// `--type`'s values, in the order help and `[possible values: ...]` show.
#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lower")]
pub enum TypeArg {
    Bug,
    Feature,
    Chore,
    Epic,
}

impl From<TypeArg> for TaskType {
    fn from(t: TypeArg) -> TaskType {
        match t {
            TypeArg::Bug => TaskType::Bug,
            TypeArg::Feature => TaskType::Feature,
            TypeArg::Chore => TaskType::Chore,
            TypeArg::Epic => TaskType::Epic,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lower")]
pub enum RefreshPolicy {
    Lazy,
    Manual,
}

impl RefreshPolicy {
    pub fn as_str(&self) -> &'static str {
        match self {
            RefreshPolicy::Lazy => "lazy",
            RefreshPolicy::Manual => "manual",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lower")]
pub enum AutosyncPolicy {
    Off,
    Push,
}

impl AutosyncPolicy {
    pub fn as_str(&self) -> &'static str {
        match self {
            AutosyncPolicy::Off => "off",
            AutosyncPolicy::Push => "push",
        }
    }
}

#[derive(Args, Debug)]
pub struct RetireArgs {
    /// Cloud server the tracker was converted on (default: from .yman.toml)
    #[arg(long, value_name = "URL", requires = "project", value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub cloud: Option<String>,
    /// Project key on the cloud server (with --cloud)
    #[arg(long, value_name = "KEY", requires = "cloud", value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub project: Option<String>,
}

#[derive(Args, Debug)]
pub struct InitArgs {
    /// How task ids are generated (stored in config.toml)
    #[arg(long = "id-scheme", value_name = "SCHEME")]
    pub id_scheme: Option<SchemeArg>,
    /// Prefix for the "author" id scheme
    #[arg(long, value_name = "PFX")]
    pub author: Option<String>,
    /// Remote URL to use when the repo has no "origin"
    #[arg(long, value_name = "URL")]
    pub remote: Option<String>,
    /// Do not talk to the remote
    #[arg(long)]
    pub offline: bool,
    /// Also install the post-merge / post-checkout refresh hooks
    #[arg(long)]
    pub hooks: bool,
    /// When to pick up already-fetched remote task commits
    #[arg(long, value_name = "WHEN")]
    pub refresh: Option<RefreshPolicy>,
    /// Push task commits to origin after every change
    #[arg(long, value_name = "WHEN")]
    pub autosync: Option<AutosyncPolicy>,
    /// Use the cloud tracker at URL: check it, then write .yman.toml
    #[arg(long, value_name = "URL", requires = "project", conflicts_with_all = ["id_scheme", "author", "remote", "offline", "hooks", "refresh", "autosync"])]
    pub cloud: Option<String>,
    /// Project key on the cloud server (with --cloud)
    #[arg(long, value_name = "KEY", requires = "cloud", value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub project: Option<String>,
}

#[derive(Args, Debug)]
pub struct AddArgs {
    /// Task title
    #[arg(required_unless_present = "sections")]
    pub title: Option<String>,
    /// Priority, 0 (highest) to 9
    #[arg(short = 'p', long, value_name = "N", value_parser = clap::value_parser!(u8).range(0..=9))]
    pub priority: Option<u8>,
    /// Initial status
    #[arg(short = 's', long, value_name = "STATUS", conflicts_with = "waits_on")]
    pub status: Option<String>,
    /// Tag (repeatable)
    #[arg(short = 't', long = "tag", value_name = "TAG", action = ArgAction::Append)]
    pub tags: Vec<String>,
    /// Task type (default: feature)
    #[arg(long = "type", value_name = "TYPE")]
    pub kind: Option<TypeArg>,
    /// Body text
    #[arg(short = 'm', long, value_name = "TEXT")]
    pub message: Option<String>,
    /// Body read from a file, `-` for stdin
    #[arg(long = "body-file", value_name = "PATH", value_hint = ValueHint::FilePath, conflicts_with_all = ["message", "edit"])]
    pub body_file: Option<String>,
    /// Open the new t.md in $VISUAL or $EDITOR
    #[arg(short = 'e', long)]
    pub edit: bool,
    /// Assignee
    #[arg(short = 'a', long, value_name = "WHO")]
    pub assignee: Option<String>,
    /// Link (repeatable)
    #[arg(long = "link", value_name = "URL", action = ArgAction::Append)]
    pub links: Vec<String>,
    /// Related task id (repeatable)
    #[arg(long = "relate", value_name = "ID", action = ArgAction::Append)]
    pub related: Vec<String>,
    /// Relate to a task this one waits on and set status "blocked" (repeatable)
    #[arg(long = "waits-on", value_name = "ID", action = ArgAction::Append)]
    pub waits_on: Vec<String>,
    /// One task per `# Title` section of a markdown file, `-` for stdin
    #[arg(long, value_name = "PATH", value_hint = ValueHint::FilePath, conflicts_with_all = ["title", "message", "body_file", "edit"])]
    pub sections: Option<String>,
}

#[derive(Args, Debug)]
pub struct LsArgs {
    /// Only these statuses (repeatable)
    #[arg(short = 's', long = "status", value_name = "STATUS", action = ArgAction::Append)]
    pub statuses: Vec<String>,
    /// Only tasks carrying all of these tags (repeatable)
    #[arg(short = 't', long = "tag", value_name = "TAG", action = ArgAction::Append)]
    pub tags: Vec<String>,
    /// Only tasks of any of these types (repeatable)
    #[arg(long = "type", value_name = "TYPE", action = ArgAction::Append)]
    pub types: Vec<TypeArg>,
    /// Include closed tasks (those in a terminal status)
    #[arg(short = 'a', long)]
    pub all: bool,
    /// Only tasks whose title or body contains TEXT (case-insensitive)
    #[arg(short = 'q', long = "grep", value_name = "TEXT")]
    pub grep: Option<String>,
    /// Only tasks assigned to WHO; `-` means unassigned
    #[arg(long, value_name = "WHO")]
    pub assignee: Option<String>,
    /// Only tasks at this priority
    #[arg(short = 'p', long, value_name = "N", value_parser = clap::value_parser!(u8).range(0..=9))]
    pub priority: Option<u8>,
    /// Only tasks whose related list contains ID
    #[arg(long, value_name = "ID")]
    pub related: Option<String>,
    /// Print at most N tasks, after sorting
    #[arg(short = 'n', long = "limit", value_name = "N")]
    pub limit: Option<usize>,
    /// Also print each task's body: indented under its row, or as "body" in JSON
    #[arg(short = 'l', long)]
    pub long: bool,
    /// Print JSON instead of the table
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct IdArgs {
    /// Task id
    pub id: String,
}

#[derive(Args, Debug)]
pub struct ShowArgs {
    /// Task ids
    #[arg(required = true)]
    pub ids: Vec<String>,
    /// Print only the last N discussion entries (0 hides the discussion)
    #[arg(short = 'n', long = "comments", value_name = "N")]
    pub comments: Option<usize>,
    /// Print JSON instead of the text block
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct PlanArgs {
    /// Task id
    pub id: String,
    /// Include closed steps
    #[arg(short = 'a', long)]
    pub all: bool,
    /// Print at most N steps, after sorting
    #[arg(short = 'n', long = "limit", value_name = "N")]
    pub limit: Option<usize>,
    /// Also print each step's body: indented under its row, or as "body" in JSON
    #[arg(short = 'l', long)]
    pub long: bool,
    /// Print JSON instead of the text block
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ClaimArgs {
    /// Task id
    pub id: String,
    /// Who takes it (git mode only); default: $YMAN_ACTOR, else git's user.name
    #[arg(short = 'a', long, value_name = "WHO")]
    pub assignee: Option<String>,
    /// Append a comment in the same commit
    #[arg(short = 'm', long, value_name = "TEXT")]
    pub message: Option<String>,
}

/// `start`, `done`, `cancel`, `reopen`.
#[derive(Args, Debug)]
pub struct VerbArgs {
    /// Task ids
    #[arg(required = true, value_name = "ID")]
    pub ids: Vec<String>,
    /// Append a comment in the same commit
    #[arg(short = 'm', long, value_name = "TEXT")]
    pub message: Option<String>,
}

#[derive(Args, Debug)]
pub struct MoveArgs {
    /// Task ids
    #[arg(required = true, value_name = "ID")]
    pub ids: Vec<String>,
    /// Status to move them to
    pub status: String,
    /// Append a comment in the same commit
    #[arg(short = 'm', long, value_name = "TEXT")]
    pub message: Option<String>,
}

#[derive(Args, Debug)]
#[command(group(
    ArgGroup::new("changes")
        .required(true)
        .multiple(true)
        .args([
            "status", "priority", "title", "kind", "assignee", "no_assignee",
            "tag", "untag", "link", "unlink", "relate", "unrelate", "waits_on",
            "message", "body", "body_file",
        ])
))]
pub struct SetArgs {
    /// Task id
    pub id: String,
    /// New status
    #[arg(long, value_name = "STATUS", conflicts_with = "waits_on")]
    pub status: Option<String>,
    /// New priority, 0 (highest) to 9
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(0..=9))]
    pub priority: Option<u8>,
    /// New title (renames the folder)
    #[arg(long, value_name = "TITLE")]
    pub title: Option<String>,
    /// New task type
    #[arg(long = "type", value_name = "TYPE")]
    pub kind: Option<TypeArg>,
    /// Assignee
    #[arg(short = 'a', long, value_name = "WHO", conflicts_with = "no_assignee")]
    pub assignee: Option<String>,
    /// Clear the assignee
    #[arg(long = "no-assignee")]
    pub no_assignee: bool,
    /// Add a tag (repeatable)
    #[arg(long = "tag", value_name = "TAG", action = ArgAction::Append)]
    pub tag: Vec<String>,
    /// Remove a tag (repeatable)
    #[arg(long = "untag", value_name = "TAG", action = ArgAction::Append)]
    pub untag: Vec<String>,
    /// Add a link (repeatable)
    #[arg(long = "link", value_name = "URL", action = ArgAction::Append)]
    pub link: Vec<String>,
    /// Remove a link (repeatable)
    #[arg(long = "unlink", value_name = "URL", action = ArgAction::Append)]
    pub unlink: Vec<String>,
    /// Add a related task id (repeatable)
    #[arg(long = "relate", value_name = "ID", action = ArgAction::Append)]
    pub relate: Vec<String>,
    /// Remove a related task id (repeatable)
    #[arg(long = "unrelate", value_name = "ID", action = ArgAction::Append)]
    pub unrelate: Vec<String>,
    /// Relate to a task this one waits on and set status "blocked" (repeatable)
    #[arg(long = "waits-on", value_name = "ID", action = ArgAction::Append)]
    pub waits_on: Vec<String>,
    /// Append a comment in the same commit
    #[arg(short = 'm', long, value_name = "TEXT")]
    pub message: Option<String>,
    /// Replace the body; an empty string clears it
    #[arg(long, value_name = "TEXT", conflicts_with = "body_file")]
    pub body: Option<String>,
    /// Replace the body with a file's contents, `-` for stdin
    #[arg(long = "body-file", value_name = "PATH", value_hint = ValueHint::FilePath)]
    pub body_file: Option<String>,
}

#[derive(Args, Debug)]
pub struct PrioArgs {
    /// Task ids
    #[arg(required = true, value_name = "ID")]
    pub ids: Vec<String>,
    /// New priority, 0 (highest) to 9
    #[arg(value_parser = clap::value_parser!(u8).range(0..=9))]
    pub priority: u8,
    /// Append a comment in the same commit
    #[arg(short = 'm', long, value_name = "TEXT")]
    pub message: Option<String>,
}

#[derive(Args, Debug)]
pub struct RmArgs {
    /// Task id
    pub id: String,
    /// Do not ask for confirmation
    #[arg(short = 'f', long)]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct AttachArgs {
    /// Task id
    pub id: String,
    /// Files to attach
    #[arg(required = true)]
    pub files: Vec<std::path::PathBuf>,
    /// Store the file under this name (single file only)
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,
    /// Overwrite an attachment with the same name
    #[arg(long)]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct DetachArgs {
    /// Task id
    pub id: String,
    /// Attachment name
    pub name: String,
}

#[derive(Args, Debug)]
pub struct CatArgs {
    /// Task id
    pub id: String,
    /// Attachment name
    pub name: String,
}

#[derive(Args, Debug)]
pub struct CommentArgs {
    /// Task id
    pub id: String,
    /// Comment text
    #[arg(short = 'm', long, value_name = "TEXT")]
    pub message: Option<String>,
    /// Write the comment in $VISUAL or $EDITOR
    #[arg(short = 'e', long, conflicts_with = "message")]
    pub edit: bool,
}

/// `--result`'s values, in the order help and `[possible values: ...]` show.
#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lower")]
pub enum ResultArg {
    Keep,
    Revert,
    Open,
    Done,
}

impl ResultArg {
    pub fn as_str(&self) -> &'static str {
        match self {
            ResultArg::Keep => "keep",
            ResultArg::Revert => "revert",
            ResultArg::Open => "open",
            ResultArg::Done => "done",
        }
    }
}

#[derive(Args, Debug)]
pub struct DecideArgs {
    /// Task id
    pub id: String,
    /// The decision, one line
    #[arg(short = 'm', long, value_name = "TEXT")]
    pub message: String,
    /// Why it was chosen, one line
    #[arg(long, value_name = "TEXT")]
    pub why: String,
    /// Proof class and text; class is measured, inferred or guess
    #[arg(long, value_name = "CLASS: TEXT")]
    pub evidence: String,
    /// Phase of the work, free text
    #[arg(long, value_name = "TEXT")]
    pub phase: Option<String>,
    /// Outcome of the decision
    #[arg(long, value_enum, default_value_t = ResultArg::Open)]
    pub result: ResultArg,
}

#[derive(Args, Debug)]
pub struct DecisionsArgs {
    /// Only this task's decisions
    #[arg(long, value_name = "ID")]
    pub task: Option<String>,
    /// Keep only the last N decisions, after sorting
    #[arg(long, value_name = "N")]
    pub tail: Option<usize>,
    /// Print JSON instead of the text blocks
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct LogArgs {
    /// Limit the log to one task, following its renames
    pub id: Option<String>,
    /// How many commits to show
    #[arg(short = 'n', long, value_name = "N", default_value_t = 20)]
    pub number: usize,
}

#[derive(Args, Debug)]
pub struct RefreshArgs {
    /// Say nothing on stderr
    #[arg(long)]
    pub quiet: bool,
}

#[derive(Args, Debug)]
pub struct HooksArgs {
    #[command(subcommand)]
    pub action: HooksAction,
}

#[derive(Subcommand, Debug)]
pub enum HooksAction {
    /// Write the refresh hooks
    Install,
    /// Delete hooks that yman installed
    Remove,
    /// Report whether the hooks are in place
    Status,
}

#[derive(Args, Debug)]
#[command(args_conflicts_with_subcommands = true)]
pub struct StateArgs {
    /// Without a subcommand, print the project state summary
    #[command(subcommand)]
    pub action: Option<StateAction>,
}

#[derive(Subcommand, Debug)]
pub enum StateAction {
    /// Replace the project state summary
    Set(StateSetArgs),
}

#[derive(Args, Debug)]
#[command(group(ArgGroup::new("text").required(true).multiple(false)))]
pub struct StateSetArgs {
    /// The new summary
    #[arg(short = 'm', long, value_name = "TEXT", group = "text")]
    pub message: Option<String>,
    /// Read the new summary from a file, or `-` for stdin
    #[arg(long, value_name = "PATH", value_hint = ValueHint::FilePath, group = "text")]
    pub body_file: Option<String>,
}

#[derive(Args, Debug)]
// `--json` only shapes the listing; after `rename` or `rm` it would be
// silently ignored, so it is refused there.
#[command(args_conflicts_with_subcommands = true)]
pub struct TagsArgs {
    /// Without a subcommand, list the tags in use
    #[command(subcommand)]
    pub action: Option<TagsAction>,
    /// Print JSON instead of the table
    #[arg(long)]
    pub json: bool,
}

#[derive(Subcommand, Debug)]
pub enum TagsAction {
    /// Rename a tag on every task carrying it
    Rename(TagRenameArgs),
    /// Remove a tag from every task carrying it
    Rm(TagRmArgs),
}

#[derive(Args, Debug)]
pub struct TagRenameArgs {
    /// Tag to rename
    pub old: String,
    /// What to rename it to
    pub new: String,
}

#[derive(Args, Debug)]
pub struct TagRmArgs {
    /// Tag to remove
    pub tag: String,
    /// Do not ask for confirmation
    #[arg(short = 'f', long)]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct StatusArgs {
    /// Print JSON instead of the text report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct LoginArgs {
    /// Remove this server's token from the credentials file
    #[arg(long)]
    pub logout: bool,
}

#[derive(Args, Debug)]
#[command(args_conflicts_with_subcommands = true)]
pub struct InboxArgs {
    #[command(subcommand)]
    pub action: Option<InboxAction>,
    /// Include notifications already read
    #[arg(long)]
    pub all: bool,
    /// Show at most N notifications (1 to 200; the server's default is 50)
    #[arg(short = 'n', long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..=200))]
    pub number: Option<u32>,
    /// Print the server's answer as JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Subcommand, Debug)]
pub enum InboxAction {
    /// Mark notifications read
    Read(InboxReadArgs),
}

#[derive(Args, Debug)]
#[command(group(ArgGroup::new("which").required(true).multiple(false).args(["ids", "all"])))]
pub struct InboxReadArgs {
    /// Notification ids
    pub ids: Vec<String>,
    /// Mark every unread notification read
    #[arg(long)]
    pub all: bool,
}

#[derive(Args, Debug)]
pub struct SyncArgs {
    /// Finish a sync whose merge had conflicts
    #[arg(long = "continue", conflicts_with = "abort")]
    pub cont: bool,
    /// Throw away a conflicted merge
    #[arg(long)]
    pub abort: bool,
    /// Merge the remote state but do not push
    #[arg(long = "no-push", conflicts_with = "abort")]
    pub no_push: bool,
}

#[derive(Args, Debug)]
pub struct GitArgs {
    /// Arguments passed straight to git, run inside .yman
    #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
    pub args: Vec<String>,
}

#[derive(Args, Debug)]
pub struct CompletionsArgs {
    /// Shell to generate the script for
    #[arg(value_enum)]
    pub shell: clap_complete::Shell,
}

#[derive(Args, Debug)]
pub struct ManArgs {
    /// Write yman.1 and one page per subcommand into DIR instead of printing yman.1
    #[arg(long, value_name = "DIR")]
    pub dir: Option<std::path::PathBuf>,
}

#[derive(Args, Debug)]
pub struct MergeDriverArgs {
    /// %O: the common ancestor's version
    pub base: String,
    /// %A: our version, and the file git reads the result back out of
    pub ours: String,
    /// %B: the other side's version
    pub theirs: String,
}

impl Cmd {
    /// Commands that mutate the task history: preflight refuses them while a
    /// sync merge is unresolved, and they are the ones that autosync after
    /// they succeed or fail after committing.
    ///
    /// The match is exhaustive on purpose: a new command does not compile
    /// until someone decides which side of the line it is on.
    pub fn is_mutating(&self) -> bool {
        match self {
            // `tags` is two commands sharing a name: the bare form is a
            // listing, and stays readable during an unresolved merge like
            // `ls`, while its subcommands rewrite every task carrying a tag.
            Cmd::Tags(a) => a.action.is_some(),
            Cmd::State(a) => a.action.is_some(),
            Cmd::Add(_)
            | Cmd::Edit(_)
            | Cmd::Set(_)
            | Cmd::Claim(_)
            | Cmd::Start(_)
            | Cmd::Done(_)
            | Cmd::Move(_)
            | Cmd::Cancel(_)
            | Cmd::Reopen(_)
            | Cmd::Prio(_)
            | Cmd::Rm(_)
            | Cmd::Attach(_)
            | Cmd::Detach(_)
            | Cmd::Comment(_)
            | Cmd::Decide(_) => true,
            // Readers; `sync` handles `MERGE_HEAD` itself; `init`, `hooks`
            // and `git` sit outside preflight; documentation and
            // `merge-driver` are answered before discovery.
            Cmd::Init(_)
            | Cmd::Retire(_)
            | Cmd::Ls(_)
            | Cmd::Show(_)
            | Cmd::Plan(_)
            | Cmd::Path(_)
            | Cmd::Cat(_)
            | Cmd::Log(_)
            | Cmd::Decisions(_)
            | Cmd::Status(_)
            | Cmd::Login(_)
            | Cmd::Inbox(_)
            | Cmd::Refresh(_)
            | Cmd::Hooks(_)
            | Cmd::Sync(_)
            | Cmd::Git(_)
            | Cmd::Guide
            | Cmd::Completions(_)
            | Cmd::Man(_)
            | Cmd::MergeDriver(_) => false,
        }
    }

    /// Commands that take the per-clone lock in `main`: the writers, plus
    /// `sync`, which merges and commits. Readers and `refresh` do not take the
    /// waiting lock; `refresh::fast_forward` tries it without waiting.
    pub fn takes_lock(&self) -> bool {
        self.is_mutating() || matches!(self, Cmd::Sync(_))
    }

    /// Writers that wait for a person or a pipe; `main` lets them read before
    /// it takes the lock. Any `--body-file` or `--sections` path counts, since
    /// it can name a pipe. `edit` is not here: it edits `t.md` in place, so it
    /// holds the lock while its editor is open.
    pub fn reads_input(&self) -> bool {
        match self {
            Cmd::Comment(a) => a.message.is_none(),
            Cmd::Add(a) => a.edit || a.body_file.is_some() || a.sections.is_some(),
            Cmd::Set(a) => a.body_file.is_some(),
            Cmd::State(a) => {
                matches!(&a.action, Some(StateAction::Set(s)) if s.body_file.is_some())
            }
            Cmd::Rm(a) => !a.force,
            Cmd::Tags(a) => matches!(&a.action, Some(TagsAction::Rm(r)) if !r.force),
            _ => false,
        }
    }

    /// Commands that run their own refresh logic, or must not trigger one.
    pub fn skips_lazy_refresh(&self) -> bool {
        matches!(
            self,
            Cmd::Init(_)
                | Cmd::Sync(_)
                | Cmd::Refresh(_)
                | Cmd::Status(_)
                | Cmd::Hooks(_)
                | Cmd::Git(_)
                | Cmd::Guide
                | Cmd::Completions(_)
                | Cmd::Man(_)
                | Cmd::MergeDriver(_)
        )
    }

    /// What to do while a sync merge is pending and `config.toml` does not
    /// load. `sync` exists to finish or abandon that merge, so it runs
    /// without a config. The read-only commands, which are what an agent
    /// reaches for to see what happened, use the config committed at `HEAD`:
    /// `status`, `ls`, `show`, `plan`, `log`, `decisions`, `path`, `cat`, and `state` and
    /// `tags` without an action. `refresh` writes, so it fails like the rest.
    pub fn merge_config(&self) -> MergeConfig {
        match self {
            Cmd::Sync(_) => MergeConfig::Skip,
            Cmd::Status(_)
            | Cmd::Ls(_)
            | Cmd::Show(_)
            | Cmd::Plan(_)
            | Cmd::Log(_)
            | Cmd::Decisions(_)
            | Cmd::Path(_)
            | Cmd::Cat(_) => MergeConfig::Committed,
            Cmd::State(a) if a.action.is_none() => MergeConfig::Committed,
            Cmd::Tags(a) if a.action.is_none() => MergeConfig::Committed,
            _ => MergeConfig::Strict,
        }
    }

    /// Commands that do not need `.yman` to exist yet. `guide`,
    /// `completions`, `man` and `merge-driver` are listed for completeness;
    /// `main` answers them before looking for a repository at all.
    pub fn skips_preflight(&self) -> bool {
        matches!(
            self,
            Cmd::Init(_)
                | Cmd::Hooks(_)
                | Cmd::Git(_)
                | Cmd::Guide
                | Cmd::Completions(_)
                | Cmd::Man(_)
                | Cmd::MergeDriver(_)
        )
    }
}
