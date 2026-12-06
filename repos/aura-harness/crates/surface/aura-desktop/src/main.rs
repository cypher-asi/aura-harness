//! `aura-desktop` binary: the desktop window without the rest of the
//! `aura` CLI.

use aura_core_modes::{AgentMode, ApprovalLevel};
use aura_desktop::DesktopOptions;
use clap::{Parser, ValueEnum};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "aura-desktop", about = "AURA in a native desktop window")]
struct Args {
    /// Select local execution for the shared coordinator on this workstation.
    #[arg(long, conflicts_with = "mobile_preview")]
    local: bool,
    /// Open the standalone workstation UI with its local data directory.
    #[arg(long, conflicts_with_all = ["local", "mobile_preview"])]
    standalone: bool,
    /// Open the shared mobile layout on this desktop.
    #[arg(long)]
    mobile_preview: bool,

    /// Session mode; overrides `AURA_DEFAULT_MODE`
    #[arg(long, value_enum)]
    mode: Option<Mode>,

    /// What tool calls ask first (yolo, ask, strict); overrides
    /// `AURA_TUI_APPROVAL`
    #[arg(long, value_parser = parse_approval)]
    approval: Option<ApprovalLevel>,

    /// Folder the agent works in (default: the current directory)
    #[arg(short, long)]
    workspace: Option<PathBuf>,

    /// Data directory for agents and records (default: `AURA_DATA_DIR` or `./aura_data`)
    #[arg(short, long)]
    dir: Option<PathBuf>,

    /// Model provider: `anthropic` (local Ollama models + aura-router) or `mock`
    #[arg(long, default_value = "anthropic")]
    provider: String,

    /// Theme for this run: `day` or `night`, or a palette (`matrix`,
    /// `synthwave`, `minimal`). Default: the one chosen with `/theme`.
    #[arg(long)]
    theme: Option<String>,

    /// Log debug output to stderr
    #[arg(short, long)]
    verbose: bool,

    /// Permit FullAccess sessions to bypass command allowlists
    #[arg(long)]
    allow_unrestricted_full_access: bool,

    /// Run against a scripted session instead of a real agent
    #[arg(long)]
    demo: bool,
}

#[derive(Clone, Copy, ValueEnum)]
#[clap(rename_all = "lower")]
enum Mode {
    Agent,
    Plan,
    Ask,
    Debug,
}

impl From<Mode> for AgentMode {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Agent => Self::Agent,
            Mode::Plan => Self::Plan,
            Mode::Ask => Self::Ask,
            Mode::Debug => Self::Debug,
        }
    }
}

fn parse_approval(raw: &str) -> Result<ApprovalLevel, String> {
    ApprovalLevel::parse(raw).ok_or_else(|| format!("expected one of yolo|ask|strict, not `{raw}`"))
}

fn main() -> anyhow::Result<()> {
    let _ = aura_config::env_file::load();
    let args = Args::parse();
    let options = DesktopOptions {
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
        approval: args.approval,
    };
    aura_desktop::run(options, args.mode.map(Into::into))
}
