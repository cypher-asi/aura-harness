//! The landing lease of a channel's queue, for its coordinator: read in
//! detail ([`channel_lease`], `queue_lease`) and released by hand once its
//! holder stopped renewing it ([`channel_release_lease`],
//! `queue_release_lease`).
//!
//! ## Invariants
//!
//! - The lease read and released is the one the hub's integrator lands
//!   with ([`super::super::runner::RunnerHook::lease`]): a queue with no
//!   cloud runner hook lands without a lease, and has none to release.
//! - Whether a release is allowed is decided by the merge queue
//!   ([`aura_exec_merge_queue::lease::release_verdict`]), not here.
//! - A release made is recorded in the queue file (by the queue), in the
//!   swarm journal, on the QUEUE tab (published at once), and told to the
//!   owner of every waiting or running entry but the one who made it.

use super::coordinators::repo_queue_of;
use super::{journal, QueueService, RepoQueue};
use crate::event_loop::factory::stall::RunnerLiveness;
use crate::event_loop::notices::Notice;
use aura_core_types::AgentId;
use aura_exec_merge_queue::lease::{LeaseRecord, LeaseTimes};
use aura_exec_merge_queue::{ClaimNote, EntryId, LeaseRelease, MergeStatus, Refused};
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use tracing::warn;

/// A channel's queue's landing lease as its coordinator reads it.
pub(crate) struct ChannelLease {
    /// Who this hub holds the lease as
    pub own_owner: String,
    /// SHA of the same snapshot as `found`.
    pub revision: Option<String>,
    /// The lease on the remote (`None`: none was ever written), or why
    /// it couldn't be read
    pub found: Result<Option<LeaseRecord>, String>,
    /// How long leases last, and the skew margin
    pub times: LeaseTimes,
    /// The time by the lease's clock
    pub now: DateTime<Utc>,
    /// The entries under test
    pub testing: Vec<EntryId>,
    /// What the processor that lands found when it last looked for work
    pub claims: Option<ClaimNote>,
    /// Its cloud runner, as the hub last found it
    pub runner: Option<RunnerLiveness>,
    /// The releases made by hand, oldest first
    pub releases: Vec<LeaseRelease>,
}

/// What [`channel_lease`] found.
pub(crate) enum LeaseRead {
    /// The channel's project has no merge queue
    NoQueue,
    /// Its queue lands without a landing lease
    Unleased,
    /// Its queue's lease
    Read(Box<ChannelLease>),
}

/// The landing lease of channel `channel_id`'s queue.
pub(crate) async fn channel_lease(channel_id: &str) -> LeaseRead {
    let Some((_, repo_queue)) = repo_queue_of(channel_id).await else {
        return LeaseRead::NoQueue;
    };
    let Some(runner) = repo_queue.runner.as_ref() else {
        return LeaseRead::Unleased;
    };
    let lease = runner.lease();
    let page = repo_queue.queue.page(0).await;
    let testing = page
        .entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Running)
        .map(|entry| entry.id.clone())
        .collect();
    let mut revision = None;
    let found = lease
        .snapshot()
        .await
        .map(|snapshot| {
            snapshot.map(|(sha, record)| {
                revision = Some(sha);
                record
            })
        })
        .map_err(|error| error.to_string());
    LeaseRead::Read(Box::new(ChannelLease {
        own_owner: lease.owner().to_string(),
        found,
        revision,
        times: lease.times(),
        now: lease.now(),
        testing,
        claims: page.claims,
        runner: Some(runner.liveness()),
        releases: page.lease_releases,
    }))
}

/// Release the landing lease of channel `channel_id`'s queue for
/// `reason`, asked by `by` (the agent `by_agent`): the release made, or
/// why it was refused. The outer error says why nothing could be tried.
pub(crate) async fn channel_release_lease(
    channel_id: &str,
    by: &str,
    by_agent: Option<AgentId>,
    reason: &str,
    force_revision: Option<&str>,
) -> Result<Result<LeaseRelease, Refused>, String> {
    let Some((service, repo_queue)) = repo_queue_of(channel_id).await else {
        return Err("this channel's project has no merge queue".to_string());
    };
    let Some(runner) = repo_queue.runner.as_ref() else {
        return Err("this channel's queue lands without a landing lease".to_string());
    };
    if service.hub.is_cloud_hub() {
        return Err("A cloud hub cannot release or take a landing lease.".into());
    }
    let lease = runner.lease();
    let done = match force_revision {
        Some(revision) => repo_queue
            .queue
            .force_desktop_takeover(&lease, revision, by, reason)
            .await
            .map(Ok),
        None => repo_queue.queue.release_lease(&lease, by, reason).await,
    }
    .map_err(|error| format!("the lease couldn't be read or released: {error}"))?;
    journal::lease_released(&repo_queue, by, reason, &done);
    if let Ok(release) = &done {
        service.publish(&repo_queue).await;
        service
            .tell_lease_released(&repo_queue, release, by_agent)
            .await;
    }
    Ok(done)
}

/// What the owners of the open entries are told of `release`.
pub(crate) fn release_line(release: &LeaseRelease) -> String {
    let renewal = if release.renewed_at > release.at {
        "renewal time unknown".to_owned()
    } else {
        format!(
            "estimated renewal {} UTC",
            release.renewed_at.format("%H:%M")
        )
    };
    format!(
        "Merge queue: {} released the landing lease {} held ({renewal}): {}. The next \
         run starts now.",
        release.by, release.holder, release.reason
    )
}

impl QueueService {
    /// Tell the owner of each waiting or running entry of `repo_queue`,
    /// once each and not `by_agent`, of `release`, in its chat and
    /// starting no turn.
    async fn tell_lease_released(
        &self,
        repo_queue: &RepoQueue,
        release: &LeaseRelease,
        by_agent: Option<AgentId>,
    ) {
        let entries = repo_queue.queue.entries().await;
        let owners: HashSet<AgentId> = entries
            .iter()
            .filter(|entry| !entry.status.is_finished())
            .filter_map(|entry| entry.origin.agent.as_deref())
            .filter_map(|hex| AgentId::from_hex(hex).ok())
            .filter(|owner| Some(*owner) != by_agent)
            .collect();
        let line = release_line(release);
        for to in owners {
            if self
                .hub
                .notices
                .send(Notice::line(to, line.clone()))
                .is_err()
            {
                warn!(%to, "The loop is gone; an owner was not told of a lease release");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owners_are_told_who_released_whose_lease_and_why() {
        let at = DateTime::<Utc>::from_timestamp(1_800_000_000, 0).unwrap_or_default();
        let release = LeaseRelease {
            by: "COO2".to_string(),
            reason: "its run was cut off by a restart".to_string(),
            at,
            holder: "hub:5b72:32e9".to_string(),
            epoch: 9,
            renewed_at: at,
            expires_at: at,
        };
        assert_eq!(
            release_line(&release),
            "Merge queue: COO2 released the landing lease hub:5b72:32e9 held (estimated renewal \
             08:00 UTC): its run was cut off by a restart. The next run starts now."
        );
    }
}
