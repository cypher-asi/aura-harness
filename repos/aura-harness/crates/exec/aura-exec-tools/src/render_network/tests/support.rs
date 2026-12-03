//! The session, fake and helpers shared by the tests.

use crate::render_network::fake::FakeRender;
use crate::render_network::transfer::{
    FixedSpace, MemoryMover, TransferCaps, TransferLimits, TransferParts, TransferTimes, Transfers,
};
use crate::render_network::{
    AccessToken, FixedClock, Job, JobState, RenderApi, RenderOp, RenderSession, SpendLedger,
    SpendLimits,
};
use chrono::{TimeZone, Utc};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// The token the fake expects; tests check it never leaks.
pub(super) const TOKEN: &str = "rndr_test_token_0123456789abcdef";

/// The agent calling.
pub(super) const AGENT: &str = "a1b2c3";

/// 2 December 2026, noon UTC.
pub(super) fn clock() -> Arc<FixedClock> {
    Arc::new(FixedClock(
        Utc.with_ymd_and_hms(2026, 12, 2, 12, 0, 0).unwrap(),
    ))
}

/// Default limits with an OctaneBench score of 1000 and rates of 0.1
/// credits per OB-hour, so a frame of 36 seconds costs 1 credit.
pub(super) fn limits() -> SpendLimits {
    SpendLimits {
        ob_score: Some(1000.0),
        economy_rate: Some(0.1),
        priority_rate: Some(0.2),
        ..SpendLimits::default()
    }
}

pub(super) fn session_with(
    api: Arc<dyn RenderApi>,
    limits: SpendLimits,
    ledger: Arc<SpendLedger>,
) -> RenderSession {
    RenderSession {
        api,
        ledger,
        limits,
        token: AccessToken::new(TOKEN).unwrap(),
        agent: AGENT.to_string(),
        workspace: None,
        from_cloud: false,
        transfers: transfers(Arc::new(MemoryMover::new()), None),
        transfer_limits: TransferLimits::default(),
    }
}

/// Times short enough for tests: retries wait a millisecond.
pub(super) fn fast_times() -> TransferTimes {
    TransferTimes {
        chunk: Duration::from_secs(5),
        retries: 3,
        backoff: Duration::from_millis(1),
        file: Duration::from_secs(5),
        stall: Duration::from_millis(300),
    }
}

/// Transfers through `mover`, with `free` bytes on disk (`None`:
/// unknown) and the default caps.
pub(super) fn transfers(mover: Arc<MemoryMover>, free: Option<u64>) -> Arc<Transfers> {
    Arc::new(Transfers::with_parts(TransferParts {
        mover,
        disk: Arc::new(FixedSpace(free)),
        times: fast_times(),
        caps: TransferCaps::default(),
    }))
}

/// A session on `fake` with [`limits`] and an empty ledger in memory.
pub(super) fn session(fake: &Arc<FakeRender>) -> RenderSession {
    let ledger = Arc::new(SpendLedger::in_memory(clock()));
    session_with(Arc::clone(fake) as Arc<dyn RenderApi>, limits(), ledger)
}

/// A fake accepting [`TOKEN`].
pub(super) fn fake() -> Arc<FakeRender> {
    Arc::new(FakeRender::new(TOKEN))
}

/// Run `op`: its answer or error text, checked to hold no part of the
/// token.
pub(super) async fn call(
    session: &RenderSession,
    op: RenderOp,
    args: Value,
) -> Result<Value, String> {
    let result = session.call(op, &args).await;
    let text = match &result {
        Ok(value) => value.to_string(),
        Err(error) => format!("{error} {error:?}"),
    };
    assert!(!text.contains(&TOKEN[5..]), "the token leaked into: {text}");
    result.map_err(|error| error.to_string())
}

pub(super) async fn call_ok(session: &RenderSession, op: RenderOp, args: Value) -> Value {
    call(session, op, args)
        .await
        .unwrap_or_else(|error| panic!("{} failed: {error}", op.name()))
}

pub(super) async fn call_err(session: &RenderSession, op: RenderOp, args: Value) -> String {
    match call(session, op, args).await {
        Ok(value) => panic!("{} should have failed: {value}", op.name()),
        Err(error) => error,
    }
}

/// Ten economy frames of a 36-second scene: 10 credits under [`limits`].
pub(super) fn job_args() -> Value {
    json!({
        "scene_id": "scene-1", "tier": "economy", "first_frame": 1, "last_frame": 10,
        "seconds_per_frame": 36
    })
}

/// `base` with `changes` laid over it.
pub(super) fn with(mut base: Value, changes: &Value) -> Value {
    if let (Some(base), Some(changes)) = (base.as_object_mut(), changes.as_object()) {
        for (key, value) in changes {
            base.insert(key.clone(), value.clone());
        }
    }
    base
}

pub(super) fn job(id: &str, state: JobState, cost: Option<f64>) -> Job {
    Job {
        id: id.to_string(),
        scene_id: Some("scene-1".to_string()),
        state,
        frames_done: Some(3),
        frames_total: Some(10),
        cost_credits: cost,
    }
}
