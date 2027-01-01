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
use repo::LOCAL;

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

fn run(cli: Cli) -> anyhow::Result<()> {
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

    // Before preflight, so the MERGE_HEAD check and the config load see a
    // state no other yman is changing. Held until `run` returns, which
    // covers autosync.
    if cli.cmd.takes_lock() {
        ctx.lock = lock::acquire(&ctx)?;
    }

    if !cli.cmd.skips_preflight() {
        ctx.preflight(cli.cmd.is_mutating(), cli.cmd.merge_config())?;
    }

    if !cli.cmd.skips_lazy_refresh() {
        // A failing refresh must never take the actual command down with it.
        match refresh::lazy(&ctx, true) {
            // History moved: its config.toml may have too.
            Ok(r) if r.applied > 0 => ctx.reload_config()?,
            Ok(_) => {}
            Err(err) => eprintln!("warning: refresh failed: {err:#}"),
        }
    }
    if !quiet_refresh && let Some(cfg) = &ctx.config {
        cfg.warn_unknown();
    }

    let mutating = cli.cmd.is_mutating();
    let start = if mutating {
        ctx.resolve_ref(LOCAL).ok().flatten()
    } else {
        None
    };
    let result = commands::dispatch(&mut ctx, cli.cmd);

    // A command that failed after committing has still committed; publishing
    // it is the same bonus, and the failure keeps its exit code. The second
    // lookup must never replace the command's error, so it takes no `?`.
    if mutating && (result.is_ok() || ctx.resolve_ref(LOCAL).ok().flatten() != start) {
        // The change is already committed; publishing it is a bonus, so a
        // failure here is a warning, never the command's exit code.
        if let Err(err) = autosync::after_mutation(&ctx) {
            eprintln!("warning: autosync failed: {err:#}; run: yman sync");
        }
    }
    result
}
