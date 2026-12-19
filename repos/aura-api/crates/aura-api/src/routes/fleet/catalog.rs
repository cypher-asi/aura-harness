//! A static slot roster (`AURA_API_CLOUD_SLOTS`) is authoritative when
//! configured; its runners run the release CI published. Otherwise use the
//! authenticated tenant's database grants and their main channel or
//! private build receipt. No release is ever configured.
use super::{binding, channel::Catalog, AppState, Error, Slots};
use crate::cloud_hubs::{release, CloudHubs};
use aura_db::{Tenant, TenantTx};
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;

struct Unique<T>(BTreeMap<String, T>);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Unique<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Map<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Map<T> {
            type Value = Unique<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("unique registration keys")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
                let mut out = BTreeMap::new();
                while let Some((k, v)) = input.next_entry()? {
                    if out.insert(k, v).is_some() {
                        return Err(serde::de::Error::custom("duplicate registration"));
                    }
                }
                Ok(Unique(out))
            }
        }
        d.deserialize_map(Map(PhantomData))
    }
}

/// Only for privileged runners. Agent and hub launches do not use runner policy.
pub(super) async fn for_pool(
    state: &AppState,
    hubs: &CloudHubs,
    account: Tenant,
    github_id: u64,
) -> Result<Catalog, Error> {
    if hubs.slots.is_some() {
        return Err(super::enrollment_refused("static_slots_configured"));
    }
    let github_id = i64::try_from(github_id)
        .map_err(|_| super::enrollment_refused("github_id_out_of_range"))?;
    let pin = {
        let db = state
            .runner_pool
            .as_ref()
            .ok_or_else(|| super::enrollment_refused("pool_missing"))?;
        let mut tx = TenantTx::begin(db, account).await?;
        let pin = aura_db::fleet_pin(&mut tx, Some(github_id))
            .await?
            .ok_or(Error::Fleet)?;
        if let Some(channel) = aura_db::FleetChannel::find(&mut tx, &pin).await? {
            return channel
                .enabled
                .then_some(Catalog::Main(channel))
                .ok_or_else(|| super::enrollment_refused("channel_disabled"));
        }
        pin
    };
    let store = state
        .uploads
        .as_ref()
        .ok_or_else(|| super::enrollment_refused("receipt_store_missing"))?;
    let key = release::key(&pin).ok_or_else(|| super::enrollment_refused("receipt_key_invalid"))?;
    let bytes = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        store.get(&key, release::MAX_RECEIPT),
    )
    .await
    .map_err(|_| Error::NoRelease)?
    .map_err(|_| Error::NoRelease)?
    .ok_or_else(|| super::enrollment_refused("receipt_missing"))?;
    release::checked(&bytes, &pin)
        .map(Catalog::Fixed)
        .ok_or_else(|| super::enrollment_refused("receipt_invalid"))
}

/// The caller's slots in the static roster, validated as a whole: a
/// malformed or ambiguous roster refuses everyone. Release labels are the
/// API's own, so the roster may not set them.
pub(super) fn enrollment(hubs: &CloudHubs, subject: &str) -> Result<Slots, Error> {
    let Some(slots) = &hubs.slots else {
        tracing::warn!(parent: None, "Managed fleet slot roster missing");
        return Err(Error::Fleet);
    };
    register(slots.expose(), subject)
}

fn register(slots: &str, subject: &str) -> Result<Slots, Error> {
    let slots = validate(slots, subject)
        .inspect_err(|_| tracing::warn!(parent: None, "Invalid managed fleet slot roster"))?;
    if slots.is_empty() {
        tracing::warn!(parent: None, "No managed fleet slots enrolled for the caller");
        return Err(Error::Fleet);
    }
    Ok(slots)
}

fn validate(slots: &str, subject: &str) -> Result<Slots, Error> {
    let Unique(roster) =
        serde_json::from_str::<Unique<Unique<Unique<String>>>>(slots).map_err(|_| Error::Fleet)?;
    let mut names = BTreeSet::new();
    let mut selected = Slots::new();
    for (owner, Unique(entries)) in roster {
        for (name, Unique(labels)) in entries {
            if !names.insert(name.clone())
                || ["aura.user", "aura.managed", RELEASE, BUILD]
                    .iter()
                    .any(|key| labels.contains_key(*key))
            {
                return Err(Error::Fleet);
            }
            binding(&name, &labels, "validation")?;
            if owner == subject {
                selected.insert(name, labels);
            }
        }
    }
    Ok(selected)
}

/// The labels a static runner records its release under.
pub(super) const RELEASE: &str = "aura.release";
pub(super) const BUILD: &str = "aura.build";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_rejects_ambiguous_or_release_labelled_slots() {
        let valid = r#"{"one":{"slot":{"aura.role":"agent"}}}"#;
        assert_eq!(register(valid, "one").unwrap().len(), 1);
        assert!(register(valid, "two").is_err(), "no slot of its own");
        for bad in [
            r#"{"one":{"slot":{"aura.role":"agent","aura.role":"queue-runner"}}}"#,
            r#"{"one":{"slot":{"aura.role":"agent"}},"two":{"slot":{"aura.role":"agent"}}}"#,
            r#"{"one":{"slot":{"aura.role":"agent","aura.release":"x"}}}"#,
            r#"{"one":{"slot":{"aura.role":"agent","aura.build":"x"}}}"#,
            r#"{"one":{"slot":{"aura.role":"agent","aura.user":"x"}}}"#,
            r#"{"one":{"slot":{"aura.role":"hub"}}}"#,
            "{}",
        ] {
            assert!(register(bad, "one").is_err(), "{bad}");
        }
    }
}
