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
mod cloud_hubs;
mod env;
mod github;
mod migrations;
mod secret;
#[cfg(test)]
mod tests;

pub use cloud_hubs::{
    is_sha256, CloudHubConfig, HubBuild, DEFAULT_BOXD_BASE_URL, DEFAULT_HUB_BUILD_URL,
};
pub use github::{GithubAppConfig, GITHUB_VARS};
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
    "AURA_API_ORIGIN",
    "AURA_API_HUB_SIGNING_KEY",
    "BOXD_API_KEY",
    "BOXD_ORG",
    "BOXD_BASE_URL",
    "AURA_HUB_BUILD_URL",
    "AURA_HUB_BUILD_SHA256",
    "AURA_API_GITHUB_APP_ID",
    "AURA_API_GITHUB_APP_PRIVATE_KEY",
    "AURA_API_GITHUB_CLIENT_ID",
    "AURA_API_GITHUB_CLIENT_SECRET",
    "RUST_LOG",
];

/// zauth's defaults, when `ZAUTH_URL`, `ZAUTH_ISSUER` or `ZAUTH_AUDIENCE`
/// isn't set: zauth's own (`JWT_ISSUER`, `JWT_AUDIENCE`), as its live
/// tokens show.
pub use aura_zauth::{DEFAULT_ZAUTH_AUDIENCE, DEFAULT_ZAUTH_ISSUER, DEFAULT_ZAUTH_URL};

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
    /// Hub tokens (`crate::hub_auth`).
    pub hub_tokens: HubTokenConfig,
    /// Making cloud hubs in the central boxd account
    /// (`crate::cloud_hubs`); `None` until `BOXD_API_KEY` is set.
    pub cloud_hubs: Option<CloudHubConfig>,
    /// Aura's GitHub App (`crate::github`); `None` until all four
    /// `AURA_API_GITHUB_*` variables are set. Its OAuth callback is
    /// `{AURA_API_ORIGIN}/v1/github/callback`.
    pub github: Option<GithubAppConfig>,
}

/// The public origin aura-api serves at, when `AURA_API_ORIGIN` isn't set.
pub const DEFAULT_ORIGIN: &str = "https://api.aura.ai";

/// Hub tokens: what aura-api signs them with and the origin they name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubTokenConfig {
    /// aura-api's public origin (`AURA_API_ORIGIN`, [`DEFAULT_ORIGIN`]):
    /// hub tokens' issuer and audience, and the origin of the URLs hubs
    /// sign proofs and assertions for.
    pub origin: String,
    /// The Ed25519 seed hub tokens are signed with, 32 bytes of base64
    /// (`AURA_API_HUB_SIGNING_KEY`, from `openssl rand -base64 32`);
    /// without it `POST /v1/hub/token` answers 503.
    pub signing_key: Option<Secret>,
}

pub use aura_zauth::ZauthConfig;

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
            hub_tokens: hub_tokens(&env)?,
            cloud_hubs: cloud_hubs::cloud_hubs(&env)?,
            github: github::github(&env)?,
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

fn hub_tokens<F: Fn(&str) -> Option<String>>(env: &Env<F>) -> Result<HubTokenConfig, ConfigError> {
    let raw = env
        .text("AURA_API_ORIGIN")
        .unwrap_or_else(|| DEFAULT_ORIGIN.to_string());
    let signing_key = env.text("AURA_API_HUB_SIGNING_KEY").map(Secret::new);
    if let Some(key) = &signing_key {
        crate::hub_auth::HubSigner::from_base64(key.expose()).map_err(|why| {
            ConfigError::Invalid {
                var: "AURA_API_HUB_SIGNING_KEY",
                why: why.to_string(),
            }
        })?;
    }
    Ok(HubTokenConfig {
        origin: origin("AURA_API_ORIGIN", &raw)?,
        signing_key,
    })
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
