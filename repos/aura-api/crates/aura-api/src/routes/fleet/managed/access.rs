//! Authenticate devices and cloud hubs separately. Both use the same
//! repository selection, signed receipt, process and live lease checks.
use super::{private, select, AppState, Error, Reason, Request};
use crate::auth::Caller;
use crate::hub_auth::{scopes, HubCaller};
use crate::routes::{cloud_hub::configured, delegation};
use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, Uri},
    response::Response,
};

enum Authority<'a> {
    Device(&'a Caller),
    Hub(&'a HubCaller),
}

pub(in crate::routes) async fn follow(
    State(state): State<AppState>,
    caller: HubCaller,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    execute(&state, Authority::Hub(&caller), &uri, &headers, &body)
        .await
        .inspect_err(|error| log_refusal(&headers, error))
}

pub(in crate::routes::fleet) async fn handle(
    State(state): State<AppState>,
    caller: Caller,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    execute(&state, Authority::Device(&caller), &uri, &headers, &body)
        .await
        .inspect_err(|error| log_refusal(&headers, error))
}

pub(super) fn trace(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all("x-aura-runner-trace").iter();
    let value = values.next()?.to_str().ok()?;
    (values.next().is_none()
        && value.len() == 32
        && value.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')))
    .then_some(value)
}

pub(super) fn log_refusal(headers: &HeaderMap, error: &Error) {
    if let Error::Managed(reason) = error {
        tracing::warn!(parent: None, reason = reason.code(), runner_trace = trace(headers), "managed runner refused");
    }
}

async fn execute(
    state: &AppState,
    authority: Authority<'_>,
    uri: &Uri,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<Response, Error> {
    let request: Request =
        serde_json::from_slice(body).map_err(|_| Error::Managed(Reason::Request))?;
    request
        .validate()
        .map_err(|e| Reason::Request.classify(e))?;
    if uri.query().is_some() {
        return Err(Error::Managed(Reason::Request));
    }
    if headers.get_all(header::AUTHORIZATION).iter().count() != 1 {
        return Err(Error::Managed(Reason::Session));
    }
    let (user, bound) = match authority {
        Authority::Hub(hub) => {
            if headers.get_all("dpop").iter().count() != 1
                || !matches!(
                    request.action.as_str(),
                    "probe" | "page" | "entries" | "log"
                )
            {
                return Err(Error::Managed(Reason::Request));
            }
            delegation::authorize(state, configured(state)?, hub, scopes::RUNNER_FOLLOW).await?;
            (&hub.user, Some(hub.tenant))
        }
        Authority::Device(caller) => {
            if caller
                .session_id
                .as_deref()
                .is_none_or(|id| id.trim().is_empty())
            {
                return Err(Error::Managed(Reason::Session));
            }
            if matches!(
                request.action.as_str(),
                "prepare" | "stage" | "release-if-drained" | "drain"
            ) && !caller.is_fresh()
            {
                return Err(Error::NotFresh);
            }
            (&caller.user, None)
        }
    };
    let mut selection = select(state, user, bound, request).await?;
    selection.runner_trace = trace(headers);
    let answer = selection.run().await?;
    Ok(private(&answer))
}
