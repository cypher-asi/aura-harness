//! `aura db`: the canonical Postgres database.

use clap::{Args, Subcommand};
use std::path::PathBuf;

/// `aura db` parent command.
#[derive(Args, Debug)]
pub struct DbCommand {
    /// Database subcommand to run.
    #[command(subcommand)]
    pub action: DbSubcommand,
}

/// Subcommands under `aura db`.
#[derive(Subcommand, Debug)]
pub enum DbSubcommand {
    /// Connect to `DATABASE_URL` and print the server's version.
    Check,
    /// Apply the schema's migrations to `DATABASE_URL` that it doesn't have
    /// yet. On PlanetScale, run it on the `dev` branch first.
    Migrate,
    /// Compare the copy of every agent's record in Postgres with the
    /// local store, and report each mismatch. Writes nothing, and may
    /// run while the app does. Exits non-zero on any mismatch.
    Verify {
        /// The data directory whose store to check; default
        /// `AURA_DATA_DIR`, else `./aura_data`.
        #[arg(long)]
        dir: Option<PathBuf>,
    },
}
