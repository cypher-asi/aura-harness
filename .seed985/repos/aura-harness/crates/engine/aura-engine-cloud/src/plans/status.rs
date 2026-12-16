//! Each plan's state for an owner, as the HOST tab shows it.

use aura_core_auth::{Owner, ProviderKind};

use super::{hash, plan_host, PlanSync, UNLINKED};
use crate::names::{self, PLAN_KINDS};

/// One plan's state for an owner, for the HOST tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanStatus {
    /// The plan.
    pub kind: ProviderKind,
    /// Whether its secret holds a token (not [`UNLINKED`]).
    pub linked: bool,
    /// When its secret was last set, Unix milliseconds.
    pub synced_ms: Option<u64>,
    /// The host it is bound to.
    pub host: &'static str,
    /// The last sync error, if the last sync failed.
    pub error: Option<String>,
}

impl PlanSync {
    /// `owner`'s plans as the HOST tab shows them.
    #[must_use]
    pub fn status(&self, owner: &Owner) -> Vec<PlanStatus> {
        let tag = names::owner_tag(owner);
        let owners = self.owners.lock();
        let state = owners.get(&tag);
        PLAN_KINDS
            .iter()
            .filter_map(|kind| {
                let host = plan_host(*kind)?;
                let unlinked = hash(host, UNLINKED);
                let holds_token = |slot| {
                    state
                        .and_then(|s| s.hashes.get(&(*kind, slot)))
                        .is_some_and(|h| *h != unlinked)
                };
                Some(PlanStatus {
                    kind: *kind,
                    linked: (0..names::plan_slots(*kind)).any(holds_token),
                    synced_ms: state.and_then(|s| s.synced_ms.get(&(*kind, 0)).copied()),
                    host,
                    error: state.and_then(|s| s.error.clone()),
                })
            })
            .collect()
    }
}
