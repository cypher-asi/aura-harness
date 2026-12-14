//! Static deployment catalogs are authoritative when configured. Otherwise
//! use the authenticated tenant's database grants and private build receipt.
use super::denial::Denial;
use super::{binding, channel::Catalog, AppState, Error, Slots};
use crate::cloud_hubs::{release, CloudBuildSource, CloudHubs};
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

fn releases(raw: &str) -> Result<BTreeMap<String, CloudBuildSource>, Error> {
    let Unique(entries) =
        serde_json::from_str::<Unique<CloudBuildSource>>(raw).map_err(|_| Error::NoRelease)?;
    let mut pins = BTreeMap::new();
    for (subject, r) in &entries {
        let pin = (&r.sha256, &r.commit);
        if subject.trim().is_empty()
            || r.check().is_err()
            || !matches!(r.commit.len(), 40 | 64)
            || pins.insert(&r.build, pin).is_some_and(|old| old != pin)
        {
            return Err(Error::NoRelease);
        }
    }
    Ok(entries)
}

pub(in crate::routes) fn approved(
    hubs: &CloudHubs,
    subject: &str,
) -> Result<CloudBuildSource, Error> {
    releases(hubs.releases.as_ref().ok_or(Error::NoRelease)?.expose())?
        .remove(subject)
        .ok_or(Error::NoRelease)
}

/// Fleet only: an agent or runner grant must never authorize a hub.
pub(super) async fn for_pool(
    state: &AppState,
    hubs: &CloudHubs,
    subject: &str,
    account: Tenant,
    github_id: Option<u64>,
) -> Result<Catalog, Error> {
    if hubs.slots.is_some() {
        return Err(Denial::StaticCatalogConfigured.refuse());
    }
    if hubs.releases.is_some() {
        return approved(hubs, subject)
            .map(Catalog::Fixed)
            .map_err(|_| Denial::FixedReleaseUnavailable.refuse());
    }
    let github_id = github_id
        .map(i64::try_from)
        .transpose()
        .map_err(|_| Denial::InvalidGithubLink.refuse())?;
    let pin = {
        let db = state
            .runner_pool
            .as_ref()
            .ok_or_else(|| Denial::PoolMissing.refuse())?;
        let mut tx = TenantTx::begin(db, account).await?;
        let pin = match aura_db::fleet_pin_selection(&mut tx, github_id).await? {
            aura_db::FleetPin::Selected(pin) => pin,
            aura_db::FleetPin::NoEligibleGrant => return Err(Denial::NoEligibleGrant.refuse()),
            aura_db::FleetPin::Conflict => return Err(Denial::ConflictingPins.refuse()),
        };
        if let Some(channel) = aura_db::FleetChannel::find(&mut tx, &pin).await? {
            return channel
                .enabled
                .then_some(Catalog::Main(channel))
                .ok_or_else(|| Denial::ChannelDisabled.refuse());
        }
        pin
    };
    let store = state
        .uploads
        .as_ref()
        .ok_or_else(|| Denial::ReceiptStoreMissing.refuse())?;
    let key = release::key(&pin).ok_or_else(|| Denial::InvalidPin.refuse())?;
    let bytes = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        store.get(&key, release::MAX_RECEIPT),
    )
    .await
    .map_err(|_| Error::NoRelease)?
    .map_err(|_| Error::NoRelease)?
    .ok_or_else(|| Denial::ReceiptMissing.refuse())?;
    release::checked(&bytes, &pin)
        .map(Catalog::Fixed)
        .ok_or_else(|| Denial::ReceiptInvalid.refuse())
}

pub(super) fn enrollment(
    hubs: &CloudHubs,
    subject: &str,
) -> Result<(Slots, CloudBuildSource), Error> {
    let (Some(slots), Some(builds)) = (&hubs.slots, &hubs.releases) else {
        tracing::warn!(
            parent: None,
            slots_configured = hubs.slots.is_some(),
            releases_configured = hubs.releases.is_some(),
            "Managed fleet enrollment inputs missing"
        );
        return Err(Denial::StaticInputsMissing.refuse());
    };
    register(slots.expose(), builds.expose(), subject)
}

fn register(slots: &str, builds: &str, subject: &str) -> Result<(Slots, CloudBuildSource), Error> {
    let (slots, release) =
        validate(slots, builds, subject).map_err(|_| Denial::StaticCatalogInvalid.refuse())?;
    if slots.is_empty() {
        return Err(Denial::StaticSlotsMissing.refuse());
    }
    Ok((
        slots,
        release.ok_or_else(|| Denial::StaticReleaseMissing.refuse())?,
    ))
}

fn validate(
    slots: &str,
    builds: &str,
    subject: &str,
) -> Result<(Slots, Option<CloudBuildSource>), Error> {
    let Unique(roster) =
        serde_json::from_str::<Unique<Unique<Unique<String>>>>(slots).map_err(|_| Error::Fleet)?;
    let mut releases = releases(builds).map_err(|_| Error::Fleet)?;
    let mut names = BTreeSet::new();
    let mut selected = Slots::new();
    for (owner, Unique(entries)) in roster {
        let release = releases.get(&owner).ok_or(Error::Fleet)?;
        for (name, Unique(mut labels)) in entries {
            if !names.insert(name.clone())
                || releases.values().any(|r| r.holder == name)
                || labels.contains_key("aura.user")
                || labels.contains_key("aura.managed")
                || labels
                    .insert("aura.release".into(), release.sha256.clone())
                    .is_some()
            {
                return Err(Error::Fleet);
            }
            binding(&name, &labels, "validation")?;
            if owner == subject {
                selected.insert(name, labels);
            }
        }
    }
    Ok((selected, releases.remove(subject)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn registration_rejects_ambiguous_or_unpinned_slots() {
        let build = json!({"build":"a".repeat(16),"sha256":"b".repeat(64),"commit":"c".repeat(40),"holder":"source","capability":"d".repeat(64)});
        let mut catalog = json!({"one":build,"two":build});
        let valid = r#"{"one":{"slot":{"aura.role":"agent"}}}"#;
        let raw = catalog.to_string();
        assert!(register(valid, &raw, "one").is_ok());
        assert!(register(valid, &raw, "two").is_err());
        for bad in [
            r#"{"one":{"slot":{"aura.role":"agent","aura.role":"queue-runner"}}}"#,
            r#"{"one":{"slot":{"aura.role":"agent"}},"two":{"slot":{"aura.role":"agent"}}}"#,
            r#"{"one":{"source":{"aura.role":"agent"}}}"#,
        ] {
            assert!(register(bad, &raw, "one").is_err());
        }
        catalog["two"]["sha256"] = json!("e".repeat(64));
        assert!(register(valid, &catalog.to_string(), "one").is_err());
        assert!(register(valid, "{}", "one").is_err());
    }
}
