//! `aura changelog`: a project's changelog fragments
//! (`repos/<project>/changelog.d/`), put together.

use clap::Args;
use std::path::PathBuf;

/// `aura changelog`: show the `[Unreleased]` entries the fragments in
/// `changelog.d/` make, newest first; `--write` puts them into
/// CHANGELOG.md and deletes them, for a release; `--check` only checks
/// them.
#[derive(Args, Debug)]
pub struct ChangelogArgs {
    /// Write CHANGELOG.md and delete the fragments, instead of showing
    /// what would go in.
    #[arg(long, conflicts_with = "check")]
    pub write: bool,
    /// Only check: fail when a fragment is malformed or its entry is
    /// already under `[Unreleased]` in CHANGELOG.md. Changes nothing.
    /// Without `--project`, checks every project that keeps fragments.
    #[arg(long)]
    pub check: bool,
    /// The project whose changelog to work on, under `repos/`: `harness`
    /// (`repos/aura-harness`, the default) or `gateway`
    /// (`repos/aura-gateway`).
    /// `aura-db`, `zui`, `z-billing` and `aura-api` work the same way for
    /// `repos/aura-db`, `repos/zui`, `repos/z-billing` and `repos/aura-api`.
    #[arg(long, value_name = "PROJECT", value_parser = ["harness", "gateway", "aura-db", "zui", "z-billing", "aura-api"])]
    pub project: Option<String>,
    /// Folder in the repo (default: this one).
    #[arg(long, value_name = "DIR")]
    pub repo: Option<PathBuf>,
}
