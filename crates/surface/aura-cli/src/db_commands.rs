//! `aura db check`: connect to `DATABASE_URL`, run `SELECT version()`,
//! and print it. Only the redacted target is printed, never the user or
//! password.

use crate::cli::{DbCommand, DbSubcommand};

/// What `aura db check` says when no database is set.
pub(crate) const NOT_CONFIGURED: &str = "No database is set: DATABASE_URL is empty.

Put it in ~/.aura/.env (chmod 600), or in this repo's .env for development;
both are gitignored. For example:

  PlanetScale:  DATABASE_URL=postgresql://<user>:<password>@<host>.<region>.psdb.cloud:5432/<database>?sslmode=verify-full
  Local:        DATABASE_URL=postgres://aura:aura@127.0.0.1:5432/aura
                (docker compose -f scripts/dev-postgres/compose.yaml up -d)";

/// Run `aura db`.
///
/// # Errors
/// No database is set, it can't be reached, or the check fails.
pub async fn cmd_db(command: DbCommand) -> anyhow::Result<()> {
    match command.action {
        DbSubcommand::Check => check().await,
    }
}

async fn check() -> anyhow::Result<()> {
    let Some(config) = aura_db::DbConfig::from_env()? else {
        anyhow::bail!("{NOT_CONFIGURED}");
    };
    println!("Database: {}", config.url.redacted());
    let pool = aura_db::connect(&config).await?;
    let info = aura_db::check(&pool, &config).await;
    pool.close().await;
    let info = info?;
    println!("Connected in {} ms", info.round_trip.as_millis());
    println!("{}", info.version);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unset_message_says_where_the_url_goes_and_both_forms() {
        for needle in [
            "~/.aura/.env",
            ".env",
            "psdb.cloud",
            "127.0.0.1:5432",
            "dev-postgres",
        ] {
            assert!(NOT_CONFIGURED.contains(needle), "{needle}");
        }
    }
}
