//! The plan-limit fallback of [`RoutedProvider`] ([`crate::plan_fallback`]).
//!
//! ## Invariants
//!
//! - A call falls back only after its plan answered with
//!   [`ReasonerError::LimitReached`], and only once: the twin's own error
//!   is the call's.
//! - While the plan's limit has not reset (`now < until`), opted-in calls
//!   go straight to the twin; the plan is not asked again.
//! - The window opens only once the twin answered, and closes on the
//!   first plan call that works after `until`.
//! - The lock on the window is never held across a call.

use super::RoutedProvider;
use crate::plan_fallback::{PlanFallbackNotice, REASON_FALLBACK, REASON_RESTORED};
use crate::{
    emit_retry, LimitReached, ModelName, ModelProvider, ModelRequest, ModelResponse, ReasonerError,
    ResponseEventStream, RetryInfo, StreamEventStream,
};
use futures_util::future::BoxFuture;
use std::sync::PoisonError;
use tracing::{info, warn};

/// How long the twin serves when the plan said nothing of its reset.
const UNKNOWN_RESET_SECS: u64 = 15 * 60;

/// The shortest the twin serves, so a reset given as now is not asked
/// for again at once.
const MIN_WINDOW_SECS: u64 = 60;

/// Sends a request to a provider, by one of its three calls.
pub(super) type Sender<T> =
    for<'a> fn(&'a dyn ModelProvider, ModelRequest) -> BoxFuture<'a, Result<T, ReasonerError>>;

pub(super) fn send_complete(
    provider: &dyn ModelProvider,
    request: ModelRequest,
) -> BoxFuture<'_, Result<ModelResponse, ReasonerError>> {
    provider.complete(request)
}

pub(super) fn send_streaming(
    provider: &dyn ModelProvider,
    request: ModelRequest,
) -> BoxFuture<'_, Result<StreamEventStream, ReasonerError>> {
    provider.complete_streaming(request)
}

pub(super) fn send_response_stream(
    provider: &dyn ModelProvider,
    request: ModelRequest,
) -> BoxFuture<'_, Result<ResponseEventStream, ReasonerError>> {
    provider.complete_response_stream(request)
}

/// Send `request`, a `claude/*` call opted into the fallback, to its plan
/// or to `twin`, as the window says.
pub(super) async fn run<T: Send>(
    routed: &RoutedProvider,
    request: ModelRequest,
    twin: String,
    send: Sender<T>,
) -> Result<T, ReasonerError> {
    let now = (routed.clock)();
    let open = window(routed);
    if let Some(until) = open.filter(|until| now < *until) {
        return on_twin(routed, request, &twin, until, send).await;
    }
    let (provider, plan_request) = routed.route(request.clone())?;
    match send(provider, plan_request).await {
        Ok(out) => {
            if open.is_some() {
                back_on_plan(routed, &request, &twin);
            }
            Ok(out)
        }
        Err(ReasonerError::LimitReached(limit)) => {
            let until = reset_of(&limit, now);
            info!(
                model = %request.model,
                %twin,
                until,
                "Claude plan limit reached; retrying on the zOS twin"
            );
            let out = on_twin(routed, request, &twin, until, send).await?;
            *routed
                .fallback_until
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(until);
            Ok(out)
        }
        Err(other) => Err(other),
    }
}

/// When the window is open till, if it is.
fn window(routed: &RoutedProvider) -> Option<u64> {
    *routed
        .fallback_until
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Close the window after a plan call worked, telling the caller when
/// this call closed it.
fn back_on_plan(routed: &RoutedProvider, request: &ModelRequest, twin: &str) {
    let closed = routed
        .fallback_until
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(until) = closed {
        info!(model = %request.model, "Claude plan limit reset; back on the plan");
        notify(
            REASON_RESTORED,
            PlanFallbackNotice {
                model: request.model.to_string(),
                twin: twin.to_string(),
                until,
                restored: true,
            },
        );
    }
}

/// Send `request` to `twin` on the router, with its conversation and the
/// zOS sign-in, and tell the caller once it answered.
async fn on_twin<T: Send>(
    routed: &RoutedProvider,
    mut request: ModelRequest,
    twin: &str,
    until: u64,
    send: Sender<T>,
) -> Result<T, ReasonerError> {
    let model = request.model.to_string();
    request.model = ModelName::from(twin.to_string());
    let out = send(routed.router.as_ref(), request).await;
    match &out {
        Ok(_) => notify(
            REASON_FALLBACK,
            PlanFallbackNotice {
                model,
                twin: twin.to_string(),
                until,
                restored: false,
            },
        ),
        Err(error) => warn!(%model, %twin, %error, "The zOS twin failed too"),
    }
    out
}

/// When the plan's limit resets as `limit` says, as of `now`: its reset
/// time, else `now` plus its wait, else a guess; never sooner than a
/// minute.
fn reset_of(limit: &LimitReached, now: u64) -> u64 {
    let said = limit
        .resets_at
        .or_else(|| limit.wait.map(|wait| now.saturating_add(wait.as_secs())))
        .unwrap_or_else(|| now.saturating_add(UNKNOWN_RESET_SECS));
    said.max(now.saturating_add(MIN_WINDOW_SECS))
}

fn notify(reason: &str, notice: PlanFallbackNotice) {
    emit_retry(RetryInfo {
        reason: reason.to_string(),
        attempt: 1,
        wait_ms: 0,
        provider: "aura-router".to_string(),
        model: notice.twin.clone(),
        status: None,
        message: None,
        plan_fallback: Some(notice),
    });
}
