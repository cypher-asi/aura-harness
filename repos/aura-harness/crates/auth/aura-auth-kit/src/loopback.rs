//! Ephemeral `127.0.0.1` listener that receives one OAuth callback.

use aura_core_auth::{AuthError, CallbackParams, LoopbackRedirect};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::get;
use axum::Router;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

/// How long a browser sign-in may take before the attempt expires.
pub const CALLBACK_TIMEOUT: Duration = Duration::from_secs(600);

const OK_PAGE: &str = "<!doctype html><title>Aura</title><p>Signed in. Return to Aura to finish connecting; you can close this window.</p>";
const BAD_PAGE: &str = "<!doctype html><title>Aura</title><p>This sign-in callback is invalid or expired. Start again in Aura.</p>";

struct Shared {
    expected_state: String,
    sender: Mutex<Option<oneshot::Sender<CallbackParams>>>,
}

/// A bound callback listener for one authorization attempt.
///
/// Only a request whose `state` matches is accepted; it is delivered
/// once and the server then shuts down. Dropping the listener stops it.
pub struct LoopbackListener {
    redirect_uri: String,
    receiver: oneshot::Receiver<CallbackParams>,
    shutdown: Option<oneshot::Sender<()>>,
}

impl LoopbackListener {
    /// Bind `redirect.ports` on `127.0.0.1` (an OS-assigned port when
    /// that list is empty) and start serving `redirect.path`.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unavailable`] when no listed port can be bound.
    pub async fn bind(
        redirect: LoopbackRedirect,
        expected_state: String,
    ) -> Result<Self, AuthError> {
        Self::bind_with_origin(redirect, expected_state, None).await
    }

    /// Allow a provider's browser page to read its own loopback acknowledgement.
    /// State validation still applies to every callback.
    ///
    /// # Errors
    /// Fails if the local callback port cannot be bound.
    pub async fn bind_with_origin(
        redirect: LoopbackRedirect,
        expected_state: String,
        origin: Option<&'static str>,
    ) -> Result<Self, AuthError> {
        let listener = open_socket(redirect.ports).await?;
        let port = listener
            .local_addr()
            .map_err(|_| AuthError::Unavailable("Local sign-in callback unavailable".into()))?
            .port();
        let (sender, receiver) = oneshot::channel();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let shared = Arc::new(Shared {
            expected_state,
            sender: Mutex::new(Some(sender)),
        });
        let app = Router::new()
            .route(redirect.path, get(receive))
            .with_state(shared);
        let app = if let Some(origin) = origin {
            app.layer(
                tower_http::cors::CorsLayer::new()
                    .allow_origin(http::HeaderValue::from_static(origin))
                    .allow_methods([http::Method::GET])
                    .allow_private_network(true),
            )
        } else {
            app
        };
        // Browsers may resolve `localhost` to `::1`; serve it too when free.
        let v6 = if redirect.host == "localhost" {
            tokio::net::TcpListener::bind(("::1", port)).await.ok()
        } else {
            None
        };
        let (v6_shutdown_tx, v6_shutdown_rx) = oneshot::channel::<()>();
        if let Some(v6) = v6 {
            let app = app.clone();
            tokio::spawn(async move {
                let _ = axum::serve(v6, app)
                    .with_graceful_shutdown(async move {
                        let _ = tokio::time::timeout(CALLBACK_TIMEOUT, v6_shutdown_rx).await;
                    })
                    .await;
            });
        }
        tokio::spawn(async move {
            let _v6_shutdown = v6_shutdown_tx;
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = tokio::time::timeout(CALLBACK_TIMEOUT, shutdown_rx).await;
                })
                .await;
        });
        Ok(Self {
            redirect_uri: format!("http://{}:{port}{}", redirect.host, redirect.path),
            receiver,
            shutdown: Some(shutdown_tx),
        })
    }

    /// Redirect URI to register on the authorization request.
    #[must_use]
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Wait for the browser callback.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Declined`] when the attempt expires or the
    /// listener stops before a valid callback arrives.
    pub async fn wait(mut self, timeout: Duration) -> Result<CallbackParams, AuthError> {
        let receiver = &mut self.receiver;
        match tokio::time::timeout(timeout, receiver).await {
            Ok(Ok(params)) => Ok(params),
            Ok(Err(_)) => Err(AuthError::Declined("Sign-in callback closed".into())),
            Err(_) => Err(AuthError::Declined(
                "Sign-in expired before the browser returned; start again".into(),
            )),
        }
    }
}

/// Bind the first free port in `ports`, or any port when `ports` is empty.
async fn open_socket(ports: &[u16]) -> Result<tokio::net::TcpListener, AuthError> {
    if ports.is_empty() {
        return bind_port(0).await;
    }
    for port in ports {
        if let Ok(listener) = tokio::net::TcpListener::bind(("127.0.0.1", *port)).await {
            return Ok(listener);
        }
    }
    Err(AuthError::Unavailable(
        "The local sign-in port is in use. Use `/login chatgpt paste` instead.".into(),
    ))
}

async fn bind_port(port: u16) -> Result<tokio::net::TcpListener, AuthError> {
    tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|_| AuthError::Unavailable("Could not open the local sign-in callback".into()))
}

impl Drop for LoopbackListener {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
    }
}

async fn receive(
    State(shared): State<Arc<Shared>>,
    Query(params): Query<CallbackParams>,
) -> (StatusCode, Html<&'static str>) {
    if params.state != shared.expected_state {
        return (StatusCode::BAD_REQUEST, Html(BAD_PAGE));
    }
    let sender = shared.sender.lock().ok().and_then(|mut s| s.take());
    match sender.map(|s| s.send(params)) {
        Some(Ok(())) => (StatusCode::OK, Html(OK_PAGE)),
        _ => (StatusCode::BAD_REQUEST, Html(BAD_PAGE)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REDIRECT: LoopbackRedirect = LoopbackRedirect {
        host: "127.0.0.1",
        path: "/callback",
        ports: &[],
    };

    async fn get_status(url: &str) -> u16 {
        reqwest::get(url).await.unwrap().status().as_u16()
    }

    #[tokio::test]
    async fn accepts_matching_state_once() {
        let listener = LoopbackListener::bind(REDIRECT, "good".into())
            .await
            .unwrap();
        let base = listener.redirect_uri().to_string();
        assert!(base.starts_with("http://127.0.0.1:"));
        assert_eq!(get_status(&format!("{base}?state=bad&code=x")).await, 400);
        assert_eq!(
            get_status(&format!("{base}?state=good&code=abc")).await,
            200
        );
        assert_eq!(
            get_status(&format!("{base}?state=good&code=again")).await,
            400
        );
        let params = listener.wait(Duration::from_secs(5)).await.unwrap();
        assert_eq!(params.code.as_deref(), Some("abc"));
    }

    #[tokio::test]
    async fn grok_can_read_its_callback_and_preflight_without_consuming_state() {
        const ORIGIN: &str = "https://accounts.x.ai";
        let listener = LoopbackListener::bind_with_origin(REDIRECT, "state".into(), Some(ORIGIN))
            .await
            .unwrap();
        let url = listener.redirect_uri();
        let client = reqwest::Client::new();
        let preflight = client
            .request(reqwest::Method::OPTIONS, url)
            .header("origin", ORIGIN)
            .header("access-control-request-method", "GET")
            .header("access-control-request-private-network", "true")
            .send()
            .await
            .unwrap();
        assert!(preflight.status().is_success());
        assert_eq!(preflight.headers()["access-control-allow-origin"], ORIGIN);
        assert_eq!(
            preflight.headers()["access-control-allow-private-network"],
            "true"
        );
        let bad = client
            .get(format!("{url}?state=other&code=demo"))
            .header("origin", "https://other.example")
            .send()
            .await
            .unwrap();
        assert_eq!(bad.status(), 400);
        assert_ne!(
            bad.headers()["access-control-allow-origin"],
            "https://other.example"
        );
        let ack = client
            .get(format!("{url}?state=state&code=demo"))
            .header("origin", ORIGIN)
            .send()
            .await
            .unwrap();
        assert_eq!(ack.status(), 200);
        assert_eq!(ack.headers()["access-control-allow-origin"], ORIGIN);
        assert_eq!(
            listener
                .wait(Duration::from_secs(1))
                .await
                .unwrap()
                .code
                .as_deref(),
            Some("demo")
        );
    }

    #[tokio::test]
    async fn expires_without_callback() {
        let listener = LoopbackListener::bind(REDIRECT, "s".into()).await.unwrap();
        let err = listener.wait(Duration::from_millis(50)).await.unwrap_err();
        assert!(matches!(err, AuthError::Declined(_)));
    }

    #[tokio::test]
    async fn localhost_host_is_written_into_redirect() {
        let listener = LoopbackListener::bind(
            LoopbackRedirect {
                host: "localhost",
                path: "/cb",
                ports: &[],
            },
            "s".into(),
        )
        .await
        .unwrap();
        assert!(listener.redirect_uri().starts_with("http://localhost:"));
        assert!(listener.redirect_uri().ends_with("/cb"));
    }

    #[tokio::test]
    async fn fixed_port_falls_back_then_reports_when_all_are_taken() {
        let held = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let taken = held.local_addr().unwrap().port();
        let fallback: &'static [u16] = Box::leak(Box::new([taken, 0]));
        let listener = LoopbackListener::bind(
            LoopbackRedirect {
                host: "127.0.0.1",
                path: "/callback",
                ports: fallback,
            },
            "s".into(),
        )
        .await
        .unwrap();
        assert!(!listener.redirect_uri().contains(&format!(":{taken}/")));
        let busy: &'static [u16] = Box::leak(Box::new([taken]));
        let Err(err) = LoopbackListener::bind(
            LoopbackRedirect {
                host: "127.0.0.1",
                path: "/callback",
                ports: busy,
            },
            "s".into(),
        )
        .await
        else {
            panic!("expected the sign-in port to be busy");
        };
        assert!(err.to_string().contains("/login chatgpt paste"), "{err}");
    }
}
