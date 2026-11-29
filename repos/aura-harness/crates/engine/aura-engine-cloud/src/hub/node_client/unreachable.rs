//! A node boxd's proxy can't reach: right after its node restarted (an
//! update), or while its machine comes back.
//!
//! # Invariant
//!
//! The proxy's own answer, an HTML page with a 502, 503 or 504, is never
//! shown: it reads as `boxd proxy returned 502 Bad Gateway (node not
//! reachable)`, the page cut short in the log only. Such a call waits for
//! the node to answer `/health` and is tried again, a few times with a
//! growing delay ([`RETRIES`]). A 502 or 503 means the proxy reached no
//! node, so any call is safe to send again; a 504 may have reached it, so
//! only a read (`GET`) is. A turn's prompt is only sent once its run
//! started, so a run started again never runs the turn twice.

use std::time::Duration;

use super::NodeClient;
use crate::{CloudError, CloudResult};
use aura_core_types::ErrorChain;
use reqwest::{Method, StatusCode};

/// Before what an unreachable node's error says.
const PROXY: &str = "boxd proxy returned ";

/// The waits before each new try of a call boxd's proxy couldn't deliver.
#[cfg(not(test))]
const RETRIES: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(16),
];
#[cfg(test)]
const RETRIES: [Duration; 4] = [Duration::from_millis(5); 4];

/// How often `/health` is asked while waiting for the node.
#[cfg(not(test))]
const HEALTH_POLL: Duration = Duration::from_millis(500);
#[cfg(test)]
const HEALTH_POLL: Duration = Duration::from_millis(1);

/// Longest a node that was just restarted is waited for.
#[cfg(not(test))]
pub const READY_TIMEOUT: Duration = Duration::from_secs(60);
#[cfg(test)]
pub const READY_TIMEOUT: Duration = Duration::from_millis(200);

/// Longest of a non-HTML error body kept in a message.
const BODY_CHARS: usize = 300;

/// What a failed answer `status` with `body` says, for the chat: never an
/// HTML page, which the proxy sends; that is logged, cut short.
pub(crate) fn failure_text(node: &str, status: StatusCode, body: &str) -> String {
    if is_html(body) {
        let cut: String = body.chars().take(BODY_CHARS).collect();
        tracing::debug!(%node, %status, body = %cut, "boxd proxy answered for the node");
        let why = if is_unreachable_status(status) {
            "node not reachable"
        } else {
            "an HTML page, not the node's answer"
        };
        return format!("{PROXY}{status} ({why})");
    }
    let body: String = body.trim().chars().take(BODY_CHARS).collect();
    if body.is_empty() {
        status.to_string()
    } else {
        format!("{status}: {body}")
    }
}

/// Whether `body` is an HTML page rather than an API's answer.
fn is_html(body: &str) -> bool {
    let head: String = body
        .trim_start()
        .chars()
        .take(64)
        .collect::<String>()
        .to_lowercase();
    head.starts_with("<!doctype html") || head.starts_with("<html")
}

/// Whether `status` is the proxy's own: no node behind it answered.
const fn is_unreachable_status(status: StatusCode) -> bool {
    matches!(status.as_u16(), 502..=504)
}

/// Whether `err` is a call boxd's proxy couldn't deliver to its node.
#[must_use]
pub fn is_unreachable(err: &CloudError) -> bool {
    match err {
        CloudError::Node { message, .. } => {
            message.starts_with(PROXY)
                || ["502 ", "503 ", "504 "]
                    .iter()
                    .any(|code| message.starts_with(code))
        }
        _ => false,
    }
}

/// Whether `err`, from a `method` call, may be sent again: a 504 may have
/// reached the node, so only a read is.
fn may_retry(err: &CloudError, method: &Method) -> bool {
    let CloudError::Node { message, .. } = err else {
        return false;
    };
    let timed_out = message.contains("504");
    is_unreachable(err) && (!timed_out || *method == Method::GET)
}

impl NodeClient {
    /// Wait until the node answers `/health` through boxd's proxy, for up
    /// to `limit`. Returns whether it did.
    pub async fn wait_ready(&self, limit: Duration) -> bool {
        let until = tokio::time::Instant::now() + limit;
        loop {
            if self.healthy().await {
                return true;
            }
            if tokio::time::Instant::now() >= until {
                return false;
            }
            tokio::time::sleep(HEALTH_POLL).await;
        }
    }

    /// Send `request`, a `op` call; when boxd's proxy couldn't deliver it,
    /// wait for the node and send it again ([`RETRIES`]). The answer, or
    /// why it failed, without any HTML.
    pub(super) async fn send_through(
        &self,
        op: &'static str,
        request: reqwest::RequestBuilder,
    ) -> CloudResult<reqwest::Response> {
        let method = request
            .try_clone()
            .and_then(|r| r.build().ok())
            .map_or(Method::POST, |r| r.method().clone());
        let mut tries = RETRIES.iter();
        let mut next = Some(request);
        loop {
            let Some(request) = next.take() else {
                unreachable!("a request is kept for each try")
            };
            let again = request.try_clone();
            let failed = match request.send().await {
                Ok(response) if response.status().is_success() => return Ok(response),
                Ok(response) if !is_unreachable_status(response.status()) => return Ok(response),
                Ok(response) => {
                    let status = response.status();
                    let body = response.text().await.unwrap_or_default();
                    self.fail(op, failure_text(self.node(), status, &body))
                }
                Err(err) => return Err(self.fail(op, ErrorChain(&err))),
            };
            let (Some(again), true, Some(wait)) =
                (again, may_retry(&failed, &method), tries.next())
            else {
                return Err(failed);
            };
            tracing::info!(node = self.node(), op, error = %failed, "boxd couldn't reach the node; waiting for it");
            self.wait_ready(*wait).await;
            next = Some(again);
        }
    }
}

#[cfg(test)]
mod tests;
