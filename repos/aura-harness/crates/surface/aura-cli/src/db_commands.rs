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
                (docker compose -f repos/aura-db/dev-postgres/compose.yaml up -d)";

/// What `aura db check` warns of a role that skips row-level security.
pub(crate) const BYPASSES_RLS: &str = "Warning: this role is a superuser or has BYPASSRLS, so \
     row-level security doesn't apply to it; tenancy rests on aura's own scoping. \
     Connect as an ordinary role (docs/postgres-migration.md, section 2.5).";

/// Run `aura db`.
///
/// # Errors
/// No database is set, it can't be reached, or the check fails.
pub async fn cmd_db(command: DbCommand) -> anyhow::Result<()> {
    match command.action {
        DbSubcommand::Check => check().await,
        DbSubcommand::Migrate => migrate().await,
    }
}

/// The database's config, or why there is none.
fn config() -> anyhow::Result<aura_db::DbConfig> {
    match aura_db::DbConfig::from_env()? {
        Some(config) => Ok(config),
        None => anyhow::bail!("{NOT_CONFIGURED}"),
    }
}

async fn migrate() -> anyhow::Result<()> {
    let config = config()?;
    println!("Database: {}", config.url.redacted());
    let pool = aura_db::connect(&config).await?;
    let version = aura_db::migrate(&pool).await;
    pool.close().await;
    println!("Schema at migration {}", version?);
    Ok(())
}

async fn check() -> anyhow::Result<()> {
    let config = config()?;
    println!("Database: {}", config.url.redacted());
    let pool = aura_db::connect(&config).await?;
    let info = aura_db::check(&pool, &config).await;
    pool.close().await;
    let info = info?;
    println!("Connected in {} ms", info.round_trip.as_millis());
    println!("{}", info.version);
    if info.bypasses_rls {
        println!("{BYPASSES_RLS}");
    }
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
