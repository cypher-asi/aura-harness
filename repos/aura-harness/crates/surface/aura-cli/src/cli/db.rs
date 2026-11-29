//! `aura db`: the canonical Postgres database.

use clap::{Args, Subcommand};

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
}
