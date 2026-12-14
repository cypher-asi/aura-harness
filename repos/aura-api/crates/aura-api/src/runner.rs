//! Incumbent capabilities. A fleet inventory snapshot is never an authority.
//! The authority transaction serializes reassignment, stop, account changes and
//! Git lease updates with execution. The local table serializes token revocation.
use crate::{
    auth::ZosUserId,
    cloud_hubs::{Clock, Vm, VmStatus},
};
use aura_db::Tenant;
use chrono::{DateTime, TimeDelta, Utc};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::Mutex;

pub mod page;
mod wire;
pub use wire::*;

/// Exact queue selection, never a network destination.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Queue {
    pub name: String,
    pub repository: String,
    pub repository_id: u64,
    pub target: String,
}

impl Queue {
    pub(crate) fn valid(&self) -> bool {
        let input = format!("aura-repo:{}", self.repository.to_ascii_lowercase());
        let hash = blake3::hash(input.as_bytes()).to_hex();
        self.name == format!("aura-queue-{}", &hash[..8])
            && self.repository_id != 0
            && !self.target.trim().is_empty()
            && self
                .repository
                .split_once('/')
                .is_some_and(|(owner, repo)| {
                    !owner.trim().is_empty() && !repo.trim().is_empty() && !repo.contains('/')
                })
    }
}

/// All fields must come from independent verified evidence at the authority.
#[derive(Clone, PartialEq, Eq)]
pub struct Binding {
    pub user: ZosUserId,
    pub session: String,
    pub tenant: Tenant,
    pub queue: Queue,
    pub machine: Vm,
}

/// The complete Git lease, including changes to expiry within the same epoch.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Lease {
    pub owner: String,
    pub epoch: u64,
    pub expires_at: DateTime<Utc>,
}

/// Authenticated running, non-drained process and independent Git observation.
#[derive(Clone, PartialEq, Eq)]
pub struct Evidence {
    /// Non-reused authority revision, including changes reverted before dispatch.
    pub revision: u64,
    pub binding: Binding,
    pub instance_id: String,
    pub process_id: String,
    pub process_lease: Lease,
    pub git_lease: Lease,
}

impl Evidence {
    fn matches(&self, expected: &Binding) -> bool {
        let vm = &expected.machine;
        self.binding == *expected
            && self.revision != 0
            && vm.status == VmStatus::Running
            && vm.isolated
            && !vm.shared
            && !self.instance_id.trim().is_empty()
            && !self.process_id.trim().is_empty()
            && self.process_lease == self.git_lease
            && self.git_lease.epoch != 0
            && self.git_lease.owner == format!("runner:{}", vm.name)
    }
}

/// Must authenticate the active session, enrollment, tenant, instance, running
/// process, queue and Git lease independently. Return None on missing evidence.
#[async_trait::async_trait]
pub trait Authority: Send + Sync {
    async fn lock(&self, selection: &Binding) -> Option<Box<dyn Transaction + '_>>;
}

/// Hold all authority through dispatch. Implementations must reject expired
/// deadlines at commit, abort on loss of fencing, and be cancellation safe.
/// Never resolve a mutable machine name or accept a client-selected remote.
#[async_trait::async_trait]
pub trait Transaction: Send {
    fn current(&self) -> &Evidence;
    /// Recheck after waiting for the registry. Infallible local guards need no refresh.
    fn valid(&self) -> bool {
        true
    }
    async fn execute(self: Box<Self>, command: Command, deadline: DateTime<Utc>) -> Option<Value>;
}

#[derive(Clone)]
pub(crate) struct Grant {
    pub evidence: Evidence,
    pub expires_at: DateTime<Utc>,
}

/// Process-local, bounded, digest-only capability registry. Restart revokes all.
pub struct Relay {
    authority: Arc<dyn Authority>,
    sessions: Mutex<HashMap<blake3::Hash, Grant>>,
    clock: Clock,
}

impl Relay {
    pub fn new(authority: Arc<dyn Authority>, clock: Clock) -> Self {
        Self {
            authority,
            clock,
            sessions: Mutex::default(),
        }
    }

    fn now(&self) -> Option<DateTime<Utc>> {
        DateTime::from_timestamp_millis((self.clock)())
    }

    pub(crate) async fn issue(&self, binding: &Binding) -> Option<(Grant, String)> {
        let tx = self.authority.lock(binding).await?;
        let evidence = tx.current();
        if !evidence.matches(binding) {
            return None;
        }
        let mut bytes = [0; 32];
        SystemRandom::new().fill(&mut bytes).ok()?;
        let token = hex::encode(bytes);
        let key = blake3::hash(token.as_bytes());
        let mut sessions = self.sessions.lock().await;
        let now = self.now()?;
        sessions.retain(|_, grant| grant.expires_at > now);
        if !tx.valid()
            || sessions.len() >= 1024
            || sessions.contains_key(&key)
            || evidence.git_lease.expires_at <= now
        {
            return None;
        }
        let expires_at = now
            .checked_add_signed(TimeDelta::seconds(60))?
            .min(evidence.git_lease.expires_at);
        let grant = Grant {
            evidence: evidence.clone(),
            expires_at,
        };
        sessions.insert(key, grant.clone());
        Some((grant, token))
    }

    /// Invalidate a bearer, serialized with execution including in-flight reads.
    pub async fn revoke(&self, token: &str) {
        self.sessions
            .lock()
            .await
            .remove(&blake3::hash(token.as_bytes()));
    }

    pub(crate) async fn lookup(&self, token: &str) -> Option<Grant> {
        let sessions = self.sessions.lock().await;
        let grant = sessions.get(&blake3::hash(token.as_bytes()))?;
        (grant.expires_at > self.now()?).then(|| grant.clone())
    }

    pub(crate) async fn dispatch(
        &self,
        token: &str,
        binding: &Binding,
        command: Command,
    ) -> Option<Value> {
        let tx = self.authority.lock(binding).await?;
        let sessions = self.sessions.lock().await;
        let grant = sessions.get(&blake3::hash(token.as_bytes()))?;
        if grant.expires_at <= self.now()?
            || tx.current() != &grant.evidence
            || !tx.current().matches(binding)
        {
            return None;
        }
        tx.execute(command, grant.expires_at).await
    }
}
