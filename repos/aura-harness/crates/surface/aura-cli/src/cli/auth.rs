//! `aura login`, `aura logout` and `aura auth` arguments.

use clap::{Args, Subcommand};

/// Arguments for `aura login`.
#[derive(Args, Debug)]
pub struct LoginArgs {
    /// `zid` (default) to sign in with zID (email and password through
    /// zauth), the sign-in every Aura service takes, `claude` /
    /// `chatgpt` to use your own plan directly (again with another
    /// account to add it: calls go to the account with the most usage
    /// left), or `openrouter` for models billed to your OpenRouter
    /// credits.
    #[arg(default_value = "zid")]
    pub provider: String,
    /// Headless sign-in instead of a local browser redirect. Claude and
    /// OpenRouter show a code to paste (OpenRouter also accepts an
    /// `sk-or-` API key). ChatGPT shows a device code and waits for it
    /// to be approved.
    #[arg(long)]
    pub paste: bool,
}

/// Arguments for `aura logout`.
#[derive(Args, Debug)]
pub struct LogoutArgs {
    /// `zid` (default) to sign out, or `claude` / `chatgpt` /
    /// `openrouter` to unlink.
    #[arg(default_value = "zid", conflicts_with = "all")]
    pub provider: String,
    /// The account to unlink when the plan has several: its email, or
    /// its number in `aura whoami`.
    #[arg(conflicts_with = "all")]
    pub account: Option<String>,
    /// Unlink every plan and sign out of zID.
    #[arg(long)]
    pub all: bool,
}

/// `aura auth` parent command.
#[derive(Args, Debug)]
pub struct AuthCommand {
    #[command(subcommand)]
    pub action: AuthSubcommand,
}

/// Subcommands under `aura auth`.
#[derive(Subcommand, Debug)]
pub enum AuthSubcommand {
    /// Attach plans linked while signed out to the signed-in zID account.
    Move {
        /// Move to the signed-in zID account (required).
        #[arg(long, required = true)]
        to_zid: bool,
    },
}
