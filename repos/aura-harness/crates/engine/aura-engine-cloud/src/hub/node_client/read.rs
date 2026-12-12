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
use crate::CloudResult;
use aura_core_types::ErrorChain;

impl NodeClient {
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
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(self.fail(op, failure_text(&self.node, status, &body)));
        }
        response
            .json::<T>()
            .await
            .map_err(|err| self.fail(op, ErrorChain(&err)))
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
        renewal.complete(BoxdToken::new("new"));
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
