//! Plan tokens for cloud machines: each user's Claude, ChatGPT and
//! OpenRouter tokens as boxd host-bound secrets.
//!
//! Every owner (user) who places agents gets unattached boxd secrets, one
//! per plan account ([`names::plan_slot_secret`]: up to
//! [`names::MAX_PLAN_ACCOUNTS`] Claude and ChatGPT accounts, one
//! OpenRouter key), each bound to its provider's API host. A machine
//! lists only its owner's names, so it holds only `bxds_` placeholders
//! for that owner's tokens, and boxd's egress proxy puts the real token
//! into requests to that host. A plan's first account keeps the one name
//! older nodes know; the templates name each slot's account, and the node
//! routes the plan's calls between them.
//!
//! [`PlanSync`] keeps the values fresh: it reads each owner's credential
//! through [`PlanCredentials`] (refreshed once half its lifetime is over,
//! so machines left working while no hub runs have hours of it), and
//! rotates the secret only when the token changed. Rotation keeps the
//! placeholder, so running machines use the new token on their next
//! request.
//!
//! ## Invariants
//!
//! - Tokens and refresh tokens never enter a machine; only this hub sees
//!   them, and they are never logged (only a hash is kept).
//! - A plan an owner has not linked holds [`UNLINKED`], so the names
//!   always resolve and a later link reaches running machines.
//! - One owner's failing link backs off alone; others keep syncing.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aura_core_auth::{Owner, PlanAccount, ProviderKind};
use aura_core_protocol::cloud::PlanTemplate;
use aura_core_types::time::now_ms;
use parking_lot::Mutex;

use crate::error::CloudResult;
use crate::names::{self, PLAN_KINDS};
use crate::provider::{HostSecret, VmProvider};

/// Value of the secret of a plan its owner has not linked.
pub const UNLINKED: &str = "unlinked";
/// Refresh tokens that expire within this, so a rotated value is in boxd
/// well before the old one stops working.
pub const PLAN_MARGIN_SECS: i64 = 15 * 60;
/// How often [`PlanSync::tick`] should run: soon after another aura
/// process over the same vault refreshed a token (this one's refreshes
/// are pushed at once), since the refresh revoked the token the machines
/// hold. A tick reads the vault and rotates only changed secrets.
pub const SYNC_EVERY: Duration = Duration::from_secs(30);
/// Longest backoff after an owner's sync fails.
const MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);

/// The API host a plan's secret is bound to.
#[must_use]
pub const fn plan_host(kind: ProviderKind) -> Option<&'static str> {
    match kind {
        ProviderKind::Claude => Some("api.anthropic.com"),
        ProviderKind::Chatgpt => Some("chatgpt.com"),
        ProviderKind::OpenRouter => Some("openrouter.ai"),
        ProviderKind::Local | ProviderKind::Zos => None,
    }
}

mod credentials;

pub use credentials::PlanCredentials;

/// One secret of a plan: the plan and the account's place (from 0).
type Slot = (ProviderKind, usize);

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

#[derive(Default)]
struct OwnerState {
    /// Hash of the value each secret holds now.
    hashes: HashMap<Slot, [u8; 32]>,
    synced_ms: HashMap<Slot, u64>,
    failures: u32,
    retry_at: Option<Instant>,
    error: Option<String>,
}

/// Keeps every placing owner's plan secrets in boxd.
pub struct PlanSync {
    provider: Arc<dyn VmProvider>,
    credentials: Arc<dyn PlanCredentials>,
    install: String,
    owners: Mutex<HashMap<String, OwnerState>>,
    /// One sync per owner at a time.
    gates: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl std::fmt::Debug for PlanSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlanSync")
            .field("install", &self.install)
            .finish_non_exhaustive()
    }
}

/// Digest of the host and the secret value, so a host change rewrites
/// the secret even when the token itself did not.
fn hash(host: &str, value: &str) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(host.as_bytes());
    hasher.update(&[0]);
    hasher.update(value.as_bytes());
    *hasher.finalize().as_bytes()
}

impl PlanSync {
    /// Plan sync for this install's machines.
    #[must_use]
    pub fn new(
        provider: Arc<dyn VmProvider>,
        credentials: Arc<dyn PlanCredentials>,
        install: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            credentials,
            install: install.into(),
            owners: Mutex::new(HashMap::new()),
            gates: Mutex::new(HashMap::new()),
        }
    }

    /// The secret names of `owner`: each plan's first, in [`PLAN_KINDS`]
    /// order, then the other accounts' slots.
    #[must_use]
    pub fn secret_names(&self, owner: &Owner) -> Vec<String> {
        let tag = names::owner_tag(owner);
        all_slots()
            .filter_map(|(kind, slot)| names::plan_slot_secret(&tag, &self.install, kind, slot))
            .collect()
    }

    /// The templates a machine of `owner` gets in its claim, in
    /// [`Self::secret_names`] order: each plan's first, linked or not, so
    /// a plan linked later works there at once, and a slot of each other
    /// account. Each names the account whose token its secret holds.
    #[must_use]
    pub fn templates(&self, owner: &Owner) -> Vec<PlanTemplate> {
        let tag = names::owner_tag(owner);
        let linked = self.credentials.linked(owner);
        let accounts: HashMap<ProviderKind, Vec<Option<PlanAccount>>> = PLAN_KINDS
            .iter()
            .map(|kind| (*kind, self.slots_of(owner, *kind, &linked)))
            .collect();
        all_slots()
            .filter_map(|(kind, slot)| {
                let account = accounts[&kind].get(slot).cloned().flatten();
                if slot > 0 && account.is_none() {
                    return None;
                }
                let env = names::plan_slot_secret(&tag, &self.install, kind, slot)?;
                let shape = self.credentials.shape(kind);
                let mut headers = shape
                    .as_ref()
                    .map(|s| s.headers.clone())
                    .unwrap_or_default();
                headers.extend(match &account {
                    Some(account) => self.credentials.account_headers(owner, kind, &account.id),
                    None => self.credentials.owner_headers(owner, kind),
                });
                Some(PlanTemplate {
                    provider: kind.id().to_string(),
                    env,
                    headers,
                    system_preamble: shape.and_then(|s| s.system_preamble),
                    placeholder: None,
                    account: account.as_ref().map(|a| a.id.clone()),
                    label: account.map(|a| a.label),
                })
            })
            .collect()
    }

    /// What each of `owner`'s `kind` secrets holds, in slot order: an
    /// account's token, or (`None`) the plan's one credential. Empty when
    /// `kind` is not among the `linked` plans.
    fn slots_of(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        linked: &[ProviderKind],
    ) -> Vec<Option<PlanAccount>> {
        if !linked.contains(&kind) {
            return Vec::new();
        }
        let accounts = self.credentials.accounts(owner, kind);
        if accounts.is_empty() {
            return vec![None];
        }
        (accounts.into_iter())
            .take(names::plan_slots(kind))
            .map(Some)
            .collect()
    }

    /// Make sure `owner`'s three secrets exist and hold current values,
    /// before a machine names them. Returns their names.
    ///
    /// # Errors
    ///
    /// When boxd refuses a secret.
    pub async fn ensure_owner(&self, owner: &Owner) -> CloudResult<Vec<String>> {
        self.sync_owner(owner, true, false).await?;
        Ok(self.secret_names(owner))
    }

    /// Set every one of `owner`'s secrets again now, even those boxd
    /// already holds the value of, ending any backoff: a sign-in fix
    /// makes sure no secret is left behind. A credential that fails keeps
    /// what its secret holds, as a sync does.
    ///
    /// # Errors
    ///
    /// When boxd refuses a secret.
    pub async fn force_sync(&self, owner: &Owner) -> CloudResult<()> {
        let tag = names::owner_tag(owner);
        if let Some(state) = self.owners.lock().get_mut(&tag) {
            state.retry_at = None;
        }
        self.sync_owner(owner, true, true).await
    }

    /// Rotate every listed owner's secrets whose token changed. Owners
    /// that failed recently are skipped until their backoff ends.
    pub async fn tick(&self, owners: &[Owner]) {
        for owner in owners {
            let tag = names::owner_tag(owner);
            let waiting = self
                .owners
                .lock()
                .get(&tag)
                .and_then(|state| state.retry_at)
                .is_some_and(|at| Instant::now() < at);
            if waiting {
                continue;
            }
            if let Err(err) = self.sync_owner(owner, false, false).await {
                tracing::warn!(owner = %tag, error = %err, "plan secrets sync failed; backing off");
            }
        }
    }

    /// Point `owner`'s `kind` secrets at [`UNLINKED`] now (they signed out
    /// of it); the next sync puts back any account still linked.
    ///
    /// # Errors
    ///
    /// When boxd refuses the update.
    pub async fn revoke(&self, owner: &Owner, kind: ProviderKind) -> CloudResult<()> {
        let tag = names::owner_tag(owner);
        let gate = self.gate(&tag);
        let _one = gate.lock().await;
        for slot in 0..names::plan_slots(kind) {
            self.set(&tag, (kind, slot), UNLINKED, false).await?;
        }
        Ok(())
    }

    /// Delete `owner`'s secrets and forget them (the user was removed).
    ///
    /// # Errors
    ///
    /// When boxd refuses a removal.
    pub async fn remove_owner(&self, owner: &Owner) -> CloudResult<()> {
        let tag = names::owner_tag(owner);
        for name in self.secret_names(owner) {
            self.provider.remove_secret(&name).await?;
        }
        self.owners.lock().remove(&tag);
        Ok(())
    }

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

    fn gate(&self, tag: &str) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(self.gates.lock().entry(tag.to_string()).or_default())
    }

    /// Sync `owner`'s secrets; `strict` returns boxd's refusal rather than
    /// backing off, and `force` sets even those that hold their value.
    async fn sync_owner(&self, owner: &Owner, strict: bool, force: bool) -> CloudResult<()> {
        let tag = names::owner_tag(owner);
        let gate = self.gate(&tag);
        let _one = gate.lock().await;
        let linked = self.credentials.linked(owner);
        let mut first_error: Option<String> = None;
        for kind in PLAN_KINDS {
            let accounts = self.slots_of(owner, kind, &linked);
            for slot in 0..names::plan_slots(kind) {
                let value = match accounts.get(slot) {
                    Some(account) => {
                        let account = account.as_ref().map(|a| a.id.as_str());
                        let held = (kind, slot);
                        let value = self.linked_value(owner, &tag, held, account, &mut first_error);
                        let Some(value) = value.await else {
                            continue;
                        };
                        value
                    }
                    None => zeroize::Zeroizing::new(UNLINKED.to_string()),
                };
                if let Err(err) = self.set(&tag, (kind, slot), &value, force).await {
                    self.fail(&tag, err.to_string());
                    if strict {
                        return Err(err);
                    }
                    return Ok(());
                }
            }
        }
        self.note_synced(tag, first_error);
        Ok(())
    }

    /// What `owner`'s secret `slot` holds while they have its plan linked:
    /// the bearer token of `account` (or of the plan's one credential), or
    /// [`UNLINKED`] when they have none. `None` keeps whatever the secret
    /// holds now: the credential failed (noted in `first_error`), and the
    /// secret was set before.
    async fn linked_value(
        &self,
        owner: &Owner,
        tag: &str,
        slot: Slot,
        account: Option<&str>,
        first_error: &mut Option<String>,
    ) -> Option<zeroize::Zeroizing<String>> {
        let kind = slot.0;
        let credential = match account {
            Some(account) => {
                (self.credentials)
                    .account_credential(owner, kind, account, PLAN_MARGIN_SECS)
                    .await
            }
            None => {
                (self.credentials)
                    .credential(owner, kind, PLAN_MARGIN_SECS)
                    .await
            }
        };
        match credential {
            Ok(Some(credential)) => Some(zeroize::Zeroizing::new(credential.bearer)),
            Ok(None) => Some(zeroize::Zeroizing::new(UNLINKED.to_string())),
            Err(err) => {
                // Keep whatever the secret holds; a token that is
                // still valid there keeps working.
                first_error.get_or_insert(format!("{}: {err}", kind.label()));
                let known = self
                    .owners
                    .lock()
                    .get(tag)
                    .is_some_and(|s| s.hashes.contains_key(&slot));
                (!known).then(|| zeroize::Zeroizing::new(UNLINKED.to_string()))
            }
        }
    }

    /// Record how the last sync of `tag`'s secrets went: `first_error`,
    /// or a clean sync that ends any backoff.
    fn note_synced(&self, tag: String, first_error: Option<String>) {
        let mut owners = self.owners.lock();
        let state = owners.entry(tag).or_default();
        match first_error {
            Some(error) => {
                state.error = Some(error);
            }
            None => {
                state.error = None;
                state.failures = 0;
                state.retry_at = None;
            }
        }
    }

    fn fail(&self, tag: &str, error: String) {
        let mut owners = self.owners.lock();
        let state = owners.entry(tag.to_string()).or_default();
        state.failures = state.failures.saturating_add(1);
        let backoff = Duration::from_secs(30)
            .saturating_mul(1 << state.failures.min(6))
            .min(MAX_BACKOFF);
        state.retry_at = Some(Instant::now() + backoff);
        state.error = Some(error);
    }

    /// Set `tag`'s secret `slot` to `value` unless it already holds it
    /// and the set isn't `forced`.
    async fn set(&self, tag: &str, slot: Slot, value: &str, forced: bool) -> CloudResult<()> {
        let kind = slot.0;
        let Some(name) = names::plan_slot_secret(tag, &self.install, kind, slot.1) else {
            return Ok(());
        };
        let Some(host) = plan_host(kind) else {
            return Ok(());
        };
        let digest = hash(host, value);
        let unchanged = self
            .owners
            .lock()
            .get(tag)
            .and_then(|s| s.hashes.get(&slot))
            .is_some_and(|h| *h == digest);
        if unchanged && !forced {
            return Ok(());
        }
        self.provider
            .set_secret(&HostSecret {
                name,
                value: zeroize::Zeroizing::new(value.to_string()),
                domains: vec![host.to_string()],
                replace_in: vec!["headers".to_string()],
            })
            .await?;
        tracing::info!(owner = %tag, plan = kind.id(), slot = slot.1, linked = value != UNLINKED, "plan secret set");
        let mut owners = self.owners.lock();
        let state = owners.entry(tag.to_string()).or_default();
        state.hashes.insert(slot, digest);
        state.synced_ms.insert(slot, now_ms());
        Ok(())
    }
}

/// Every plan secret's slot: each plan's first, in [`PLAN_KINDS`] order,
/// then the others.
fn all_slots() -> impl Iterator<Item = Slot> {
    let first = PLAN_KINDS.iter().map(|kind| (*kind, 0));
    let others = PLAN_KINDS
        .iter()
        .flat_map(|kind| (1..names::plan_slots(*kind)).map(move |slot| (*kind, slot)));
    first.chain(others)
}

#[cfg(test)]
pub(crate) mod tests;
