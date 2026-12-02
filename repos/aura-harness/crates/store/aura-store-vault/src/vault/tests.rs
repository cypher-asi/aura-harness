//! The vault over memory rows: atomicity, audit, policy and limits.

use super::Vault;
use crate::audit::{AuditAction, AuditFilter, AUDIT_RETENTION_MS};
use crate::clock::FixedClock;
use crate::entry::NewMeta;
use crate::error::VaultError;
use crate::name::EntryName;
use crate::policy::{Access, DenyReason, Policy, Principal, RevealGrant, UseContext};
use crate::rows::{Batch, Family, MemoryRows, Row, Rows};
use crate::value::SecretValue;
use crate::MAX_ENTRIES;
use std::sync::Arc;
use zeroize::Zeroizing;

/// Memory rows the test keeps a handle on.
struct Shared(Arc<MemoryRows>);

impl Rows for Shared {
    fn get(&self, family: Family, key: &[u8]) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        self.0.get(family, key)
    }
    fn scan(&self, family: Family, prefix: &[u8]) -> Result<Vec<Row>, VaultError> {
        self.0.scan(family, prefix)
    }
    fn last_key(&self, family: Family) -> Result<Option<Vec<u8>>, VaultError> {
        self.0.last_key(family)
    }
    fn write(&self, batch: Batch) -> Result<(), VaultError> {
        self.0.write(batch)
    }
    fn is_persistent(&self) -> bool {
        false
    }
}

const START: u64 = 1_800_000_000_000;
const SECRET: &str = "rnd_live_9f8e7d6c5b4a";

struct Fixture {
    vault: Vault,
    rows: Arc<MemoryRows>,
    clock: Arc<FixedClock>,
}

fn fixture() -> Fixture {
    let rows = Arc::new(MemoryRows::default());
    let clock = Arc::new(FixedClock::new(START));
    let vault = Vault::with_rows(Box::new(Shared(Arc::clone(&rows))), clock.clone());
    Fixture { vault, rows, clock }
}

fn render() -> EntryName {
    EntryName::integration("render-network").unwrap()
}

fn context(integration: &str, agent: &str) -> UseContext {
    UseContext {
        integration: integration.to_string(),
        agent: Some(agent.to_string()),
        channel: None,
        cloud: false,
    }
}

fn store(f: &Fixture) {
    let value = SecretValue::api_key(SECRET);
    f.vault
        .put(
            &render(),
            &value,
            NewMeta::labelled("main"),
            &Principal::User,
        )
        .unwrap();
}

fn actions(vault: &Vault) -> Vec<AuditAction> {
    let mut events = vault.audit(&AuditFilter::default()).unwrap();
    events.reverse();
    events.iter().map(|event| event.action).collect()
}

#[test]
fn a_failed_write_leaves_no_row_and_no_audit_gap() {
    let f = fixture();
    f.rows.fail_next_write();
    let value = SecretValue::api_key(SECRET);
    let put = f
        .vault
        .put(&render(), &value, NewMeta::default(), &Principal::User);
    assert!(matches!(put, Err(VaultError::Store { .. })));
    assert_eq!(f.vault.entry(&render()).unwrap(), None);
    for family in [Family::Vault, Family::Audit] {
        assert!(f.rows.scan(family, &[]).unwrap().is_empty(), "{family:?}");
    }
    store(&f);
    f.rows.fail_next_write();
    let rotate = f
        .vault
        .rotate(&render(), &SecretValue::api_key("new"), &Principal::User);
    assert!(rotate.is_err());
    assert_eq!(f.vault.entry(&render()).unwrap().unwrap().version, 1);
    let used = f
        .vault
        .use_secret(&render(), &context("render-network", "a"));
    assert_eq!(used.unwrap().expose(), SECRET, "the old value stays");
    let seqs: Vec<u64> = f
        .vault
        .audit(&AuditFilter::default())
        .unwrap()
        .iter()
        .map(|event| event.seq)
        .collect();
    assert_eq!(seqs, [2, 1], "no gap where the writes failed");
}

#[test]
fn uses_within_a_minute_merge_and_record_the_last_use() {
    let f = fixture();
    store(&f);
    let ctx = context("render-network", "a");
    for _ in 0..3 {
        f.vault.use_secret(&render(), &ctx).unwrap();
        f.clock.advance(1_000);
    }
    let uses = f.vault.audit(&AuditFilter::default()).unwrap();
    assert_eq!(uses[0].action, AuditAction::Use);
    assert_eq!(uses[0].count, 3);
    assert_eq!(uses.len(), 2, "one create, one merged use");
    let meta = f.vault.entry(&render()).unwrap().unwrap();
    assert_eq!(meta.last_used_ms, Some(START));
    f.clock.advance(60_000);
    f.vault.use_secret(&render(), &ctx).unwrap();
    f.vault
        .use_secret(&render(), &context("render-network", "b"))
        .unwrap();
    assert_eq!(f.vault.audit(&AuditFilter::default()).unwrap().len(), 4);
    let meta = f.vault.entry(&render()).unwrap().unwrap();
    assert_eq!(meta.last_used_ms, Some(START + 63_000));
}

#[test]
fn audit_rows_past_retention_are_pruned() {
    let f = fixture();
    store(&f);
    f.clock.advance(AUDIT_RETENTION_MS + 1);
    f.vault
        .update(&render(), NewMeta::labelled("x"), &Principal::User)
        .unwrap();
    assert_eq!(f.vault.prune_audit().unwrap(), 1);
    assert_eq!(actions(&f.vault), [AuditAction::Update]);
    assert_eq!(f.vault.prune_audit().unwrap(), 0);
}

/// Why `result` was denied, if it was.
fn denial<T>(result: &Result<T, VaultError>) -> Option<DenyReason> {
    match result {
        Err(VaultError::Denied { reason, .. }) => Some(*reason),
        _ => None,
    }
}

/// The reasons of the audited denials, newest first.
fn denials(vault: &Vault) -> Vec<DenyReason> {
    let events = vault.audit(&AuditFilter::default()).unwrap();
    events
        .iter()
        .filter(|event| event.action == AuditAction::Deny)
        .filter_map(|event| event.reason)
        .collect()
}

#[test]
fn policy_refusals_are_denied_and_audited() {
    let f = fixture();
    store(&f);
    let other = f.vault.use_secret(&render(), &context("runpod", "a"));
    assert_eq!(denial(&other), Some(DenyReason::Integration));
    let policy = Policy {
        integrations: vec!["render-network".to_string()],
        access: Access::Only {
            agents: vec!["a".to_string()],
            channels: Vec::new(),
        },
    };
    let meta = NewMeta {
        policy: Some(policy),
        ..NewMeta::default()
    };
    f.vault.update(&render(), meta, &Principal::User).unwrap();
    let allowed = f
        .vault
        .use_secret(&render(), &context("render-network", "a"));
    assert!(allowed.is_ok());
    let agent = f
        .vault
        .use_secret(&render(), &context("render-network", "b"));
    assert_eq!(denial(&agent), Some(DenyReason::Agent));
    assert_eq!(
        denials(&f.vault),
        [DenyReason::Agent, DenyReason::Integration]
    );
}

#[test]
fn an_integration_may_not_change_the_vault() {
    let f = fixture();
    store(&f);
    let integration = context("render-network", "a").principal();
    let write = f.vault.delete(&render(), &integration);
    assert_eq!(denial(&write), Some(DenyReason::ReadOnly));
    let value = SecretValue::api_key("x");
    let rotate = f.vault.rotate(&render(), &value, &integration);
    assert_eq!(denial(&rotate), Some(DenyReason::ReadOnly));
    assert!(matches!(
        f.vault.rekey(&integration),
        Err(VaultError::NotAllowed { .. })
    ));
    assert_eq!(denials(&f.vault), [DenyReason::ReadOnly; 3]);
    let kept = f.vault.entry(&render()).unwrap().unwrap();
    assert_eq!(kept.version, 1, "neither rotated nor deleted");
}

#[test]
fn reveal_needs_the_exact_name() {
    let f = fixture();
    store(&f);
    let wrong = f.vault.reveal(&render(), &RevealGrant::typed("render"));
    assert!(matches!(
        wrong,
        Err(VaultError::Denied {
            reason: DenyReason::NotConfirmed,
            ..
        })
    ));
    let grant = RevealGrant::typed("integration.render-network");
    assert_eq!(f.vault.reveal(&render(), &grant).unwrap().expose(), SECRET);
    assert_eq!(
        actions(&f.vault),
        [AuditAction::Create, AuditAction::Deny, AuditAction::Reveal]
    );
}

#[test]
fn changes_keep_versions_fingerprints_and_their_audit() {
    let f = fixture();
    let first = {
        store(&f);
        f.vault.entry(&render()).unwrap().unwrap()
    };
    assert!(matches!(
        f.vault.put(
            &render(),
            &SecretValue::api_key("x"),
            NewMeta::default(),
            &Principal::User
        ),
        Err(VaultError::Exists { .. })
    ));
    let second = f
        .vault
        .rotate(&render(), &SecretValue::api_key("rotated"), &Principal::Hub)
        .unwrap();
    assert_eq!(second.version, 2);
    assert_ne!(second.fingerprint, first.fingerprint);
    let rotation = &f.vault.audit(&AuditFilter::default()).unwrap()[0];
    assert_eq!(
        rotation.previous_fingerprint.as_deref(),
        Some(&*first.fingerprint)
    );
    assert_eq!(rotation.fingerprint.as_deref(), Some(&*second.fingerprint));
    assert!(f.vault.delete(&render(), &Principal::User).unwrap());
    assert!(!f.vault.delete(&render(), &Principal::User).unwrap());
    assert!(f
        .rows
        .get(Family::Vault, b"val/integration.render-network")
        .unwrap()
        .is_none());
    assert_eq!(
        actions(&f.vault),
        [
            AuditAction::Create,
            AuditAction::Rotate,
            AuditAction::Delete
        ]
    );
    assert!(matches!(
        f.vault
            .use_secret(&render(), &context("render-network", "a")),
        Err(VaultError::NotFound { .. })
    ));
}

#[test]
fn the_vault_holds_at_most_its_limit_of_entries() {
    let f = fixture();
    let value = SecretValue::generic("v");
    for n in 0..MAX_ENTRIES {
        let name = EntryName::new(format!("e{n}")).unwrap();
        f.vault
            .put(&name, &value, NewMeta::default(), &Principal::User)
            .unwrap();
    }
    let past = EntryName::new("one-more").unwrap();
    assert!(matches!(
        f.vault
            .put(&past, &value, NewMeta::default(), &Principal::User),
        Err(VaultError::Full { limit: MAX_ENTRIES })
    ));
    assert_eq!(f.vault.list().unwrap().len(), MAX_ENTRIES);
}

#[test]
fn entries_without_their_key_are_refused_not_rekeyed() {
    let f = fixture();
    store(&f);
    let mut batch = Batch::default();
    batch.delete(Family::Vault, crate::keyring::row_key(1));
    f.rows.write(batch).unwrap();
    assert!(matches!(
        f.vault
            .use_secret(&render(), &context("render-network", "a")),
        Err(VaultError::MissingKey { .. })
    ));
    let other = EntryName::new("other").unwrap();
    assert!(matches!(
        f.vault.put(
            &other,
            &SecretValue::generic("v"),
            NewMeta::default(),
            &Principal::User
        ),
        Err(VaultError::MissingKey { .. })
    ));
}

#[test]
fn nothing_printed_or_audited_holds_the_value() {
    let f = fixture();
    let value = SecretValue::login("alice-user", SECRET);
    f.vault
        .put(&render(), &value, NewMeta::default(), &Principal::User)
        .unwrap();
    f.vault
        .use_secret(&render(), &context("render-network", "a"))
        .unwrap();
    let denied = f
        .vault
        .use_secret(&render(), &context("runpod", "a"))
        .unwrap_err();
    let shown = format!(
        "{:?} {:?} {:?} {denied} {denied:?}",
        f.vault,
        f.vault.list().unwrap(),
        f.vault.audit(&AuditFilter::default()).unwrap(),
    );
    for part in [SECRET, "alice-user"] {
        assert!(!shown.contains(part), "{part} in {shown}");
    }
    for (_, bytes) in f.rows.scan(Family::Audit, &[]).unwrap() {
        assert!(!String::from_utf8_lossy(&bytes).contains(SECRET));
    }
    let meta = f.rows.scan(Family::Vault, b"meta/").unwrap();
    assert!(!String::from_utf8_lossy(&meta[0].1).contains("alice-user"));
}
