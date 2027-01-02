mod autosync;
mod cli;
mod closed;
mod cloud;
mod commands;
mod config;
mod decisions;
mod discussion;
mod errors;
mod git;
mod hooks;
mod ids;
mod json;
mod lock;
mod merge;
mod plan;
mod refresh;
mod refs;
mod repo;
mod sections;
mod signal;
mod tags;
mod task;
mod transport;
mod yml;

use clap::Parser;
use cli::{Cli, Cmd, InitArgs, RefreshArgs, RetireArgs};
use commands::input::{self, Input};
use lock::TryLock;
use repo::{Context, LOCAL};

fn main() {
    signal::restore_sigpipe();
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => {}
        Err(err) => {
            eprintln!("error: {err:#}");
            if let Some(note) = cloud::missing_var_note(&err) {
                eprintln!("{note}");
            }
            std::process::exit(errors::exit_code_for(&err));
        }
    }
}

fn run(mut cli: Cli) -> anyhow::Result<()> {
    // Documentation, not commands on a repository: they must work from a
    // fresh shell in any directory, so they are answered before discovery.
    match cli.cmd {
        Cmd::Guide => return commands::guide::run(),
        Cmd::Completions(a) => return commands::completions::run(a),
        Cmd::Man(a) => return commands::completions::run_man(a),
        _ => {}
    }

    // Git calls this one with three temp files, from inside a merge it is
    // itself driving: there is no repository state to discover, and preflight
    // would refuse on the `MERGE_HEAD` that is always present here.
    if let Cmd::MergeDriver(a) = cli.cmd {
        return match commands::merge_driver::run(a)? {
            true => Ok(()),
            // A conflict the driver could not settle. Git wants a non-zero
            // exit and has already been handed the marked-up file.
            false => std::process::exit(1),
        };
    }

    // `init --cloud` names its own target (cloud §6.5): no detection, no git
    // process, and the file is written only after the local checks and the
    // server reads pass.
    if let Cmd::Init(InitArgs {
        cloud: Some(url),
        project: Some(project),
        // clap refuses these next to `--cloud`.
        id_scheme: _,
        author: _,
        remote: _,
        offline: _,
        hooks: _,
        refresh: _,
        autosync: _,
    }) = &cli.cmd
    {
        return cloud::init_cloud(url, project);
    }

    // `retire` takes its target from the flags or `.yman.toml` alone: the
    // clone it runs in usually still keeps its tasks in git.
    if let Cmd::Retire(RetireArgs { cloud, project }) = &cli.cmd {
        return cloud::retire(cloud.as_deref(), project.as_deref());
    }

    // The hooks run `refresh --quiet` in every checkout, including repos with
    // no tracker (a global `core.hooksPath`), and `--quiet` promises silence.
    let quiet_refresh = matches!(&cli.cmd, Cmd::Refresh(RefreshArgs { quiet: true }));

    // The backend is chosen before any repository discovery (cloud §2.2), and
    // detection reads `.yman.toml` and the git metadata itself: no git process
    // starts before this fork.
    let found = if quiet_refresh {
        cloud::detect_quietly()
    } else {
        cloud::detect()
    };
    match found {
        Ok(Some(target)) => return cloud::dispatch(&target, cli.cmd),
        Ok(None) => {}
        Err(_) if quiet_refresh => return Ok(()),
        Err(err) => return Err(err),
    }

    // Git mode has no token file and no server: `login` and `inbox` are
    // cloud-mode commands. Refuse them before discovery, so the lines show
    // outside a repository too.
    match &cli.cmd {
        Cmd::Login(_) => anyhow::bail!("yman login needs cloud mode; git mode uses no token"),
        Cmd::Inbox(_) => {
            anyhow::bail!("yman inbox needs cloud mode; notifications live on the server")
        }
        _ => {}
    }

    let mut ctx = match repo::discover() {
        Ok(ctx) => ctx,
        Err(_) if quiet_refresh => return Ok(()),
        Err(e) => return Err(e),
    };
    if quiet_refresh && ctx.ydir_state() != repo::YdirState::Worktree {
        return Ok(());
    }

    // A command that waits for a person or a pipe reads before it takes the
    // lock; `serve` then starts over under it.
    let reads = cli.cmd.reads_input();
    let mut input = if reads {
        read_input(&mut ctx, &mut cli.cmd)?
    } else {
        Input::default()
    };
    // What the editor wrote is the person's: any later failure keeps it.
    let file = input.file.take();
    match (serve(&mut ctx, cli.cmd, input, reads, quiet_refresh), file) {
        (Err(e), Some(file)) => Err(file.kept(e)),
        (result, _) => result,
    }
}

/// Check the command, then read its input with the lock released.
fn read_input(ctx: &mut Context, cmd: &mut Cmd) -> anyhow::Result<Input> {
    // The look takes the lock only when it is free: its lazy refresh needs it.
    let busy = match lock::try_acquire(ctx)? {
        TryLock::Taken(guard) => {
            ctx.lock = Some(guard);
            false
        }
        TryLock::Busy => true,
        TryLock::Unavailable => false,
    };
    let mut found = look(ctx, cmd, false);
    // Another writer may be moving the task's folder at this very moment, so a
    // refusal counts only once it is confirmed under the lock.
    if found.is_err() && busy {
        ctx.lock = lock::acquire(ctx)?;
        found = look(ctx, cmd, true);
    }
    ctx.lock = None; // before anything is read
    if let Some(cfg) = &ctx.config {
        cfg.warn_unknown();
    }
    let mut input = found?;
    input::read(cmd, &mut input)?;
    Ok(input)
}

fn look(ctx: &mut Context, cmd: &Cmd, again: bool) -> anyhow::Result<Input> {
    prepare(ctx, cmd, again)?;
    input::check(ctx, cmd)
}

/// Preflight and lazy refresh. `again` is the second pass of one command,
/// which repeats no warning.
fn prepare(ctx: &mut Context, cmd: &Cmd, again: bool) -> anyhow::Result<()> {
    if !cmd.skips_preflight() {
        ctx.preflight(cmd.is_mutating(), cmd.merge_config())?;
    }

    if !cmd.skips_lazy_refresh() {
        // A failing refresh must never take the actual command down with it.
        match refresh::lazy(ctx, again) {
            // History moved: its config.toml may have too.
            Ok(r) if r.applied > 0 => ctx.reload_config()?,
            Ok(_) => {}
            Err(err) if !again => eprintln!("warning: refresh failed: {err:#}"),
            Err(_) => {}
        }
    }
    Ok(())
}

/// Lock, preflight, refresh, body and autosync: the one path of every command.
/// `ctx.lock` is `None` on entry, or taking the lock would wait for itself.
fn serve(
    ctx: &mut Context,
    cmd: Cmd,
    input: Input,
    reads: bool,
    quiet_refresh: bool,
) -> anyhow::Result<()> {
    // Before preflight, so the MERGE_HEAD check and the config load see a
    // state no other yman is changing. Held until `ctx` is dropped, which
    // covers autosync.
    if cmd.takes_lock() {
        ctx.lock = lock::acquire(ctx)?;
    }
    prepare(ctx, &cmd, reads)?;
    if !quiet_refresh
        && !reads
        && let Some(cfg) = &ctx.config
    {
        cfg.warn_unknown();
    }

    let mutating = cmd.is_mutating();
    let start = if mutating {
        ctx.resolve_ref(LOCAL).ok().flatten()
    } else {
        None
    };
    let result = commands::dispatch(ctx, cmd, input);

    // A command that failed after committing has still committed; publishing
    // it is the same bonus, and the failure keeps its exit code. The second
    // lookup must never replace the command's error, so it takes no `?`.
    if mutating && (result.is_ok() || ctx.resolve_ref(LOCAL).ok().flatten() != start) {
        // The change is already committed; publishing it is a bonus, so a
        // failure here is a warning, never the command's exit code.
        if let Err(err) = autosync::after_mutation(ctx) {
            eprintln!("warning: autosync failed: {err:#}; run: yman sync");
        }
    }
    result
}
