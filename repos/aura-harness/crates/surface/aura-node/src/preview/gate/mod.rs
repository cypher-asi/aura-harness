//! A preview gate: the listener a link's boxd proxy points at. It lets
//! through only requests carrying the link's token and forwards them to
//! the app on the published port.
//!
//! ## Access
//!
//! - A valid `aura_preview` query parameter on a GET or HEAD is answered
//!   with a 303 to the same URL without it, setting an `aura_preview`
//!   cookie (HttpOnly, Secure, SameSite=Lax, Path=/, 30 days), so the token leaves
//!   the address bar and every later request, WebSocket upgrades
//!   included, carries the cookie.
//! - The cookie, `Authorization: Bearer <token>` and `X-Aura-Preview`
//!   pass too.
//! - Anything else is a 401; the app is never contacted. The 401 carries
//!   no `WWW-Authenticate`, so no browser ever shows a login prompt: the
//!   user never types anything, they open the link they were given.
//!
//! Logs name the link, method, path (never the query) and status.

mod auth;
mod forward;
mod rewrite;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;

use aura_core_protocol::cloud::PREVIEW_TOKEN_PARAM;
use aura_core_types::preview::{PreviewLabel, PreviewToken};
use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderValue, Method, Request, Response, StatusCode, Uri};
use axum::response::IntoResponse;
use tokio::net::TcpListener;

/// How long the cookie keeps a browser in, so a page bookmarked or
/// reloaded after the token left the address still opens. The cookie only
/// opens its own link, which goes when it is unpublished.
const COOKIE_MAX_AGE_SECS: u32 = 30 * 24 * 60 * 60;

/// What one gate checks and where it forwards.
pub(crate) struct GateConfig {
    /// The link's label, for logs.
    pub(crate) label: PreviewLabel,
    /// The token's hash.
    pub(crate) token_hash: blake3::Hash,
    /// The app's port; a re-publish moves it.
    pub(crate) upstream: Arc<AtomicU16>,
}

impl GateConfig {
    /// A gate for `label` opening with `token`, forwarding to `port`.
    pub(crate) fn new(label: PreviewLabel, token: &PreviewToken, port: u16) -> Self {
        Self {
            label,
            token_hash: token.hash(),
            upstream: Arc::new(AtomicU16::new(port)),
        }
    }
}

/// Serve `gate` on `listener` until the task is aborted.
pub(crate) async fn serve(listener: TcpListener, gate: Arc<GateConfig>) {
    let router = axum::Router::new().fallback(handle).with_state(gate);
    if let Err(err) = axum::serve(listener, router).await {
        tracing::warn!(error = %err, "a preview gate stopped");
    }
}

/// One request at the gate.
async fn handle(State(gate): State<Arc<GateConfig>>, request: Request<Body>) -> Response<Body> {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let response = admit(&gate, request).await;
    tracing::debug!(label = %gate.label, %method, %path, status = response.status().as_u16(), "preview request");
    response
}

/// Check `request` and answer it: refused, redirected to set the cookie,
/// or forwarded to the app.
async fn admit(gate: &GateConfig, mut request: Request<Body>) -> Response<Body> {
    let query = request.uri().query().map(str::to_owned);
    let access = auth::check(request.headers(), query.as_deref(), &gate.token_hash);
    let clean_query = auth::strip_query_token(query.as_deref());
    match access {
        auth::Access::Denied => return denied(),
        auth::Access::FromQuery(token)
            if matches!(*request.method(), Method::GET | Method::HEAD) =>
        {
            return set_cookie(request.uri().path(), clean_query.as_deref(), &token);
        }
        _ => {}
    }
    let path_and_query = match &clean_query {
        Some(query) => format!("{}?{query}", request.uri().path()),
        None => request.uri().path().to_string(),
    };
    if let Ok(uri) = path_and_query.parse::<Uri>() {
        *request.uri_mut() = uri;
    }
    let port = gate.upstream.load(Ordering::Acquire);
    let public_host = request
        .headers()
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .map(str::to_owned);
    rewrite::request_headers(
        request.headers_mut(),
        public_host.as_deref(),
        port,
        &gate.token_hash,
    );
    match forward::forward(request, port).await {
        Ok(mut response) => {
            rewrite::response_headers(response.headers_mut(), public_host.as_deref(), port);
            response
        }
        Err(err) => (StatusCode::BAD_GATEWAY, err.to_string()).into_response(),
    }
}

/// The 401 for a request without the token.
fn denied() -> Response<Body> {
    (
        StatusCode::UNAUTHORIZED,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        "This preview link is incomplete: open the full link the agent shared, or click it \
         in the agent's HOST tab in Aura.\n",
    )
        .into_response()
}

/// The 303 that trades a query token for a cookie, back to `path` with
/// `query` and no token.
fn set_cookie(path: &str, query: Option<&str>, token: &str) -> Response<Body> {
    let location = match query {
        Some(query) => format!("{path}?{query}"),
        None => path.to_string(),
    };
    let cookie = format!(
        "{PREVIEW_TOKEN_PARAM}={token}; Path=/; Max-Age={COOKIE_MAX_AGE_SECS}; HttpOnly; Secure; \
         SameSite=Lax"
    );
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    if let (Ok(location), Ok(cookie)) = (
        HeaderValue::from_str(&location),
        HeaderValue::from_str(&cookie),
    ) {
        headers.insert(header::LOCATION, location);
        headers.insert(header::SET_COOKIE, cookie);
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}
