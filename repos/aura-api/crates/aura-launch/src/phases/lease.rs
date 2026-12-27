//! Every mutation runs against the row returned by the lease acquisition.
//! A prior read may be useful for lookup, but never authorizes an action.
use super::{view, Env, Failed, LEASE_MS};
use crate::record::Launch;
use crate::wire::{messages, LaunchView, Phase};
use std::future::Future;
use uuid::Uuid;

/// The callback owns the current row. A sweep must still meet its cutoff
/// at acquisition. Store errors inside the callback release the lease too.
pub(super) async fn with_lease<T>(
    env: Env<'_>,
    id: Uuid,
    owner: &str,
    before_ms: Option<i64>,
    action: impl FnOnce(Launch) -> T,
) -> Result<Option<LaunchView>, Failed>
where
    T: Future<Output = Result<LaunchView, Failed>>,
{
    let now = env.clock.now_ms();
    let Some(held) = env
        .store
        .lease_if_idle(id, owner, now, now + LEASE_MS, before_ms)
        .await?
    else {
        return Ok(None);
    };
    // A slow store must not let a late request start a provider mutation
    // after ownership could have passed to another request.
    let result = if env.clock.now_ms() - now >= super::START_WITHIN_MS {
        Err(messages::record_unavailable(held.phase)
            .for_launch(id)
            .into())
    } else {
        action(held).await
    };
    if let Err(error) = env.store.release_lease(id, owner).await {
        // The row is committed. Expiry is the fallback if release failed.
        tracing::warn!(target: "aura_api::launch", %id, ?error, "launch lease release failed");
    }
    result.map(Some)
}

/// Pollable operations return the current state while another request runs.
pub(super) async fn operate<T>(
    env: Env<'_>,
    id: Uuid,
    owner: &str,
    action: impl FnOnce(Launch) -> T,
) -> Result<LaunchView, Failed>
where
    T: Future<Output = Result<LaunchView, Failed>>,
{
    match with_lease(env, id, owner, None, action).await? {
        Some(result) => Ok(result),
        None => view(env, id).await,
    }
}

/// A one-shot mutation cannot return a concurrent writer's old state as
/// proof. For example, a wake must not see "ready" while a sleep is already
/// taking effect at the provider but has yet to commit its result.
pub(super) async fn exclusive<T>(
    env: Env<'_>,
    id: Uuid,
    owner: &str,
    phase: Phase,
    action: impl FnOnce(Launch) -> T,
) -> Result<LaunchView, Failed>
where
    T: Future<Output = Result<LaunchView, Failed>>,
{
    if let Some(result) = with_lease(env, id, owner, None, action).await? {
        return Ok(result);
    }
    if view(env, id).await?.state.is_terminal() {
        return Err(Failed::NotFound);
    }
    Err(messages::record_unavailable(phase).for_launch(id).into())
}

/// A successful response to a mutation must never attest an uncommitted
/// result. In particular an older claim cannot confirm a new node token.
pub(super) async fn commit(
    env: Env<'_>,
    expected: Phase,
    owner: &str,
    next: &Launch,
    retry_after: Option<u32>,
) -> Result<LaunchView, Failed> {
    if env
        .store
        .swap(expected, owner, env.clock.now_ms(), next)
        .await?
    {
        Ok(next.view(retry_after))
    } else {
        Err(messages::record_unavailable(expected)
            .for_launch(next.id)
            .into())
    }
}
