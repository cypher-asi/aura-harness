//! Sending one request on to the app behind a gate, over a fresh HTTP/1
//! connection to loopback, and splicing an upgrade (a WebSocket, Vite's
//! `vite-hmr`) byte for byte once both sides switched protocols.

use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;

/// How long the app has to accept the connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Why a request didn't reach the app.
#[derive(Debug, thiserror::Error)]
pub(super) enum ForwardError {
    /// Nothing accepted on the port in time.
    #[error("the preview's server on port {port} isn't accepting connections")]
    Connect {
        /// The app's port.
        port: u16,
    },
    /// The HTTP exchange failed.
    #[error("the preview's server on port {port} broke off: {source}")]
    Http {
        /// The app's port.
        port: u16,
        /// What hyper said.
        source: hyper::Error,
    },
}

/// A connection to `port` on loopback: IPv4, then IPv6.
async fn connect(port: u16) -> Result<TcpStream, ForwardError> {
    let attempt = async {
        match TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await {
            Ok(stream) => Ok(stream),
            Err(_) => TcpStream::connect((std::net::Ipv6Addr::LOCALHOST, port)).await,
        }
    };
    match tokio::time::timeout(CONNECT_TIMEOUT, attempt).await {
        Ok(Ok(stream)) => Ok(stream),
        _ => Err(ForwardError::Connect { port }),
    }
}

/// Whether `request` asks to switch protocols.
fn is_upgrade(request: &Request<Body>) -> bool {
    request.headers().contains_key(header::UPGRADE)
}

/// Send `request` to the app on `port` and hand back its answer; a
/// switch of protocols is spliced between the two sides until either
/// closes.
pub(super) async fn forward(
    mut request: Request<Body>,
    port: u16,
) -> Result<Response<Body>, ForwardError> {
    let stream = connect(port).await?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|source| ForwardError::Http { port, source })?;
    tokio::spawn(async move {
        // Ends when the app or the client closes; nothing to report.
        let _ = connection.with_upgrades().await;
    });
    let client_upgrade = is_upgrade(&request).then(|| hyper::upgrade::on(&mut request));
    let mut response = sender
        .send_request(request)
        .await
        .map_err(|source| ForwardError::Http { port, source })?;
    if response.status() == StatusCode::SWITCHING_PROTOCOLS {
        if let Some(client_upgrade) = client_upgrade {
            let app_upgrade = hyper::upgrade::on(&mut response);
            tokio::spawn(async move {
                let (Ok(client), Ok(app)) = tokio::join!(client_upgrade, app_upgrade) else {
                    return;
                };
                let _ = tokio::io::copy_bidirectional(
                    &mut TokioIo::new(client),
                    &mut TokioIo::new(app),
                )
                .await;
            });
        }
    }
    Ok(response.map(Body::new))
}
