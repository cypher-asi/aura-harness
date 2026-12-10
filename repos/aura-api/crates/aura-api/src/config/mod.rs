//! The service's settings, read once from the environment at start
//! ([`Config::from_env`]). This is the one place aura-api reads its env:
//! the database, zauth, auth, Resend and Blob. `.env.example` at
//! the project's root lists every variable, by name only.
//!
//! # Invariants
//!
//! - No secret is ever shown: secrets are [`Secret`]s, the database URL
//!   is aura-db's `DatabaseUrl`, and a [`ConfigError`] names the variable
//!   and what is wrong with it, never its value.
//! - Every outbound call has a bound: zauth's and Blob's timeouts
//!   and the database's connect, acquire and statement timeouts all come
//!   from here.

mod blob;
mod env;
mod migrations;
mod secret;
#[cfg(test)]
mod tests;

pub use migrations::DATABASE_URL_UNPOOLED_ENV;
pub use secret::Secret;

use aura_db::DbConfig;
use env::{origin, Env};
use std::net::SocketAddr;
use std::time::Duration;

/// Every variable aura-api reads, for `.env.example` and its test.
/// `DATABASE_URL` and the `AURA_DB_*` pool limits are read by aura-db's
/// [`DbConfig::from_lookup`].
pub const ENV_VARS: &[&str] = &[
    "PORT",
    "AURA_API_LISTEN",
    "AURA_API_REQUEST_TIMEOUT_SECS",
    "DATABASE_URL",
    "DATABASE_URL_UNPOOLED",
    "AURA_DB_MAX_CONNECTIONS",
    "AURA_DB_MIN_CONNECTIONS",
    "AURA_DB_CONNECT_TIMEOUT_SECS",
    "AURA_DB_ACQUIRE_TIMEOUT_SECS",
    "AURA_DB_IDLE_TIMEOUT_SECS",
    "AURA_DB_STATEMENT_TIMEOUT_MS",
    "ZAUTH_URL",
    "ZAUTH_ISSUER",
    "ZAUTH_AUDIENCE",
    "ZAUTH_TIMEOUT_SECS",
    "ZAUTH_JWKS_CACHE_SECS",
    "AURA_API_AUTH_CACHE_SECS",
    "CORS_ORIGINS",
    "RESEND_API_KEY",
    "RESEND_FROM",
    "BLOB_READ_WRITE_TOKEN",
    "AURA_API_BLOB_TIMEOUT_SECS",
    "RUST_LOG",
];

/// zauth, the ZID sign-in service whose tokens aura-api accepts, when
/// `ZAUTH_URL` isn't set.
pub const DEFAULT_ZAUTH_URL: &str = "https://zauth.zero.tech";

/// The `iss` zauth's access tokens carry when `ZAUTH_ISSUER` isn't set:
/// zauth's own default (`JWT_ISSUER`), as its live tokens show.
pub const DEFAULT_ZAUTH_ISSUER: &str = "https://zid.zero.tech";

/// The audience zauth's access tokens carry when `ZAUTH_AUDIENCE` isn't
/// set: zauth's own default (`JWT_AUDIENCE`), as its live tokens show.
pub const DEFAULT_ZAUTH_AUDIENCE: &str = "zero-vault";

/// A setting that is missing or can't be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// A required variable is unset or blank.
    #[error("{var} is not set: {why} (see .env.example)")]
    Missing {
        var: &'static str,
        why: &'static str,
    },
    /// A variable is set to something unusable; names it, not its value.
    #[error("{var} {why}")]
    Invalid { var: &'static str, why: String },
    /// The database settings, from aura-db (which never shows the URL's
    /// user or password).
    #[error(transparent)]
    Database(#[from] aura_db::DbError),
}

/// Everything aura-api is configured with.
#[derive(Debug, Clone)]
pub struct Config {
    /// Where the HTTP server listens.
    pub listen: SocketAddr,
    /// Longest one request may take before it gets a 408.
    pub request_timeout: Duration,
    /// The Postgres database, through aura-db.
    pub database: DbConfig,
    /// The same database over a direct connection, which aura-db's
    /// migrations run on (`DATABASE_URL_UNPOOLED`, else `DATABASE_URL`
    /// without Neon's `-pooler`). One connection.
    pub migrations: DbConfig,
    /// zauth, which issues the sign-ins aura-api accepts.
    pub zauth: ZauthConfig,
    /// How callers are let in.
    pub auth: AuthConfig,
    /// Resend, for email; `None` until both its variables are set.
    pub resend: Option<ResendConfig>,
    /// Vercel Blob, for uploads; `None` until its token is set.
    pub blob: Option<BlobConfig>,
}

/// zauth, the ZID sign-in service. None of it is secret: its keys are
/// public and introspection takes the caller's own token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZauthConfig {
    /// Its origin, `https://host[:port]` (`ZAUTH_URL`, default
    /// [`DEFAULT_ZAUTH_URL`]).
    pub url: String,
    /// The `iss` a token must carry (`ZAUTH_ISSUER`, default
    /// [`DEFAULT_ZAUTH_ISSUER`]).
    pub issuer: String,
    /// The audience a token must name (`ZAUTH_AUDIENCE`, default
    /// [`DEFAULT_ZAUTH_AUDIENCE`]).
    pub audience: String,
    /// Longest a call to it takes (`ZAUTH_TIMEOUT_SECS`, 10 s).
    pub timeout: Duration,
    /// How long its signing keys are kept before they are fetched again
    /// (`ZAUTH_JWKS_CACHE_SECS`, 600 s); a token with a key id not among
    /// them fetches them sooner.
    pub jwks_cache: Duration,
}

/// How callers are let in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthConfig {
    /// How long a sign-in zauth accepted is trusted without asking
    /// again (`AURA_API_AUTH_CACHE_SECS`, 60 s; 0 asks every time).
    pub cache_ttl: Duration,
    /// Browser origins allowed to call (`CORS_ORIGINS`, comma-separated);
    /// empty sends no CORS headers, so browsers on other origins are
    /// refused.
    pub cors_origins: Vec<String>,
}

/// Resend, the email service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResendConfig {
    /// `RESEND_API_KEY`.
    pub api_key: Secret,
    /// The sender, e.g. `Aura <noreply@aura.ai>` (`RESEND_FROM`).
    pub from: String,
}

/// Vercel Blob, the private store uploads go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobConfig {
    /// `BLOB_READ_WRITE_TOKEN`, of the form
    /// `vercel_blob_rw_<store id>_<secret>`.
    pub read_write_token: Secret,
    /// The store id inside the token (not secret: it names the store's
    /// host).
    pub store_id: String,
    /// Longest one call to Blob takes (`AURA_API_BLOB_TIMEOUT_SECS`, 30 s).
    pub timeout: Duration,
}

impl Config {
    /// The config from the process environment ([`Self::from_lookup`]).
    ///
    /// # Errors
    /// As [`Self::from_lookup`].
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// The config from variables looked up by name.
    ///
    /// # Errors
    /// [`ConfigError::Missing`] without `DATABASE_URL`, or with only one of
    /// the two Resend variables; [`ConfigError::Invalid`] for a value that
    /// can't be used (a `BLOB_READ_WRITE_TOKEN` not of the form
    /// `vercel_blob_rw_<store id>_<secret>` included);
    /// [`ConfigError::Database`] for a bad database setting.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let database = DbConfig::from_lookup(&get)?.ok_or(ConfigError::Missing {
            var: "DATABASE_URL",
            why: "aura-api serves the Postgres database",
        })?;
        let env = Env::new(get);
        Ok(Self {
            listen: listen(&env)?,
            request_timeout: env.secs("AURA_API_REQUEST_TIMEOUT_SECS", 30, 1, 600)?,
            migrations: migrations::migrations(&env, &database)?,
            database,
            zauth: zauth(&env)?,
            auth: auth(&env)?,
            resend: resend(&env)?,
            blob: blob::blob(&env)?,
        })
    }
}

fn listen<F: Fn(&str) -> Option<String>>(env: &Env<F>) -> Result<SocketAddr, ConfigError> {
    if let Some(raw) = env.text("AURA_API_LISTEN") {
        return raw.parse().map_err(|_| ConfigError::Invalid {
            var: "AURA_API_LISTEN",
            why: "must be an address and port, like 0.0.0.0:8080".to_string(),
        });
    }
    let port = match env.text("PORT") {
        None => 8080,
        Some(raw) => raw.parse::<u16>().map_err(|_| ConfigError::Invalid {
            var: "PORT",
            why: "must be a port number".to_string(),
        })?,
    };
    Ok(SocketAddr::from(([0, 0, 0, 0], port)))
}

fn zauth<F: Fn(&str) -> Option<String>>(env: &Env<F>) -> Result<ZauthConfig, ConfigError> {
    let raw = env
        .text("ZAUTH_URL")
        .unwrap_or_else(|| DEFAULT_ZAUTH_URL.to_string());
    Ok(ZauthConfig {
        url: origin("ZAUTH_URL", &raw)?,
        issuer: env
            .text("ZAUTH_ISSUER")
            .unwrap_or_else(|| DEFAULT_ZAUTH_ISSUER.to_string()),
        audience: env
            .text("ZAUTH_AUDIENCE")
            .unwrap_or_else(|| DEFAULT_ZAUTH_AUDIENCE.to_string()),
        timeout: env.secs("ZAUTH_TIMEOUT_SECS", 10, 1, 120)?,
        jwks_cache: env.secs("ZAUTH_JWKS_CACHE_SECS", 600, 60, 3600)?,
    })
}

fn auth<F: Fn(&str) -> Option<String>>(env: &Env<F>) -> Result<AuthConfig, ConfigError> {
    let cors_origins = env
        .text("CORS_ORIGINS")
        .map(|raw| cors_origins(&raw))
        .transpose()?
        .unwrap_or_default();
    Ok(AuthConfig {
        // Capped so a signed-out token is refused within five minutes.
        cache_ttl: env.secs("AURA_API_AUTH_CACHE_SECS", 60, 0, 300)?,
        cors_origins,
    })
}

/// Comma-separated browser origins, each `http(s)://host[:port]`.
fn cors_origins(raw: &str) -> Result<Vec<String>, ConfigError> {
    raw.split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(|origin| {
            let url = reqwest::Url::parse(origin).ok().filter(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.host().is_some()
                    && url.path() == "/"
                    && url.query().is_none()
            });
            url.map(|url| url.origin().ascii_serialization())
                .ok_or_else(|| ConfigError::Invalid {
                    var: "CORS_ORIGINS",
                    why: "must be comma-separated origins like https://app.aura.ai".to_string(),
                })
        })
        .collect()
}

fn resend<F: Fn(&str) -> Option<String>>(
    env: &Env<F>,
) -> Result<Option<ResendConfig>, ConfigError> {
    match (env.text("RESEND_API_KEY"), env.text("RESEND_FROM")) {
        (None, None) => Ok(None),
        (Some(key), Some(from)) => Ok(Some(ResendConfig {
            api_key: Secret::new(key),
            from,
        })),
        (Some(_), None) => Err(ConfigError::Missing {
            var: "RESEND_FROM",
            why: "RESEND_API_KEY is set, so email needs a sender",
        }),
        (None, Some(_)) => Err(ConfigError::Missing {
            var: "RESEND_API_KEY",
            why: "RESEND_FROM is set, so email needs its API key",
        }),
    }
}
