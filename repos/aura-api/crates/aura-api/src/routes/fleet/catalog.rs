//! Operator registration is a pair of private, immutable deployment inputs.
//! Reject the whole snapshot on ambiguity, even outside the requesting tenant.
use super::{binding, Error, Slots};
use crate::cloud_hubs::{CloudBuildSource, CloudHubs};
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

pub(super) fn enrollment(
    hubs: &CloudHubs,
    subject: &str,
) -> Result<(Slots, CloudBuildSource), Error> {
    let slots = hubs.slots.as_ref().ok_or(Error::Fleet)?.expose();
    let builds = hubs.releases.as_ref().ok_or(Error::Fleet)?.expose();
    register(slots, builds, subject)
}

fn register(slots: &str, builds: &str, subject: &str) -> Result<(Slots, CloudBuildSource), Error> {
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
    if selected.is_empty() {
        return Err(Error::Fleet);
    }
    Ok((selected, releases.remove(subject).ok_or(Error::Fleet)?))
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
