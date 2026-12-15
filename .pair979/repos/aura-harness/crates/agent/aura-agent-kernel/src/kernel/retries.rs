//! The retries a provider makes inside one model call, kept for the
//! record of a call that fails, and the record's account of that failure.

use aura_model::{ErrorReport, ReasonerError, RetryInfo, RetryObserver, DEBUG_RETRY_OBSERVER};
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The retries a provider announced during one call.
#[derive(Clone, Default)]
pub(super) struct Retries(Arc<Mutex<Seen>>);

#[derive(Default)]
struct Seen {
    count: u32,
    last: Option<RetryInfo>,
    /// The plan's zOS twin that served the call, when it fell back
    twin: Option<String>,
}

impl Retries {
    /// Run `call` keeping count of its provider's retries. Each still
    /// reaches the observer the caller set, if any.
    pub(super) async fn watch<F: Future>(&self, call: F) -> F::Output {
        let outer = DEBUG_RETRY_OBSERVER.try_with(Arc::clone).ok();
        let seen = Arc::clone(&self.0);
        let observer: RetryObserver = Arc::new(move |info: RetryInfo| {
            {
                let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
                match &info.plan_fallback {
                    // A call served by its plan's zOS twin is no retry,
                    // but it was billed to zOS under the twin's id.
                    Some(notice) if !notice.restored => seen.twin = Some(notice.twin.clone()),
                    Some(_) => {}
                    // Nor is one served by another of the plan's accounts.
                    None if info.plan_switch.is_some() => {}
                    None => {
                        seen.count = seen.count.saturating_add(1);
                        seen.last = Some(info.clone());
                    }
                }
            }
            if let Some(outer) = &outer {
                outer(info);
            }
        });
        DEBUG_RETRY_OBSERVER.scope(observer, call).await
    }

    /// The model id the call's record names as its route: the plan's zOS
    /// twin when the plan-limit fallback served it there, else `asked`,
    /// the id the request named. The route decides who paid for the
    /// call and how it is priced, so a twin's tokens are counted as
    /// aura-gateway (zOS) usage rather than the Claude plan's.
    pub(super) fn route(&self, asked: &str) -> String {
        self.seen()
            .twin
            .clone()
            .unwrap_or_else(|| asked.to_string())
    }

    /// How many attempts the call made, its retries included.
    fn attempts(&self) -> u32 {
        self.seen().count.saturating_add(1)
    }

    fn last(&self) -> Option<RetryInfo> {
        self.seen().last.clone()
    }

    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the record of a failed call says of its failure.
pub(super) struct Failed {
    /// The error as it was raised, kept under `error`
    pub(super) error: String,
    /// The error laid out, under `error_detail`
    pub(super) detail: ErrorReport,
    /// Attempts made, retries included
    pub(super) attempts: u32,
    /// How long the call took, in milliseconds
    pub(super) duration_ms: u64,
}

impl Failed {
    /// A call that failed with `err`.
    pub(super) fn with(err: &ReasonerError, retries: &Retries, started: Instant) -> Self {
        Self {
            error: err.to_string(),
            detail: err.report(),
            attempts: retries.attempts(),
            duration_ms: super::stream::elapsed_ms(started),
        }
    }

    /// A call to `provider` that got no answer within `timeout_ms`.
    pub(super) fn timed_out(
        provider: &str,
        timeout_ms: u64,
        retries: &Retries,
        started: Instant,
    ) -> Self {
        let last = retries.last();
        Self {
            error: format!("{provider} did not respond within {timeout_ms}ms"),
            detail: ErrorReport::timed_out(Duration::from_millis(timeout_ms), last.as_ref()),
            attempts: retries.attempts(),
            duration_ms: super::stream::elapsed_ms(started),
        }
    }

    /// Add the failure to a `Reasoning` payload.
    pub(super) fn write_to(&self, payload: &mut serde_json::Value) {
        payload["error"] = serde_json::Value::from(self.error.as_str());
        if let Ok(detail) = serde_json::to_value(&self.detail) {
            payload["error_detail"] = detail;
        }
        payload["attempts"] = serde_json::Value::from(self.attempts);
        payload["duration_ms"] = serde_json::Value::from(self.duration_ms);
    }
}
