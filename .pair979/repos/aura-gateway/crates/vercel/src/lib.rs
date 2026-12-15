//! aura-gateway as a Vercel Function: the bridge between Vercel's Rust
//! runtime (`vercel_runtime`) and the gateway's axum router.
//!
//! The function is `api/aura-gateway-vercel.rs`; `vercel.json` rewrites
//! every path to it, and the runtime hands it each request with its
//! original path, so the router serves `/health` and `/v1/*` exactly as
//! the server does.
//!
//! # Invariants
//!
//! - A response is streamed, never read whole: model answers and the
//!   generation routes are server-sent events. A task pumps the router's
//!   body to the runtime frame by frame.
//! - The invocation stays open until the answer is sent and every piece of
//!   work the request started is done (billing, usage, storage): both run
//!   under the runtime's `wait_until`, through the gateway's
//!   [`background`] scope. Without it Vercel could freeze the instance
//!   between the last byte and the debit.
//! - The client address the guest rate limit counts is the one Vercel
//!   puts in `x-real-ip`, set by Vercel's edge (a client's own value is
//!   overwritten). Leave `TRUSTED_PROXY_HOPS` unset on Vercel.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use aura_gateway_server::background::{self, Spawner};
use axum::body::{Body, HttpBody};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request, Response};
use axum::Router;
use bytes::Bytes;
use http_body_util::{BodyExt, StreamBody};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tower::ServiceExt;
use vercel_runtime::{AppState, Error, ResponseBody};

/// Frames buffered between the router's body and the runtime.
const PUMP_BUFFER: usize = 16;

/// The header Vercel's edge sets to the client's address.
const CLIENT_IP_HEADER: &str = "x-real-ip";

type Frame = http_body::Frame<Bytes>;

/// The gateway's router, from the environment Vercel gives the function.
///
/// # Errors
/// A required setting that is missing (named, never its value).
pub async fn router_from_env() -> Result<Router, Error> {
    Ok(aura_gateway_server::app::router_from_env().await?)
}

/// Serve one request with `router`, keeping the invocation open through
/// `runtime` until the answer and the work it started are done.
///
/// # Errors
/// None today: the router's own failures are responses.
pub async fn handle<B>(
    router: Router,
    runtime: AppState,
    request: Request<B>,
) -> Result<Response<ResponseBody>, Error>
where
    B: HttpBody<Data = Bytes> + Send + 'static,
    B::Error: Into<axum::BoxError>,
{
    let spawner = Spawner::new(move |task| runtime.wait_until(task));
    Ok(serve(router, spawner, request).await)
}

/// [`handle`] with the work handed to `spawner`, which must run each task
/// to its end.
pub async fn serve<B>(
    router: Router,
    spawner: Spawner,
    request: Request<B>,
) -> Response<ResponseBody>
where
    B: HttpBody<Data = Bytes> + Send + 'static,
    B::Error: Into<axum::BoxError>,
{
    let mut request = request.map(Body::new);
    let client = client_addr(request.headers());
    request.extensions_mut().insert(ConnectInfo(client));
    let response = match background::scope(spawner.clone(), router.oneshot(request)).await {
        Ok(response) => response,
        // The router's error is `Infallible`: every failure is a response.
        Err(never) => match never {},
    };
    let (parts, body) = response.into_parts();
    let (frames, received) = mpsc::channel(PUMP_BUFFER);
    spawner.spawn(pump(body, frames));
    let stream = ReceiverStream::new(received);
    Response::from_parts(parts, ResponseBody::from(StreamBody::new(stream)))
}

/// Send `body`'s frames on until it ends, fails or the client goes away
/// (the receiver is dropped, which drops the body and its upstream).
async fn pump(mut body: Body, frames: mpsc::Sender<Result<Frame, Error>>) {
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|error| Box::new(error) as Error);
        let failed = frame.is_err();
        if frames.send(frame).await.is_err() || failed {
            break;
        }
    }
}

/// The client's address as Vercel reports it, else the loopback address
/// (a local `vercel dev`, which sets no such header).
fn client_addr(headers: &HeaderMap) -> SocketAddr {
    let ip = headers
        .get(CLIENT_IP_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<IpAddr>().ok())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    SocketAddr::new(ip, 0)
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
mod tests;
