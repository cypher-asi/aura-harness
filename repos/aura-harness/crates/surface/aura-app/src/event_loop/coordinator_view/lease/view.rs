//! `queue_lease`'s answer, pure: the lease's holder, its times and
//! standing, whether it may be released and why not, and the releases
//! made by hand.

use crate::event_loop::factory::service::lease::ChannelLease;
use crate::event_loop::factory::stall::{processor_json, RunnerLiveness};
use aura_exec_merge_queue::lease::{release_verdict, LeaseState, Standing, UNREADABLE_OWNER};
use aura_exec_merge_queue::{ClaimState, LeaseRelease};
use serde_json::{json, Value};

/// Who `holder` is, as seen from this hub, holding the lease as `own`:
/// `this_hub`, `hub_other_session` (this checkout's hub in another
/// session: usually this hub before a restart), `cloud_runner`,
/// `other_hub`, `unreadable` or `other`.
#[must_use]
pub(crate) fn holder_is(holder: &str, own: &str) -> &'static str {
    let checkout = |owner: &str| {
        owner
            .strip_prefix("hub:")
            .and_then(|rest| rest.rsplit_once(':'))
            .map(|(_, tag)| tag.to_string())
    };
    if holder == own {
        "this_hub"
    } else if holder == UNREADABLE_OWNER {
        "unreadable"
    } else if holder.starts_with("runner:") {
        "cloud_runner"
    } else if checkout(holder).is_some_and(|tag| Some(tag) == checkout(own)) {
        "hub_other_session"
    } else if holder.starts_with("hub:") {
        "other_hub"
    } else {
        "other"
    }
}

/// A release made by hand, as the tools list it.
#[must_use]
pub(crate) fn release_json(release: &LeaseRelease) -> Value {
    json!({
        "by": release.by,
        "reason": release.reason,
        "at": release.at.to_rfc3339(),
        "holder": release.holder,
        "epoch": release.epoch,
        "renewed_at": (release.renewed_at <= release.at).then(|| release.renewed_at.to_rfc3339()),
        "expires_at": release.expires_at.to_rfc3339(),
    })
}

/// The lease `read` as `queue_lease` answers it.
#[must_use]
pub(crate) fn lease_json(read: &ChannelLease) -> Value {
    let now = read.now;
    let state = match &read.found {
        Ok(found) => found
            .as_ref()
            .map(|record| LeaseState::of(record, read.times, now)),
        Err(_) => None,
    };
    let verdict = match &read.found {
        Ok(_) => release_verdict(state.as_ref(), &read.testing, now).map(|_| ()),
        Err(error) => Err(aura_exec_merge_queue::Refused(format!(
            "the lease can't be read: {error}"
        ))),
    };
    let waiting_since = read.claims.as_ref().and_then(|note| match &note.state {
        ClaimState::LeaseHeld { .. } => Some(note.since.to_rfc3339()),
        _ => None,
    });
    json!({
        "lease": state.as_ref().map(|state| state_json(state, &read.own_owner, now)),
        "error": read.found.as_ref().err(),
        "this_hub": read.own_owner,
        "revision": read.revision,
        "releasable": verdict.is_ok(),
        "why_not": verdict.err().map(|refused| refused.0),
        "testing": read.testing.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "waiting_on_holder_since": waiting_since,
        "processor": processor_json(read.claims.as_ref()),
        "runner": read.runner.as_ref().map(RunnerLiveness::json),
        "releases": read.releases.iter().rev().map(release_json).collect::<Vec<_>>(),
    })
}

/// The lease `state` itself at `now`, from this hub, holding it as `own`.
fn state_json(state: &LeaseState, own: &str, now: chrono::DateTime<chrono::Utc>) -> Value {
    let holder = &state.record.owner;
    let estimate = state.estimated_renewal(now);
    json!({
        "holder": holder,
        "holder_is": holder_is(holder, own),
        "epoch": state.record.epoch,
        "renewed_at": estimate.map(|at| at.to_rfc3339()),
        "renewal_basis": if estimate.is_some() { "reader_ttl_estimate" } else { "unknown" },
        "minutes_since_renewal": estimate.map(|at| (now - at).num_minutes()),
        "expires_at": state.record.expires_at.to_rfc3339(),
        "free_from": state.free_from.to_rfc3339(),
        "standing": state.standing.label(),
        "alive": state.standing == Standing::Live,
    })
}
