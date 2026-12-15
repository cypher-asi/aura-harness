//! The database aura-db's migrations run on: a direct connection, never
//! Neon's pooler.
//!
//! sqlx's migrator holds a session advisory lock while it runs, so two
//! instances never apply the same migration at once. Behind a
//! transaction-mode PgBouncer (Neon's `-pooler` host) each statement may
//! land on another server connection, so the lock could be taken on one
//! and never released. Migrations therefore go to the direct host.

use super::env::Env;
use super::ConfigError;
use aura_db::{DatabaseUrl, DbConfig, DATABASE_URL_ENV};

/// The variable Neon's integration sets to the direct (unpooled)
/// connection string.
pub const DATABASE_URL_UNPOOLED_ENV: &str = "DATABASE_URL_UNPOOLED";

/// The suffix of a Neon pooled endpoint's first host label
/// (`ep-name-123-pooler.region.aws.neon.tech`).
const POOLER_SUFFIX: &str = "-pooler";

/// Where migrations run: `DATABASE_URL_UNPOOLED` when set, else
/// `DATABASE_URL` with Neon's `-pooler` taken out of its host, else
/// `pooled`'s own database. One connection, with `pooled`'s timeouts.
pub(super) fn migrations<F: Fn(&str) -> Option<String>>(
    env: &Env<F>,
    pooled: &DbConfig,
) -> Result<DbConfig, ConfigError> {
    let url = match env.text(DATABASE_URL_UNPOOLED_ENV) {
        Some(raw) => DatabaseUrl::parse(&raw).map_err(|_| ConfigError::Invalid {
            var: DATABASE_URL_UNPOOLED_ENV,
            why: "must be a postgres:// or postgresql:// connection string".to_string(),
        })?,
        None => match env
            .text(DATABASE_URL_ENV)
            .and_then(|raw| without_pooler(&raw))
        {
            Some(direct) => DatabaseUrl::parse(&direct)?,
            None => pooled.url.clone(),
        },
    };
    Ok(DbConfig {
        url,
        max_connections: 1,
        min_connections: 0,
        ..pooled.clone()
    })
}

/// `raw` with `-pooler` taken out of its host's first label, when the
/// host is Neon's (`*.neon.tech`); `None` for any other connection string.
pub(super) fn without_pooler(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.split_once("://")?;
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(authority_end);
    let (user_info, host_port) = match authority.rsplit_once('@') {
        Some((user_info, host_port)) => (Some(user_info), host_port),
        None => (None, authority),
    };
    let (host, port) = match host_port.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host_port, None),
    };
    let (label, domain) = host.split_once('.')?;
    let direct_label = label.strip_suffix(POOLER_SUFFIX)?;
    if direct_label.is_empty() || !domain.to_ascii_lowercase().ends_with("neon.tech") {
        return None;
    }
    let user_info = user_info.map(|u| format!("{u}@")).unwrap_or_default();
    let port = port.map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!(
        "{scheme}://{user_info}{direct_label}.{domain}{port}{tail}"
    ))
}
