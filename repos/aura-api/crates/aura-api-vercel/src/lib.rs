//! aura-api as a Vercel Function: the bridge between Vercel's Rust runtime
//! (`vercel_runtime`) and aura-api's axum router.
//!
//! The function is `api/aura-api-vercel.rs`; `vercel.json` rewrites every
//! path to it, and the runtime hands it each request with its original
//! path, so the router serves `/health`, `/v1/*` and the uploads routes
//! exactly as the server does.
//!
//! # Invariants
//!
//! - A request body reaches the router as a stream, never read whole
//!   first: each route's own limit (1 MiB, or the upload's type's) is what
//!   bounds it. Vercel itself stops bodies at 4.5 MB before the function
//!   runs.
//! - A response is read whole, at most [`RESPONSE_LIMIT`] bytes (Vercel's
//!   own cap on a response that isn't streamed), then sent. Every route's
//!   answer is under it: a download is at most the 4 MiB an upload may
//!   be. One over it is a 500, never a cut-off body.

use aura_api::app::{build, Host};
use aura_api::config::Config;
use axum::body::Bytes;
use axum::http::{Request, Response};
use axum::Router;
use tower::ServiceExt;
use vercel_runtime::{Error, ResponseBody};

/// The largest response sent: Vercel's 4.5 MB, as 4,500,000 bytes.
pub const RESPONSE_LIMIT: usize = 4_500_000;

/// The router for a Vercel Function, from the environment Vercel gives
/// it ([`Host::Vercel`]: a lazy database pool, 4 MiB file upload requests).
///
/// # Errors
/// A setting that is missing or unusable (named, never its value), or an
/// HTTP client that can't be built.
pub async fn router_from_env() -> Result<Router, Error> {
    let config = Config::from_env()?;
    Ok(build(&config, Host::Vercel).await?)
}

/// Serve one request with `router`, in the runtime's types.
///
/// # Errors
/// A response body over [`RESPONSE_LIMIT`] or that broke off; the runtime
/// answers 500 for it. The router's own errors are responses.
pub async fn handle<B>(router: Router, request: Request<B>) -> Result<Response<ResponseBody>, Error>
where
    B: axum::body::HttpBody<Data = Bytes> + Send + 'static,
    B::Error: Into<axum::BoxError>,
{
    // The router's error is `Infallible`: every failure is a response.
    let response = match router.oneshot(request.map(axum::body::Body::new)).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, RESPONSE_LIMIT).await?;
    Ok(Response::from_parts(parts, ResponseBody::from(bytes)))
}

/// Logs as plain lines on stderr, which Vercel keeps per request; the
/// level from `RUST_LOG`, `info` without it.
pub fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(std::io::stderr)
        .init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::routing::{get, put};
    use http_body_util::{BodyExt, Full};

    fn echo_router() -> Router {
        Router::new()
            .route("/health", get(|| async { "ok" }))
            .route(
                "/v1/echo",
                put(|body: Bytes| async move { (StatusCode::CREATED, body) }),
            )
    }

    async fn text(response: Response<ResponseBody>) -> String {
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn a_request_reaches_its_route_by_its_original_path() {
        let request = Request::get("/health")
            .body(Full::new(Bytes::new()))
            .unwrap();
        let response = handle(echo_router(), request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(text(response).await, "ok");
    }

    #[tokio::test]
    async fn a_body_passes_through_both_ways() {
        let request = Request::put("/v1/echo")
            .body(Full::new(Bytes::from_static(b"the bytes")))
            .unwrap();
        let response = handle(echo_router(), request).await.unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(text(response).await, "the bytes");
    }

    #[tokio::test]
    async fn a_response_over_vercel_s_cap_is_an_error_not_a_cut_off_body() {
        let router = Router::new().route("/big", get(|| async { vec![0_u8; RESPONSE_LIMIT + 1] }));
        let request = Request::get("/big").body(Full::new(Bytes::new())).unwrap();
        assert!(handle(router, request).await.is_err());
    }

    #[tokio::test]
    async fn an_unknown_path_is_the_router_s_404() {
        let request = Request::get("/api/aura-api-vercel/nothing")
            .body(Full::new(Bytes::new()))
            .unwrap();
        let response = handle(echo_router(), request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
