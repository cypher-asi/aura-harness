//! `aura-desktop`: the AURA terminal UI in a native, GPU-drawn window.
//!
//! Layer: surface
//!
//! The agent session runs in this process on the same event loop as the
//! terminal UI (`aura_app::session`), and the UI itself is the
//! terminal one (`aura_ui_terminal::App`), drawn on a cell grid with Geist
//! Mono instead of through a terminal emulator.
//!
//! The window is winit's and has no toolkit in it. Each frame the tabs
//! of terminal UI become one list of quads (`paint`), which the GPU
//! draws in one call (`gpu`), or the CPU where there is none (`raster`).
//! `shell` holds what the window shows and decides when a frame is due.

mod canvas;
mod chat;
mod chrome;
mod context;
mod demo;
mod geom;
#[cfg(test)]
mod golden;
mod gpu;
mod grid;
mod paint;
mod raster;
mod router;
mod scene;
mod shapes;
mod shell;
pub mod supervise;
mod tab;
mod tab_bar;
mod text;
mod theme;
mod viewer;
pub mod zui_paint;

use anyhow::Context;
use aura_app::session::SessionOptions;
use aura_core_modes::{AgentMode, ApprovalLevel};
use aura_ui_terminal::PowerExit;
use std::path::PathBuf;
use std::time::Instant;
use tracing_subscriber::EnvFilter;

/// Settings for the desktop window and the session behind it.
#[derive(Debug, Clone)]
pub struct DesktopOptions {
    /// Folder the agent works in (default: the current directory)
    pub workspace: Option<PathBuf>,
    /// Data directory for agents and records (default: `AURA_DATA_DIR` or
    /// `./aura_data`)
    pub dir: Option<PathBuf>,
    /// Model provider: `anthropic` (local Ollama models + aura-gateway) or
    /// `mock`
    pub provider: String,
    /// Theme for this run: `day` or `night`, or a palette (`matrix`,
    /// `synthwave`, `minimal`); `None` shows the one chosen with `/theme`
    pub theme: Option<String>,
    /// Log debug output to stderr
    pub verbose: bool,
    /// Permit FullAccess sessions to bypass command allowlists
    pub allow_unrestricted_full_access: bool,
    /// Run against a scripted session instead of a real agent
    pub demo: bool,
    /// Approval level agents start at; `None` reads `AURA_TUI_APPROVAL`,
    /// else `yolo`
    pub approval: Option<ApprovalLevel>,
    /// Drive the hub at this URL (`ws://host:port`, `wss://host`) instead
    /// of running one here (`docs/aura-in-the-cloud.md` P5)
    pub hub: Option<String>,
}

impl Default for DesktopOptions {
    fn default() -> Self {
        Self {
            workspace: None,
            dir: None,
            provider: "anthropic".to_string(),
            theme: None,
            verbose: false,
            allow_unrestricted_full_access: false,
            demo: false,
            approval: None,
            hub: None,
        }
    }
}

/// The session the window drives: the hub at `hub` when given, else one
/// started here.
async fn open_session(
    options: &SessionOptions,
    hub: Option<&str>,
    mode: Option<AgentMode>,
) -> anyhow::Result<aura_app::session::UiSession> {
    match hub {
        Some(url) => {
            let data_dir = aura_app::session::data_dir(options);
            aura_app::hub_client::attach_signed_in(url, data_dir).await
        }
        None => aura_app::session::start(options, mode).await,
    }
}

/// Point `options` at the chat the window was last in, read from its
/// saved selection before the session starts, so that chat comes first
/// and once. Returns the selection file.
fn open_on_last(options: &mut SessionOptions) -> std::path::PathBuf {
    let file = aura_ui_terminal::LastSelection::file_in(&aura_app::session::data_dir(options));
    let saved = aura_ui_terminal::LastSelection::load(&file);
    options.open_on = aura_app::session::OpenOn::from_last(
        saved.channels_in_front,
        saved.channel.as_deref(),
        saved.latest_agent(),
    );
    file
}

/// Open the desktop window with `args`, starting the agent session in
/// `mode` (or `AURA_DEFAULT_MODE`), and return once the window closes
/// and the session has shut down. Must run on the main thread.
///
/// The power menu ends it its own ways: Restart starts the app again in
/// place of this process once the session has shut down, and Force quit
/// exits the process as soon as the window closes (`docs/power-menu.md`).
///
/// # Errors
///
/// Fails when the workspace can't be opened, the session doesn't start,
/// the window can't be created, or a restart can't start the app.
pub fn run(args: DesktopOptions, mode: Option<AgentMode>) -> anyhow::Result<()> {
    // Before the window moves into its workspace: a restart starts where
    // this app started.
    let relaunch = aura_app::power::Relaunch::capture();
    if run_window(args, mode)? != Some(PowerExit::Relaunch) {
        return Ok(());
    }
    let relaunch = relaunch.context("reading how the app was started")?;
    tracing::info!(exe = %relaunch.exe.display(), "Restarting");
    relaunch.exec().context("starting the app again")
}

/// The runtime the agents run on, below the window in priority; the
/// window takes commands and starts editors from threads of its own.
fn agent_runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    let budget = aura_app::threads::Budget::of_machine();
    let runtime = budget
        .runtime()
        .on_thread_start(aura_app::priority::agent_thread_start())
        .build()
        .context("starting the async runtime")?;
    budget.start_compute_pool(aura_app::priority::agent_nice());
    Ok(runtime)
}

/// [`run`]'s window and session, until both have ended; how a power
/// menu said the app ends, when one did.
fn run_window(args: DesktopOptions, mode: Option<AgentMode>) -> anyhow::Result<Option<PowerExit>> {
    // First: a supervisor watching a restart done in place (`exec`) must
    // see this start, not a restart that hangs.
    aura_app::app_log::watchdog::starting();
    let launched = Instant::now();
    init_tracing(args.verbose);
    // Before any agent, queue or cloud build starts: the builds this app
    // runs take a slot each (`AURA_BUILD_SLOTS`, two at a time).
    aura_app::build_slots::enable_from_env();
    if let Some(workspace) = &args.workspace {
        std::env::set_current_dir(workspace)
            .with_context(|| format!("opening workspace {}", workspace.display()))?;
    }

    let runtime = agent_runtime()?;
    let mut limit = None;
    let result = run_on(&runtime, args, mode, launched, &mut limit);
    let mut steps = aura_app::shutdown::Steps::start("runtime");
    aura_app::threads::stop_runtime(runtime);
    steps.mark("runtime teardown");
    steps.report();
    drop(limit);
    result
}

/// [`run_window`] on `runtime`, which it stops once this returns, however
/// this ends. Once the window closed, `limit` holds the time limit on
/// the rest of the quit ([`aura_app::shutdown::QUIT_LIMIT`]), for the
/// caller to keep through the runtime's teardown.
fn run_on(
    runtime: &tokio::runtime::Runtime,
    args: DesktopOptions,
    mode: Option<AgentMode>,
    launched: Instant,
    limit: &mut Option<aura_app::shutdown::QuitLimit>,
) -> anyhow::Result<Option<PowerExit>> {
    let _guard = runtime.enter();

    let tabs_file = (!args.demo).then(|| router::arrangement_file(args.dir.as_deref()));
    let mut selection_file = None;
    let mut appearance_file = None;
    let (handles, task) = if args.demo {
        (demo::start(runtime), None)
    } else {
        let mut options = SessionOptions {
            dir: args.dir,
            provider: args.provider,
            allow_unrestricted_full_access: args.allow_unrestricted_full_access,
            approval: args.approval,
            open_on: None,
            mode: aura_app::hub_mode::HubMode::Local,
        };
        let file = open_on_last(&mut options);
        let session = runtime.block_on(open_session(&options, args.hub.as_deref(), mode))?;
        selection_file = Some(file);
        appearance_file = Some(aura_app::session::appearance_file(&options));
        let handles = shell::Handles {
            events: session.events,
            commands: session.commands,
        };
        (handles, Some(session.task))
    };

    let options = shell::Options {
        theme: args.theme,
        appearance_file,
        verbose: args.verbose,
        tabs_file,
        selection_file,
    };
    let result = shell::run(handles, &options, launched);
    leave_on_force_quit(&result);
    // From here a freeze is a quit that hangs, not one to start again;
    // the supervisor ends it past its deadline and starts it again only
    // for a Restart.
    aura_app::app_log::watchdog::quitting(matches!(result, Ok(Some(PowerExit::Relaunch))));
    // One stuck piece can't keep the process, and the database's lock,
    // alive with no window.
    *limit = Some(aura_app::shutdown::QuitLimit::arm(
        aura_app::shutdown::QUIT_LIMIT,
    ));
    let mut steps = aura_app::shutdown::Steps::start("desktop");
    if let Some(task) = task {
        let finished = runtime.block_on(task.finish());
        steps.mark("session finish");
        steps.report();
        finished?;
    }
    result.context("desktop window failed")
}

/// Exit the process at once when the window closed for a force quit,
/// which stops nothing: no session shutdown, and no runtime teardown,
/// which would wait for the threads still working.
fn leave_on_force_quit(closed: &anyhow::Result<Option<PowerExit>>) {
    if matches!(closed, Ok(Some(PowerExit::Force))) {
        tracing::warn!("Force quit");
        std::process::exit(0);
    }
}

fn init_tracing(verbose: bool) {
    let default = if verbose {
        "aura=debug,aura_desktop=debug"
    } else {
        "aura=info,aura_desktop=info,wgpu=warn"
    };
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default));
    aura_app::app_log::start_desktop(filter);
}
