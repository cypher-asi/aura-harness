//! Read-only incumbent adapter. No production source is installed.
//!
//! A source must authenticate three independent records: active session, tenant
//! and enrolled controller assignment; the peer on a channel pinned to that
//! immutable instance and process start; and the canonical repository's Git
//! lease. Incarnations are never reused (not hostnames, PIDs or bearer claims).
//! A lost fence cannot become valid again. Refusal never repairs or takes over.
use super::{Authority, Binding, Command, Evidence, Lease, Queue, Transaction};
pub mod local;
use chrono::{DateTime, Utc};
use serde_json::Value;

#[cfg(test)]
mod tests;

/// Independently provisioned controller identity or authenticated peer identity.
#[derive(Clone, PartialEq, Eq)]
pub struct Incarnation {
    pub instance_id: String,
    pub process_id: String,
}

/// Controller registry entry, not a copy of the caller's selection.
pub struct Assignment {
    pub binding: Binding,
    pub incumbent: Incarnation,
    pub session_active: bool,
}

/// Attestation from the process serving this guard's reads.
pub struct Process {
    pub peer: Incarnation,
    pub running: bool,
    pub drained: bool,
    pub queue: Queue,
    pub lease: Lease,
}

/// Lease and the exact repository and target from which it was read.
pub struct Git {
    pub queue: Queue,
    pub lease: Lease,
}

/// All candidates for the slot, before filtering for a requested identity.
pub struct Records {
    /// Advance on every authority transition, even if the values return to A.
    pub revision: u64,
    pub assignments: Vec<Assignment>,
    pub processes: Vec<Process>,
    pub git: Vec<Git>,
}

impl Records {
    fn verify(&self, selection: &Binding) -> Option<Evidence> {
        let ([assignment], [process], [git]) = (
            self.assignments.as_slice(),
            self.processes.as_slice(),
            self.git.as_slice(),
        ) else {
            return None;
        };
        let binding = &assignment.binding;
        if !assignment.session_active
            || binding.session.trim().is_empty()
            || binding != selection
            || !binding.queue.valid()
            || binding.queue.name != binding.machine.name
            || assignment.incumbent != process.peer
            || !process.running
            || process.drained
            || process.queue != binding.queue
            || git.queue != binding.queue
        {
            return None;
        }
        let evidence = Evidence {
            revision: self.revision,
            binding: binding.clone(),
            instance_id: process.peer.instance_id.clone(),
            process_id: process.peer.process_id.clone(),
            process_lease: process.lease.clone(),
            git_lease: git.lease.clone(),
        };
        evidence.matches(selection).then_some(evidence)
    }
}

/// Serialize all session, enrollment, lifecycle, peer and lease changes with
/// the read until guard drop. A snapshot or a Git peek followed by HTTP cannot
/// implement this contract. Bound acquisition time and fail on uncertainty.
#[async_trait::async_trait]
pub trait Source: Sync + Send {
    async fn acquire(&self, slot: &str) -> Option<Box<dyn Fence + '_>>;
}

/// Own the pinned channel and exclusion through commit. Cancellation must
/// abort the read and release exclusion without leaving detached work.
#[async_trait::async_trait]
pub trait Fence: Send {
    /// Immutable under this guard; None on missing proof or loss of exclusion.
    fn records(&self) -> Option<&Records>;
    /// Trusted non-regressing UTC, in the relay's time domain, only while fenced.
    fn now(&self) -> Option<DateTime<Utc>>;
    /// Read only this peer's bounded page, enforcing the deadline at the peer.
    async fn page(&mut self, finished: usize, deadline: DateTime<Utc>) -> Option<Value>;
}

/// Adapter for a trusted source; no endpoint selection or mutation capability.
pub struct PageAuthority<S>(pub S);

struct Read<'a> {
    guard: Box<dyn Fence + 'a>,
    evidence: Evidence,
}

#[async_trait::async_trait]
impl<S: Source> Authority for PageAuthority<S> {
    async fn lock(&self, selection: &Binding) -> Option<Box<dyn Transaction + '_>> {
        let guard = self.0.acquire(&selection.queue.name).await?;
        let evidence = guard.records()?.verify(selection)?;
        if guard.now()? >= evidence.git_lease.expires_at {
            return None;
        }
        Some(Box::new(Read { guard, evidence }))
    }
}

#[async_trait::async_trait]
impl Transaction for Read<'_> {
    fn current(&self) -> &Evidence {
        &self.evidence
    }

    fn valid(&self) -> bool {
        self.guard
            .records()
            .and_then(|r| r.verify(&self.evidence.binding))
            .as_ref()
            == Some(&self.evidence)
            && self
                .guard
                .now()
                .is_some_and(|now| now < self.evidence.git_lease.expires_at)
    }

    async fn execute(
        mut self: Box<Self>,
        command: Command,
        deadline: DateTime<Utc>,
    ) -> Option<Value> {
        let Command::Page { finished } = command else {
            return None;
        };
        let deadline = deadline.min(self.evidence.git_lease.expires_at);
        if !self.valid() || self.guard.now()? >= deadline {
            return None;
        }
        let remaining = (deadline - self.guard.now()?).to_std().ok()?;
        if remaining.is_zero() {
            return None;
        }
        let page = tokio::time::timeout(remaining, self.guard.page(finished, deadline))
            .await
            .ok()??;
        if page.get("owner")?.as_str()? != self.evidence.git_lease.owner
            || page.get("repository_id")?.as_u64()? != self.evidence.binding.queue.repository_id
            || page.get("drained")?.as_bool()?
            || !self.valid()
            || self.guard.now()? >= deadline
        {
            return None;
        }
        Some(page)
    }
}
