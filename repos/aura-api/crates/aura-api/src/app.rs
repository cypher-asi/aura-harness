//! [`build`]: the whole service wired from its [`Config`], for the host it
//! runs on. Both binaries start here: `aura-api`, a server of its own, and
//! `aura-api-vercel`, the Vercel Function (`api/aura-api-vercel.rs`).
//!
//! # What differs by host
//!
//! - **Database.** The server opens one connection before it serves, so a
//!   wrong `DATABASE_URL` stops it at once. A Vercel Function opens none
//!   until a route needs it ([`aura_db::connect_lazy`]): its cold start
//!   costs no database round trip, and `/health` and the uploads routes
//!   still answer while the database is down.
//! - **Schema.** Both apply aura-db's migrations themselves
//!   ([`crate::schema`]). The server does it before it serves, so a
//!   schema that can't be applied stops it; a Vercel Function on its
//!   first database request, so `/health` and uploads never wait on it.
//! - **File uploads.** At most [`FILE_LIMIT`] on the server and
//!   [`VERCEL_FILE_LIMIT`] as a Vercel Function, whose request bodies stop
//!   at 4.5 MB. Images are [`crate::uploads::IMAGE_LIMIT`] on both.

use crate::accounts::{PgAccounts, RLS_POLICY};
use crate::auth::{Authenticator, ZauthIdentity};
use crate::blob::{BlobError, BlobStore};
use crate::cloud_hubs::CloudHubs;
use crate::config::Config;
use crate::devices::PgDevices;
use crate::github::{GithubService, PgGithubLinks};
use crate::hub_auth::{HubAuth, HubSigner, PgHubGrants};
use crate::notes::PgNotes;
use crate::routes::{router, RouterOptions};
use crate::schema::Schema;
use crate::state::AppState;
use crate::uploads::{FILE_LIMIT, VERCEL_FILE_LIMIT};
use aura_db::PgPool;
use axum::Router;
use std::sync::Arc;

/// Where aura-api runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    /// A long-running server of its own (`src/main.rs`).
    Server,
    /// A Vercel Function on Vercel's Rust runtime.
    Vercel,
}

impl Host {
    /// The largest single-request file upload taken on this host.
    #[must_use]
    pub const fn file_limit(self) -> usize {
        match self {
            Self::Server => FILE_LIMIT,
            Self::Vercel => VERCEL_FILE_LIMIT,
        }
    }
}

/// Why the service could not be built.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The database didn't answer the server's first connection, or the
    /// server couldn't apply aura-db's schema to it.
    #[error("preparing the database: {0}")]
    Database(#[from] aura_db::DbError),
    /// The HTTP client for zauth couldn't be built.
    #[error("building the zauth client: {0}")]
    Zauth(#[source] reqwest::Error),
    /// The Blob client couldn't be built.
    #[error("building the Blob client: {0}")]
    Blob(#[from] BlobError),
    /// The boxd client for cloud hubs couldn't be built.
    #[error("building the boxd client: {0}")]
    Boxd(#[from] crate::cloud_hubs::BoxdError),
    /// The GitHub App's client couldn't be built.
    #[error("building the GitHub client: {0}")]
    Github(#[from] crate::github::GithubError),
}

/// Every route over `config`'s database, zauth and Blob store, set up
/// for `host`.
///
/// # Errors
/// [`StartError`]: on [`Host::Server`], a database that doesn't answer
/// or whose schema can't be applied;
/// on either, an HTTP client that can't be built.
pub async fn build(config: &Config, host: Host) -> Result<Router, StartError> {
    let (pool, accounts) = database(config, host).await?;
    let identity = ZauthIdentity::new(&config.zauth).map_err(StartError::Zauth)?;
    let uploads = config
        .blob
        .as_ref()
        .map(BlobStore::new)
        .transpose()?
        .map(Arc::new);
    let cloud_hubs = config
        .cloud_hubs
        .as_ref()
        .map(|hubs| CloudHubs::live(hubs, pool.clone(), &config.hub_tokens.origin))
        .transpose()?
        .map(Arc::new);
    let state = AppState {
        authenticator: Arc::new(Authenticator::new(
            Box::new(identity),
            config.auth.cache_ttl,
        )),
        accounts,
        devices: Arc::new(PgDevices::new(pool.clone())),
        hubs: Arc::new(crate::hubs::PgHubs::new(pool.clone())),
        grants: Arc::new(PgHubGrants::new(pool.clone())),
        hub_auth: Arc::new(hub_auth(config)),
        records: Arc::new(crate::hub_records::PgHubRecords::new(pool.clone())),
        github_links: Arc::new(PgGithubLinks::new(pool.clone())),
        runner_pool: Some(pool.clone()),
        notes: Arc::new(PgNotes::new(pool)),
        uploads,
        file_limit: host.file_limit(),
        cloud_hubs,
        runner: None,
        github: github(config)?,
    };
    let options = RouterOptions {
        request_timeout: config.request_timeout,
        cors_origins: config.auth.cors_origins.clone(),
    };
    tracing::info!(
        ?host,
        zauth = %config.zauth.url,
        resend = config.resend.is_some(),
        blob = config.blob.is_some(),
        github = config.github.is_some(),
        file_limit = host.file_limit(),
        "aura-api ready"
    );
    Ok(router(state, &options))
}

/// The pool and the accounts over it. The server connects, applies the
/// schema and judges the role before it serves, so it refuses to start on
/// a role that bypasses RLS (under [`crate::accounts::RlsPolicy::Refuse`]);
/// a Vercel Function does all three on its first database use.
async fn database(config: &Config, host: Host) -> Result<(PgPool, Arc<PgAccounts>), StartError> {
    let schema = Arc::new(Schema::new(config.migrations.clone()));
    let pool = match host {
        Host::Server => aura_db::connect(&config.database).await?,
        Host::Vercel => aura_db::connect_lazy(&config.database),
    };
    let accounts = Arc::new(PgAccounts::new(
        pool.clone(),
        config.database.clone(),
        schema,
        RLS_POLICY,
    ));
    if host == Host::Server {
        accounts.ready().await?;
    }
    Ok((pool, accounts))
}

/// Aura's GitHub App as `config` sets it, called back at aura-api's
/// origin; `None` without it.
fn github(config: &Config) -> Result<Option<Arc<GithubService>>, StartError> {
    Ok(config
        .github
        .as_ref()
        .map(|github| GithubService::live(github, &config.hub_tokens.origin))
        .transpose()?
        .map(Arc::new))
}

/// Hub authentication as `config` sets it. The key was checked when the
/// config was read; one that doesn't read here leaves hub tokens off.
fn hub_auth(config: &Config) -> HubAuth {
    let signer = config
        .hub_tokens
        .signing_key
        .as_ref()
        .and_then(|key| HubSigner::from_base64(key.expose()).ok());
    HubAuth::new(signer, config.hub_tokens.origin.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    /// A database nobody listens on: port 1 refuses at once.
    fn config_with_no_database() -> Config {
        Config::from_lookup(|name| match name {
            "DATABASE_URL" => Some("postgres://u:p@127.0.0.1:1/aura".to_string()),
            "AURA_DB_ACQUIRE_TIMEOUT_SECS" | "AURA_DB_CONNECT_TIMEOUT_SECS" => {
                Some("1".to_string())
            }
            _ => None,
        })
        .unwrap()
    }

    #[test]
    fn a_vercel_function_takes_smaller_files_than_the_server() {
        assert_eq!(Host::Server.file_limit(), FILE_LIMIT);
        assert_eq!(Host::Vercel.file_limit(), VERCEL_FILE_LIMIT);
    }

    #[tokio::test]
    async fn the_server_will_not_start_without_its_database() {
        let err = build(&config_with_no_database(), Host::Server)
            .await
            .unwrap_err();
        assert!(matches!(err, StartError::Database(_)), "{err}");
        assert!(!err.to_string().contains("u:p"), "{err}");
    }

    #[tokio::test]
    async fn a_vercel_function_starts_and_serves_health_without_its_database() {
        let app = build(&config_with_no_database(), Host::Vercel)
            .await
            .unwrap();
        let response = app
            .oneshot(Request::get("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
}
