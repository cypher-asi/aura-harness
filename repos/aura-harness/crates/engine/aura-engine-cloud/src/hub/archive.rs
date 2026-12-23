//! Durable intent for managed archives. A registry archive and a placement
//! are enough to start. Neither an empty/disconnected inventory nor a prior
//! checkpoint proves a save: branches or later VM-only edits may be missing.
//! Reserve before I/O, persisting only identity, seal and retry policy. Until
//! the sealed copy commits, each retry copies current work. Only an allocation
//! recorded at placement may transition to verified; only a positive, scoped
//! cancellation acknowledgement clears it. Older allocations are copied but
//! retained for review, as are ambiguous teardown outcomes.
use super::{CloudHub, Owner, PlacedAgent};
use crate::{CloudError, CloudResult};
use aura_core_types::AgentId;
use serde::{Deserialize, Serialize};

impl PlacedAgent {
    /// The user who placed it.
    #[must_use]
    pub fn owner(&self) -> Owner {
        self.owner.clone().unwrap_or(Owner::Local)
    }
}

/// A reservation for one archive generation. Reuse the scoped seal after a
/// crash, but always verify a fresh copy before ending the source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveAttempt {
    pub(super) agent: AgentId,
    machine: String,
    project: String,
    owner: Owner,
    generation: i64,
    source: Option<String>,
    pub(super) verified: bool,
    pub(super) seal: uuid::Uuid,
    attempts: u32,
    due: u64,
    wait: Wait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Wait {
    Retry,
    Auth,
    SignIn,
    Manual,
}

impl ArchiveAttempt {
    /// Registry archive timestamp this reservation belongs to.
    #[must_use]
    pub fn generation(&self) -> i64 {
        self.generation
    }

    /// Whether this is the initial copy (not a background retry).
    #[must_use]
    pub fn first(&self) -> bool {
        self.attempts == 1
    }

    fn matches(&self, placed: &PlacedAgent) -> bool {
        self.machine == placed.machine
            && self.project == placed.project
            && self.owner == placed.owner()
    }

    fn ready(&self, now: u64, signed_in: bool) -> bool {
        match self.wait {
            Wait::Manual => false,
            Wait::SignIn => signed_in || now >= self.due,
            Wait::Auth if signed_in => true,
            _ => now >= self.due,
        }
    }

    fn defer(&mut self, now: u64) {
        let minutes = (1_u64 << self.attempts.saturating_sub(1).min(5)).min(30);
        self.due = now.saturating_add(minutes * 60_000);
    }
}

impl CloudHub {
    /// Cheap preflight before starting a move; reserve rechecks atomically.
    #[must_use]
    pub fn archive_due(&self, agent: AgentId, generation: i64, now: u64, signed_in: bool) -> bool {
        let file = self.placements.lock();
        let hex = agent.to_hex();
        file.agents.get(&hex).is_some_and(|placed| {
            placed.turn.is_none()
                && file.archives.get(&hex).is_none_or(|old| {
                    old.matches(placed)
                        && (old.generation != generation || old.ready(now, signed_in))
                })
        })
    }

    /// Reserve a due copy before any remote work. A retained placement
    /// without metadata is itself durable intent when still archived.
    /// # Errors
    /// Storage failure leaves the previous state untouched.
    pub fn reserve_archive(
        &self,
        agent: AgentId,
        generation: i64,
        now: u64,
        signed_in: bool,
    ) -> CloudResult<Option<ArchiveAttempt>> {
        let hex = agent.to_hex();
        if !self.managed_fleet() || !self.placed_by_current_user(&hex) || self.stop.is_cancelled() {
            return Ok(None);
        }
        let mut file = self.placements.lock();
        let Some(placed) = file.agents.get(&hex) else {
            return Ok(None);
        };
        if placed.turn.is_some() {
            return Ok(None);
        }
        let mut attempt = match file.archives.get(&hex) {
            Some(old) if !old.matches(placed) => return Ok(None),
            Some(old) if old.generation == generation => old.clone(),
            _ => ArchiveAttempt {
                agent,
                generation,
                source: file.allocations.get(&hex).cloned(),
                verified: false,
                machine: placed.machine.clone(),
                owner: placed.owner(),
                project: placed.project.clone(),
                attempts: 0,
                seal: file
                    .archives
                    .get(&hex)
                    .map_or_else(uuid::Uuid::new_v4, |old| old.seal),
                due: 0,
                wait: Wait::Retry,
            },
        };
        if !attempt.ready(now, signed_in) {
            return Ok(None);
        }
        attempt.attempts = attempt.attempts.saturating_add(1);
        attempt.wait = Wait::Retry;
        attempt.defer(now);
        let mut next = file.clone();
        next.archives.insert(hex, attempt.clone());
        self.write_placements(&next)?;
        *file = next;
        Ok(Some(attempt))
    }

    /// Record only the recovery policy, never provider text or credentials.
    /// # Errors
    /// If persistence fails the preflight reservation still backs off.
    pub fn archive_failed(
        &self,
        attempt: &ArchiveAttempt,
        err: &CloudError,
        now: u64,
    ) -> CloudResult<()> {
        let hex = attempt.agent.to_hex();
        let mut file = self.placements.lock();
        let Some(current) = file.archives.get(&hex) else {
            return Ok(());
        };
        if current.seal != attempt.seal
            || current.generation != attempt.generation
            || current.attempts != attempt.attempts
        {
            return Ok(());
        }
        let mut failed = current.clone();
        failed.defer(now);
        failed.wait = match err {
            CloudError::Auth(_) => Wait::Auth,
            CloudError::FreshSignInRequired(_) => Wait::SignIn,
            CloudError::Io { context, .. }
                if matches!(
                    context.as_str(),
                    "archive" | "placement transfer" | "recall rollback"
                ) =>
            {
                Wait::Retry
            }
            CloudError::Timeout { .. }
            | CloudError::Transport { .. }
            | CloudError::Rpc { .. }
            | CloudError::NotFound { .. }
            | CloudError::Unreachable { .. }
            | CloudError::Node { .. } => Wait::Retry,
            _ => Wait::Manual,
        };
        let mut next = file.clone();
        next.archives.insert(hex, failed);
        self.write_placements(&next)?;
        *file = next;
        Ok(())
    }

    /// Verify and persist the source before a legacy placement is adopted.
    /// # Errors
    /// Ambiguous ownership or an unavailable source leaves recovery pending.
    pub async fn pin_archive(&self, attempt: &mut ArchiveAttempt) -> CloudResult<()> {
        self.check_archive(attempt, &|| true, false)?;
        if attempt.verified {
            return Ok(());
        }
        let source = self.archive_source(attempt).await?;
        if attempt.source.is_some() {
            return Ok(());
        }
        let hex = attempt.agent.to_hex();
        let mut file = self.placements.lock();
        if file.archives.get(&hex) != Some(attempt) {
            return Err(CloudError::InvalidResponse {
                op: "archive",
                message: "reservation changed".into(),
            });
        }
        let mut pinned = attempt.clone();
        pinned.source = Some(source);
        let mut next = file.clone();
        next.archives.insert(hex, pinned.clone());
        self.write_placements(&next)?;
        *file = next;
        *attempt = pinned;
        Ok(())
    }

    // Managed names are reusable slots. Ask for this exact source (never
    // infer its fate from inventory) before adoption and again after copy.
    pub(super) async fn archive_source(&self, attempt: &ArchiveAttempt) -> CloudResult<String> {
        use crate::names::{owner_tag, LABEL_AGENT, LABEL_INSTALL, LABEL_OWNER};
        let provider = self.fleet.provider();
        let Some(machine) = provider.get(&attempt.machine).await? else {
            return Err(CloudError::NotFound {
                what: "archive source",
                name: attempt.machine.clone(),
            });
        };
        let labels = &machine.labels;
        let generation = labels
            .get("aura.generation")
            .filter(|value| crate::build_cache::is_sha256(value));
        if machine.name == attempt.machine
            && labels.get(LABEL_AGENT) == Some(&attempt.agent.to_hex())
            && labels.get(LABEL_OWNER) == Some(&owner_tag(&attempt.owner))
            && labels.get(LABEL_INSTALL) == Some(&self.placements.lock().install)
            && attempt
                .source
                .as_ref()
                .is_none_or(|expected| Some(expected) == generation)
        {
            if let Some(value) = generation {
                return Ok(value.clone());
            }
        }
        Err(CloudError::InvalidResponse {
            op: "archive source",
            message: "cannot verify the original managed slot".into(),
        })
    }

    // Only a generation bound at placement, not a later inventory result,
    // authorizes automatic teardown. Legacy copies are salvaged and retained.
    pub(super) fn mark_verified(
        &self,
        attempt: &ArchiveAttempt,
        record: impl FnOnce() -> CloudResult<()>,
    ) -> CloudResult<()> {
        let hex = attempt.agent.to_hex();
        let mut file = self.placements.lock();
        if file.archives.get(&hex) != Some(attempt)
            || attempt.source.is_none()
            || file.allocations.get(&hex) != attempt.source.as_ref()
        {
            return Err(CloudError::InvalidResponse {
                op: "archive",
                message: "copied work but cannot verify original allocation; machine retained"
                    .into(),
            });
        }
        record()?;
        let mut next = file.clone();
        if let Some(saved) = next.archives.get_mut(&hex) {
            saved.verified = true;
        }
        self.write_placements(&next)?;
        *file = next;
        Ok(())
    }

    pub(super) async fn end_verified(
        &self,
        attempt: &ArchiveAttempt,
        archived: &(dyn Fn() -> bool + Sync),
    ) -> CloudResult<()> {
        let mut saved = attempt.clone();
        saved.verified = true;
        self.check_archive(&saved, archived, false)?;
        let hex = saved.agent.to_hex();
        let source = saved
            .source
            .as_deref()
            .ok_or_else(|| CloudError::InvalidResponse {
                op: "archive",
                message: "missing allocation".into(),
            })?;
        self.fleet
            .end_archive(&crate::fleet::ArchiveSource {
                agent: &hex,
                generation: source,
                name: &saved.machine,
                owner_tag: &crate::names::owner_tag(&saved.owner),
            })
            .await?;
        self.check_archive(&saved, archived, false)?;
        self.forget_placement(&hex, &saved.project)
    }

    pub(super) fn check_archive(
        &self,
        attempt: &ArchiveAttempt,
        archived: &dyn Fn() -> bool,
        adopted: bool,
    ) -> CloudResult<()> {
        let hex = attempt.agent.to_hex();
        let valid = !self.stop.is_cancelled()
            && archived()
            && self.reported_running(&hex) != Some(true)
            && self.placed_by_current_user(&hex)
            && self
                .placed_agent(attempt.agent)
                .is_some_and(|p| attempt.matches(&p) && p.turn.is_none())
            && self.placements.lock().archives.get(&hex) == Some(attempt)
            && (!adopted
                || self.fleet.view(&hex).is_some_and(|view| {
                    view.machine.name == attempt.machine
                        && attempt.source.is_some()
                        && view.machine.labels.get("aura.generation") == attempt.source.as_ref()
                        && view.busy == 0
                        && view.project == attempt.project
                        && crate::names::one_operator(
                            &self.current_owner(),
                            &view.owner,
                            &crate::names::owner_tag(&attempt.owner),
                        )
                }));
        if valid {
            Ok(())
        } else {
            Err(CloudError::io(
                "archive",
                std::io::Error::other("archive or machine ownership changed, or work is active"),
            ))
        }
    }
}
