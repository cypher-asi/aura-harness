//! Thin `aura` binary entrypoint.
//!
//! The desktop window has to own the main thread, so it opens here,
//! before any async runtime starts, in a child of this process that
//! `aura_desktop::supervise` starts again after a crash; everything else runs
//! `aura_cli::run_cli` on a Tokio runtime, whose threads run below the
//! terminal UI's when there is one.

use clap::Parser;
use std::process::ExitCode;

mod allocator;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> anyhow::Result<ExitCode> {
    allocator::tune();
    let _ = aura_config::env_file::load();
    let cli = aura_cli::cli::Cli::parse();

    #[cfg(feature = "desktop")]
    if let Some(desktop) = aura_cli::desktop_launch(&cli) {
        if desktop.standalone || (desktop.demo && !desktop.mobile_preview) {
            if let Some(exit) = aura_desktop::supervise::parent() {
                return Ok(exit);
            }
        }
        let options = aura_desktop::DesktopOptions {
            approval: cli.approval.map(Into::into),
            ..desktop_options(desktop)
        };
        aura_desktop::run(options, cli.mode.map(Into::into))?;
        return Ok(ExitCode::SUCCESS);
    }

    let runtime = aura_cli::runtime_builder(&cli).build()?;
    let exit = runtime.block_on(aura_cli::run_cli(cli));
    aura_cli::stop_runtime(runtime);
    exit
}

#[cfg(feature = "desktop")]
fn desktop_options(args: aura_cli::cli::DesktopArgs) -> aura_desktop::DesktopOptions {
    aura_desktop::DesktopOptions {
        local: args.local,
        standalone: args.standalone,
        mobile_preview: args.mobile_preview,
        workspace: args.workspace,
        dir: args.dir,
        provider: args.provider,
        theme: args.theme,
        verbose: args.verbose,
        allow_unrestricted_full_access: args.allow_unrestricted_full_access,
        demo: args.demo,
        approval: None,
    }
}
