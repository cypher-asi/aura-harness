//! One public native-app origin routes a verified ZOS identity to its existing account hub.
use super::auth::Identity;
use anyhow::Context;
use aura_auth_zos::ZosClient;
use aura_client::{transport::Endpoint, Command};
use axum::{
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path, sync::Arc};
use uuid::Uuid;

struct Accounts {
    identity: Box<dyn Identity>,
    database: aura_db::PgPool,
    hubs: BTreeMap<Uuid, Endpoint>,
}
impl Accounts {
    async fn endpoint(&self, token: &str) -> Result<&Endpoint, StatusCode> {
        let user = self.identity.user(token).await?;
        let tenant = aura_db::find_personal_org(&self.database, &user)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .ok_or(StatusCode::FORBIDDEN)?;
        self.hubs.get(&tenant.org_id).ok_or(StatusCode::FORBIDDEN)
    }
}
type Routes = Arc<Accounts>;
pub(super) async fn serve(file: &Path) -> anyhow::Result<()> {
    let origins: BTreeMap<Uuid, String> = serde_json::from_reader(std::fs::File::open(file)?)?;
    let hubs = origins
        .into_iter()
        .map(|(id, url)| Ok((id, Endpoint::new(&url)?)))
        .collect::<anyhow::Result<_>>()?;
    let config =
        aura_db::DbConfig::from_env()?.context("Account directory requires DATABASE_URL")?;
    let accounts = Accounts {
        identity: Box::new(ZosClient::new()?),
        database: aura_db::connect(&config).await?,
        hubs,
    };
    let listener = tokio::net::TcpListener::bind(
        std::env::var("AURA_ACCOUNT_LISTEN").unwrap_or_else(|_| "127.0.0.1:8787".into()),
    )
    .await?;
    axum::serve(listener, router(Arc::new(accounts)))
        .with_graceful_shutdown(super::shutdown())
        .await?;
    Ok(())
}
fn router(accounts: Routes) -> Router {
    Router::new()
        .route("/v1/account/state", get(snapshot))
        .route("/v1/account/commands", post(command))
        .layer(DefaultBodyLimit::max(15 * 1024 * 1024))
        .with_state(accounts)
}
#[derive(Deserialize)]
struct Cursor {
    after: Option<Uuid>,
}
fn bearer(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|t| !t.is_empty())
        .ok_or(StatusCode::UNAUTHORIZED)
}
fn upstream(e: &anyhow::Error) -> StatusCode {
    e.downcast_ref::<reqwest::Error>()
        .and_then(reqwest::Error::status)
        .unwrap_or(StatusCode::BAD_GATEWAY)
}
async fn snapshot(
    State(routes): State<Routes>,
    headers: HeaderMap,
    Query(cursor): Query<Cursor>,
) -> Result<Response, StatusCode> {
    let token = bearer(&headers)?;
    let state = routes
        .endpoint(token)
        .await?
        .snapshot(token, cursor.after)
        .await
        .map_err(|e| upstream(&e))?;
    Ok(state.map_or_else(
        || StatusCode::NO_CONTENT.into_response(),
        |s| ([("cache-control", "no-store")], Json(s)).into_response(),
    ))
}
async fn command(
    State(routes): State<Routes>,
    headers: HeaderMap,
    Json(cmd): Json<Command>,
) -> Result<StatusCode, StatusCode> {
    let token = bearer(&headers)?;
    routes
        .endpoint(token)
        .await?
        .command(token, &cmd)
        .await
        .map_err(|e| upstream(&e))?;
    Ok(StatusCode::NO_CONTENT)
}
#[cfg(test)]
mod tests;
