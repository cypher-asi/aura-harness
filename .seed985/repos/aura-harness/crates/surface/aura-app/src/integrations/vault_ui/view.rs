//! Vault metadata as the VAULT screen shows it. Nothing here reads a
//! value: [`EntryMeta`] and [`AuditEvent`] hold none.

use aura_store_vault::{
    AuditEvent, CloudDelivery, EntryMeta, EntryStatus, SecretKind, AUDIT_RETENTION_MS,
};
use aura_ui::events::{VaultAuditRow, VaultCloud, VaultEntryState, VaultEntryView, VaultKind};

/// An entry not used for this long shows as unused: the audit's
/// retention, 90 days.
const UNUSED_AFTER_MS: u64 = AUDIT_RETENTION_MS;

/// Every entry of `entries`, at `now_ms`.
pub(super) fn entries(entries: &[EntryMeta], now_ms: u64) -> Vec<VaultEntryView> {
    entries.iter().map(|meta| entry(meta, now_ms)).collect()
}

fn entry(meta: &EntryMeta, now_ms: u64) -> VaultEntryView {
    VaultEntryView {
        name: meta.name.to_string(),
        label: meta.label.clone(),
        kind: kind(meta.kind),
        state: state(meta, now_ms),
        integrations: meta.policy.integrations.clone(),
        access: meta.policy.access.clone(),
        cloud: cloud(&meta.cloud),
        last_used_ms: meta.last_used_ms,
        fingerprint: meta.fingerprint.clone(),
        version: meta.version,
    }
}

/// Show the entries named in `failing` (their cloud delivery or its
/// removal failed) as failing.
pub(super) fn mark_failing(entries: &mut [VaultEntryView], failing: &[String]) {
    for entry in entries
        .iter_mut()
        .filter(|entry| failing.contains(&entry.name))
    {
        entry.state = VaultEntryState::DeliveryFailing;
    }
}

/// How `meta` stands: its expiry first, then whether it is used.
fn state(meta: &EntryMeta, now_ms: u64) -> VaultEntryState {
    match meta.status(now_ms) {
        EntryStatus::Expired => VaultEntryState::Expired,
        EntryStatus::Expiring => VaultEntryState::Expiring,
        EntryStatus::Ok => {
            let since = meta.last_used_ms.unwrap_or(meta.created_ms);
            if now_ms.saturating_sub(since) > UNUSED_AFTER_MS {
                VaultEntryState::Unused
            } else {
                VaultEntryState::Ok
            }
        }
    }
}

/// The screen's kind for `kind`.
pub(super) const fn kind(kind: SecretKind) -> VaultKind {
    match kind {
        SecretKind::ApiKey => VaultKind::ApiKey,
        SecretKind::Token => VaultKind::Token,
        SecretKind::UsernamePassword => VaultKind::Login,
        SecretKind::Generic => VaultKind::Generic,
    }
}

fn cloud(delivery: &CloudDelivery) -> VaultCloud {
    match delivery {
        CloudDelivery::Never => VaultCloud::Never,
        CloudDelivery::HostBound { env, hosts } => VaultCloud::HostBound {
            env: env.clone(),
            hosts: hosts.clone(),
        },
        CloudDelivery::Proxy => VaultCloud::Proxy,
    }
}

/// The vault's delivery for the screen's `cloud`.
pub(super) fn cloud_delivery(cloud: VaultCloud) -> CloudDelivery {
    match cloud {
        VaultCloud::Never => CloudDelivery::Never,
        VaultCloud::HostBound { env, hosts } => CloudDelivery::HostBound { env, hosts },
        VaultCloud::Proxy => CloudDelivery::Proxy,
    }
}

/// One audit row: fingerprints, or why it was refused, as its detail.
pub(super) fn audit_row(event: &AuditEvent) -> VaultAuditRow {
    let detail = match (
        &event.reason,
        &event.previous_fingerprint,
        &event.fingerprint,
    ) {
        (Some(reason), _, _) => Some(reason.to_string()),
        (None, Some(old), Some(new)) => Some(format!("{old} → {new}")),
        (None, None, Some(new)) => Some(new.clone()),
        _ => None,
    };
    let action = serde_json::to_value(event.action)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default();
    VaultAuditRow {
        ms: event.ms,
        action,
        name: event.name.as_ref().map(ToString::to_string),
        principal: event.principal.to_string(),
        detail,
        count: event.count,
    }
}
