//! A JSON call to the node, sent once more when a renewal of its token
//! raced it (`docs/cloud-isolation.md` I6).
//!
//! The fleet claims a runner or a provider again while the hub calls it:
//! once the node takes the new claim, a call with the old token is
//! refused (401) until the hub swaps the new one in. Such a call waits for
//! the renewal under way and goes again, once, with the new token. A 401
//! with the token unchanged stands: the node's claim is gone or expired,
//! and the hub's supervision claims it again.

use reqwest::StatusCode;
use serde::de::DeserializeOwned;

use super::{failure_text, NodeClient};
use crate::{CloudError, CloudResult};
use aura_core_types::ErrorChain;

/// Startup record calls may carry private project or session data. Never
/// render their bodies or underlying transport/decoder errors, even for logs.
fn transfers_record(op: &str) -> bool {
    matches!(op, "head" | "import" | "session")
}

impl NodeClient {
    pub(super) async fn response_failure(
        &self,
        op: &'static str,
        response: reqwest::Response,
    ) -> CloudError {
        let status = response.status();
        if transfers_record(op) {
            if matches!(status.as_u16(), 502 | 503) {
                return self.fail(
                    op,
                    format!("boxd proxy returned {status} (node not reachable)"),
                );
            }
            let hint = match status.as_u16() {
                401 | 403 => "check the node claim and credentials",
                408 | 504 => "record transfer timed out; check node connectivity",
                _ => "check node health and build compatibility",
            };
            // Keep the status first for proxy retry classification.
            return self.fail(op, format!("{status}; {hint}"));
        }
        let body = response.text().await.unwrap_or_default();
        self.fail(op, failure_text(self.node(), status, &body))
    }

    pub(super) fn request_failure(&self, op: &'static str, err: &reqwest::Error) -> CloudError {
        if !transfers_record(op) {
            return self.fail(op, ErrorChain(err));
        }
        let hint = if err.is_timeout() {
            "record transfer timed out; check node connectivity"
        } else if err.is_decode() {
            "invalid record transfer response; check node build compatibility"
        } else {
            "record transfer failed; check node connectivity"
        };
        self.fail(op, hint)
    }

    /// Send `request`, an `op` call, with the node token, and read its
    /// JSON answer; a refusal a renewal explains is sent again once.
    pub(super) async fn read<T: DeserializeOwned>(
        &self,
        op: &'static str,
        request: reqwest::RequestBuilder,
    ) -> CloudResult<T> {
        if let Some(route) = &self.exec {
            return self.read_over_exec(route, op, request).await;
        }
        let again = request.try_clone();
        let sent = self.token.current();
        let mut response = self
            .send_through(op, request.bearer_auth(sent.expose()))
            .await?;
        if response.status() == StatusCode::UNAUTHORIZED {
            if let Some(again) = again {
                if let Some(renewed) = self.token.renewed_from(&sent).await {
                    tracing::debug!(
                        node = self.node(),
                        op,
                        "the node token was renewed during the call; sending it again"
                    );
                    response = self
                        .send_through(op, again.bearer_auth(renewed.expose()))
                        .await?;
                }
            }
        }
        if !response.status().is_success() {
            return Err(self.response_failure(op, response).await);
        }
        response
            .json::<T>()
            .await
            .map_err(|err| self.request_failure(op, &err))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::NodeToken;
    use aura_config::BoxdToken;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A node whose `POST /v1/run/r1/stop` opens only to `accepted`,
    /// counting calls.
    async fn node_opening_to(accepted: &'static str) -> (String, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let app = axum::Router::new().route(
            "/v1/run/r1/stop",
            axum::routing::post(move |headers: axum::http::HeaderMap| {
                let counted = Arc::clone(&counted);
                async move {
                    counted.fetch_add(1, Ordering::SeqCst);
                    let bearer = headers
                        .get(axum::http::header::AUTHORIZATION)
                        .and_then(|value| value.to_str().ok());
                    if bearer == Some(&format!("Bearer {accepted}")) {
                        Ok(axum::Json(serde_json::json!({})))
                    } else {
                        Err(axum::http::StatusCode::UNAUTHORIZED)
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        tokio::spawn(async move { axum::serve(listener, app).await });
        (base, calls)
    }

    #[tokio::test]
    async fn managed_record_errors_keep_status_and_action_without_private_details() {
        use axum::routing::post;
        let app = axum::Router::new()
            .route(
                "/refused",
                post(|| async { (StatusCode::FORBIDDEN, "private-body") }),
            )
            .route(
                "/proxy",
                post(|| async { (StatusCode::GATEWAY_TIMEOUT, "<html>private-body") }),
            )
            .route("/invalid", post(|| async { r#""private-body""# }))
            .route("/stall", post(std::future::pending::<&'static str>));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await });
        let client = NodeClient::new("node", &base, BoxdToken::new("token"));
        for (op, path, expected) in [
            ("head", "refused", "403"),
            ("import", "proxy", "504"),
            ("session", "invalid", "build compatibility"),
            ("import", "stall", "timed out"),
        ] {
            let mut request = client.http.post(format!("{base}/{path}?private-query"));
            if path == "stall" {
                request = request.timeout(std::time::Duration::from_millis(50));
            }
            let err = client
                .read::<u64>(op, request)
                .await
                .unwrap_err()
                .to_string();
            assert!(err.contains(expected) && err.contains(op), "{err}");
            for private in ["private-body", "private-query", "127.0.0.1"] {
                assert!(!err.contains(private), "{err}");
            }
        }
        server.abort();
    }

    #[tokio::test]
    async fn a_call_refused_during_a_renewal_goes_again_with_the_new_token() {
        let (base, calls) = node_opening_to("new").await;
        let token = NodeToken::new(BoxdToken::new("old"));
        let client = NodeClient::renewable("aura-queue-8ca31cee", base, token.clone());
        // The node took the new claim; the hub hasn't swapped its token yet.
        let renewal = token.renewal().await;
        let call = tokio::spawn(async move { client.stop_run("r1").await });
        while calls.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
        renewal.took(BoxdToken::new("new"));
        let answer = call.await.expect("joined");
        assert!(answer.is_ok(), "{answer:?}");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "refused once, then sent again"
        );
    }

    #[tokio::test]
    async fn a_refusal_with_the_token_unchanged_stands() {
        let (base, calls) = node_opening_to("other").await;
        let client = NodeClient::new("aura-queue-8ca31cee", base, BoxdToken::new("old"));
        let error = client.stop_run("r1").await.expect_err("refused");
        assert!(error.to_string().contains("401"), "{error}");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "not sent again");
    }
}
