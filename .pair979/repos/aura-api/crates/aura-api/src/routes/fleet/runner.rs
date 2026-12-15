//! q1669 reconnect: only the issue endpoint accepts device credentials.
use super::{
    binding, configured, private, verify, AppState, Caller, Error, Slots, VmStatus, LABEL_ROLE,
    ROLE_QUEUE_RUNNER,
};
use crate::{
    auth::ZosUserId,
    runner::{Binding, Command, Enqueue, Queue},
};
use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, Method, Uri},
    response::Response,
    routing::{get, post},
    Router,
};
use serde_json::json;
use std::collections::BTreeMap;

pub(in crate::routes) fn routes() -> Router<AppState> {
    Router::new()
        .route("/managed", post(super::managed::handle))
        .route("/renew", post(super::managed::renew))
        .route("/reconnect", post(reconnect))
        .route("/v1/queue/page", get(relay))
        .route("/v1/queue/entries", post(relay))
        .route("/v1/queue/act", post(relay))
        .route("/v1/queue/log", post(relay))
}

async fn enrolled(
    state: &AppState,
    user: ZosUserId,
    session: String,
    queue: Queue,
) -> Result<Binding, Error> {
    let hubs = configured(state)?;
    let catalog = hubs.slots.as_ref().ok_or(Error::Fleet)?;
    let roster: BTreeMap<String, Slots> =
        serde_json::from_str(catalog.expose()).map_err(|_| Error::Fleet)?;
    let labels = roster
        .get(user.as_str())
        .and_then(|slots| slots.get(&queue.name))
        .ok_or(Error::Fleet)?;
    if labels.get(LABEL_ROLE).map(String::as_str) != Some(ROLE_QUEUE_RUNNER) {
        return Err(Error::Fleet);
    }
    // Never provision a missing tenant as a side effect of recovery.
    let tenant = state.accounts.find(&user).await?.ok_or(Error::Fleet)?;
    let slot = binding(&queue.name, labels, &tenant.user_id.to_string())?;
    let machine = hubs
        .boxd
        .get(&queue.name)
        .await
        .map_err(|_| Error::Fleet)?
        .ok_or(Error::Fleet)?;
    verify(&machine, &slot)?;
    if machine.status != VmStatus::Running {
        return Err(Error::Fleet);
    }
    Ok(Binding {
        user,
        session,
        tenant,
        queue,
        machine,
    })
}

async fn reconnect(
    State(state): State<AppState>,
    caller: Caller,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    if !caller.is_fresh() {
        return Err(Error::NotFresh);
    }
    let runner = state.runner.as_ref().ok_or(Error::Fleet)?;
    let session = caller
        .session_id
        .filter(|s| !s.trim().is_empty())
        .ok_or(Error::Fleet)?;
    let queue: Queue = serde_json::from_slice(&body).map_err(|_| Error::Fleet)?;
    if !queue.valid()
        || uri.query().is_some()
        || headers.get_all(header::AUTHORIZATION).iter().count() != 1
    {
        return Err(Error::Fleet);
    }
    let selected = enrolled(&state, caller.user, session, queue).await?;
    let (grant, token) = runner.issue(&selected).await.ok_or(Error::Fleet)?;
    Ok(private(&json!({
        "scope":"queue-incumbent-v1", "identity_id":selected.user.as_str(),
        "tenant_user_id":selected.tenant.user_id.to_string(), "machine":super::view(&selected.machine),
        "instance_id":grant.evidence.instance_id,"repository":selected.queue.repository,
        "repository_id":selected.queue.repository_id,"target":selected.queue.target,
        "lease":grant.evidence.git_lease,"expires_at":grant.expires_at,"token":token
    })))
}

fn parse(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    match (method, uri.path(), uri.query()) {
        (&Method::GET, "/v1/queue/page", Some(query)) if body.is_empty() => {
            let finished = query.strip_prefix("finished=")?.parse().ok()?;
            Some(Command::Page { finished })
        }
        (&Method::POST, "/v1/queue/entries", None) => {
            let request: Enqueue = serde_json::from_slice(body).ok()?;
            let push = &request.push;
            if push.remote.as_deref().is_some_and(|r| r != "origin")
                || push.branch.trim().is_empty()
                || push.head.trim().is_empty()
            {
                return None;
            }
            Some(Command::Enqueue(request))
        }
        (&Method::POST, "/v1/queue/act", None) => {
            serde_json::from_slice(body).ok().map(Command::Act)
        }
        (&Method::POST, "/v1/queue/log", None) => {
            serde_json::from_slice(body).ok().map(Command::Log)
        }
        _ => None,
    }
}

async fn relay(
    State(state): State<AppState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    let runner = state.runner.as_ref().ok_or(Error::Fleet)?;
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let token = values
        .next()
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or(Error::Fleet)?;
    if values.next().is_some() {
        return Err(Error::Fleet);
    }
    let grant = runner.lookup(token).await.ok_or(Error::Fleet)?;
    let command = parse(&method, &uri, &body).ok_or(Error::Fleet)?;
    let bound = grant.evidence.binding;
    let current = enrolled(&state, bound.user, bound.session, bound.queue).await?;
    let result = runner
        .dispatch(token, &current, command)
        .await
        .ok_or(Error::Fleet)?;
    Ok(private(&result))
}
