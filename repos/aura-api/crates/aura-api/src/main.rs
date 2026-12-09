//! The `aura-api` binary: read the config, connect, serve until stopped.

use anyhow::Context;
use aura_api::accounts::PgAccounts;
use aura_api::auth::{Authenticator, GatewayIdentity};
use aura_api::blob::BlobStore;
use aura_api::config::Config;
use aura_api::devices::PgDevices;
use aura_api::routes::{router, RouterOptions};
use aura_api::state::AppState;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // A local `.env` is a convenience for development; a deployment sets
    // the variables itself, so a missing file is not an error.
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let config = Config::from_env().context("reading the configuration")?;
    serve(config).await
}

/// Connect to the database and the gateway, then serve until a stop
/// signal; requests in flight finish first.
async fn serve(config: Config) -> anyhow::Result<()> {
    let pool = aura_db::connect(&config.database)
        .await
        .context("connecting to the database")?;
    let identity = GatewayIdentity::new(&config.gateway).context("building the gateway client")?;
    let uploads = config
        .blob
        .as_ref()
        .map(BlobStore::new)
        .transpose()
        .context("building the Blob client")?
        .map(Arc::new);
    let state = AppState {
        authenticator: Arc::new(Authenticator::new(
            Box::new(identity),
            config.auth.cache_ttl,
        )),
        accounts: Arc::new(PgAccounts::new(pool.clone(), config.database.clone())),
        devices: Arc::new(PgDevices::new(pool)),
        uploads,
    };
    let options = RouterOptions {
        request_timeout: config.request_timeout,
        cors_origins: config.auth.cors_origins.clone(),
    };
    let listener = tokio::net::TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("listening on {}", config.listen))?;
    tracing::info!(
        listen = %config.listen,
        gateway = %config.gateway.url,
        resend = config.resend.is_some(),
        blob = config.blob.is_some(),
        "aura-api started"
    );
    axum::serve(listener, router(state, &options))
        .with_graceful_shutdown(shutdown())
        .await
        .context("serving")
}

/// Ctrl-C, or SIGTERM from the host on Unix.
async fn shutdown() {
    let interrupt = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::warn!(%error, "listening for Ctrl-C");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "listening for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
    tracing::info!("stopping: finishing requests in flight");
}
