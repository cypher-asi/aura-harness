//! The `/v1/cloud/launches` router, generic over [`Backend`]: aura-api
//! serves it with ZID callers, boxd and Postgres, and the client's tests
//! serve the very same router over the fakes (`crate::fake::FakeBackend`).
//!
//! Every answer is a [`LaunchView`] or an [`ErrorBody`] whose HTTP status
//! follows its `next` (`errors.md`), with the request id in the body and
//! one log line per request under `aura_api::launch`.

use crate::env::{Clock, Entropy};
use crate::phases::{self, Caller, Env, Failed, Prerequisites};
use crate::provider::Provider;
use crate::store::LaunchStore;
use crate::wire::messages::{self, RequestField};
use crate::wire::{
    AdvanceRequest, Capabilities, ClaimRequest, EnrollRequest, ErrorBody, LaunchFailure,
    LaunchView, LifecycleRequest, Phase, ReadyRequest, StartRequest,
};
use async_trait::async_trait;
use axum::extract::{Path, Request, State};
use axum::http::{header, request::Parts, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use std::sync::Arc;
use std::time::Instant;
use uuid::Uuid;

/// The largest request body read.
const MAX_BODY: usize = 64 * 1024;

/// What one request runs against, for its caller's tenant.
pub struct Session {
    pub caller: Caller,
    pub provider: Arc<dyn Provider>,
    pub store: Arc<dyn LaunchStore>,
    pub clock: Arc<dyn Clock>,
    pub entropy: Arc<dyn Entropy>,
}

/// Who is calling and what their launches run against.
#[async_trait]
pub trait Backend: Send + Sync + 'static {
    /// The caller of `parts` and their tenant's provider and store, or why
    /// they may not call (`SIGN_IN_REQUIRED`, `SERVICE_NOT_READY`).
    async fn session(&self, parts: &mut Parts) -> Result<Session, LaunchFailure>;
    /// What a start checks before anything is made.
    async fn prerequisites(&self, session: &Session) -> Prerequisites;
    /// A fresh id for this request, for its log line and its answer.
    fn request_id(&self) -> String;
}

/// The router, under `/v1/cloud/launches`.
pub fn router<B: Backend>(backend: Arc<B>) -> Router {
    Router::new()
        .route("/v1/cloud/launches/capabilities", get(capabilities))
        .route("/v1/cloud/launches", post(start::<B>))
        .route("/v1/cloud/launches/claim", post(claim::<B>))
        .route(
            "/v1/cloud/launches/{id}",
            get(view::<B>).delete(cancel::<B>),
        )
        .route("/v1/cloud/launches/{id}/advance", post(advance::<B>))
        .route("/v1/cloud/launches/{id}/ready", post(ready::<B>))
        .route("/v1/cloud/launches/{id}/enroll", post(enroll::<B>))
        .route("/v1/cloud/launches/{id}/sleep", post(sleep::<B>))
        .route("/v1/cloud/launches/{id}/wake", post(wake::<B>))
        .with_state(backend)
}

async fn capabilities() -> Response {
    private(StatusCode::OK, Json(Capabilities::current()))
}

#[derive(Debug, Clone, Copy)]
enum Action {
    Start,
    View,
    Advance,
    Ready,
    Enroll,
    Sleep,
    Wake,
    Claim,
    Cancel,
}

impl Action {
    const fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::View => "view",
            Self::Advance => "advance",
            Self::Ready => "ready",
            Self::Enroll => "enroll",
            Self::Sleep => "sleep",
            Self::Wake => "wake",
            Self::Claim => "claim",
            Self::Cancel => "cancel",
        }
    }
}

async fn start<B: Backend>(State(b): State<Arc<B>>, request: Request) -> Response {
    serve(b, Action::Start, None, request).await
}

async fn view<B: Backend>(
    State(b): State<Arc<B>>,
    Path(id): Path<Uuid>,
    request: Request,
) -> Response {
    serve(b, Action::View, Some(id), request).await
}

async fn advance<B: Backend>(
    State(b): State<Arc<B>>,
    Path(id): Path<Uuid>,
    request: Request,
) -> Response {
    serve(b, Action::Advance, Some(id), request).await
}

async fn ready<B: Backend>(
    State(b): State<Arc<B>>,
    Path(id): Path<Uuid>,
    request: Request,
) -> Response {
    serve(b, Action::Ready, Some(id), request).await
}

async fn enroll<B: Backend>(
    State(b): State<Arc<B>>,
    Path(id): Path<Uuid>,
    request: Request,
) -> Response {
    serve(b, Action::Enroll, Some(id), request).await
}

async fn sleep<B: Backend>(
    State(b): State<Arc<B>>,
    Path(id): Path<Uuid>,
    request: Request,
) -> Response {
    serve(b, Action::Sleep, Some(id), request).await
}

async fn wake<B: Backend>(
    State(b): State<Arc<B>>,
    Path(id): Path<Uuid>,
    request: Request,
) -> Response {
    serve(b, Action::Wake, Some(id), request).await
}

async fn claim<B: Backend>(State(b): State<Arc<B>>, request: Request) -> Response {
    serve(b, Action::Claim, None, request).await
}

async fn cancel<B: Backend>(
    State(b): State<Arc<B>>,
    Path(id): Path<Uuid>,
    request: Request,
) -> Response {
    serve(b, Action::Cancel, Some(id), request).await
}

async fn serve<B: Backend>(
    backend: Arc<B>,
    action: Action,
    id: Option<Uuid>,
    request: Request,
) -> Response {
    let started = Instant::now();
    let request_id = backend.request_id();
    let (mut parts, body) = request.into_parts();
    let result = async {
        let session = backend.session(&mut parts).await?;
        let bytes = axum::body::to_bytes(body, MAX_BODY)
            .await
            .map_err(|_| messages::request_invalid(RequestField::Body))?;
        run(&*backend, &session, action, id, &bytes, &request_id).await
    }
    .await;
    respond(result, action, id, &request_id, started)
}

async fn run<B: Backend>(
    backend: &B,
    session: &Session,
    action: Action,
    id: Option<Uuid>,
    body: &[u8],
    owner: &str,
) -> Result<LaunchView, Failed> {
    let env = Env {
        provider: &*session.provider,
        store: &*session.store,
        clock: &*session.clock,
        entropy: &*session.entropy,
    };
    let id = id.unwrap_or_default();
    match action {
        Action::Start => {
            let request: StartRequest = parse(body)?;
            let prerequisites = backend.prerequisites(session).await;
            phases::start(env, &session.caller, &prerequisites, &request).await
        }
        Action::View => phases::view(env, id).await,
        Action::Advance => {
            phases::advance(
                env,
                &session.caller,
                id,
                &parse::<AdvanceRequest>(body)?,
                owner,
            )
            .await
        }
        Action::Ready => phases::mark_ready(env, id, &parse::<ReadyRequest>(body)?, owner).await,
        Action::Enroll => phases::enroll(env, id, &parse::<EnrollRequest>(body)?, owner).await,
        Action::Sleep => phases::sleep(env, id, &parse::<LifecycleRequest>(body)?, owner).await,
        Action::Wake => {
            phases::wake(
                env,
                &session.caller,
                id,
                &parse::<LifecycleRequest>(body)?,
                owner,
            )
            .await
        }
        Action::Claim => phases::reclaim(env, &parse::<ClaimRequest>(body)?, owner).await,
        Action::Cancel => phases::cancel(env, id, owner).await,
    }
}

/// A request body of the expected shape; any other is the app and the API
/// out of step.
fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, Failed> {
    serde_json::from_slice(body)
        .map_err(|_| Failed::Launch(messages::request_invalid(RequestField::Body)))
}

fn respond(
    result: Result<LaunchView, Failed>,
    action: Action,
    id: Option<Uuid>,
    request_id: &str,
    started: Instant,
) -> Response {
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let action = action.name();
    let (status, failure) = match result {
        Ok(view) => {
            tracing::info!(target: "aura_api::launch", action, launch = %view.id, phase = %view.phase, state = ?view.state, request_id, duration_ms, "launch");
            return private(StatusCode::OK, Json(view));
        }
        Err(Failed::Launch(failure)) => (status_for(&failure), failure),
        Err(Failed::NotFound) => (StatusCode::NOT_FOUND, messages::launch_not_found()),
        Err(Failed::Store(error)) => {
            tracing::error!(target: "aura_api::launch", action, %error, request_id, "launch record");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                messages::record_unavailable(Phase::Unknown),
            )
        }
    };
    let mut failure = failure.with_request_id(request_id);
    if failure.launch.is_none() {
        failure.launch = id;
    }
    let launch = failure.launch.map(|l| l.to_string());
    tracing::warn!(target: "aura_api::launch", action, phase = %failure.phase, code = %failure.code, next = ?failure.next, cleanup = ?failure.cleanup, launch, request_id, duration_ms, "launch");
    let retry_after = failure.retry_after;
    let mut response = private(status, Json(ErrorBody { error: failure }));
    if let Some(secs) = retry_after {
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from(secs));
    }
    response
}

/// The status for a failure's `next`, as `errors.md` sets it.
fn status_for(failure: &LaunchFailure) -> StatusCode {
    StatusCode::from_u16(failure.http_status()).unwrap_or(StatusCode::CONFLICT)
}

fn private(status: StatusCode, body: impl IntoResponse) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], body).into_response()
}
