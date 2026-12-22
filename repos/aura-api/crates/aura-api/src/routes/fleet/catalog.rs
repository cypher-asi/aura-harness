//! A static slot roster (`AURA_API_CLOUD_SLOTS`) is authoritative when
//! configured; its runners run the release CI published. Otherwise use the
//! authenticated tenant's database grants and their main channel or
//! private build receipt. No release is ever configured.
use super::{binding, channel::Catalog, AppState, Error, Slots};
use crate::cloud_hubs::{release, CloudHubs};
use aura_db::{FleetSelection, Tenant, TenantTx};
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

fn approved_pin(selection: FleetSelection) -> Result<String, Error> {
    match selection {
        FleetSelection::Missing => Err(Error::RunnerGrantMissing),
        FleetSelection::Conflict => Err(Error::RunnerGrantConflict),
        FleetSelection::Selected(pin) => Ok(pin),
    }
}

/// Only for privileged runners. No release source can grant capacity.
pub(super) async fn for_pool(
    state: &AppState,
    hubs: &CloudHubs,
    account: Tenant,
    github_id: u64,
) -> Result<Catalog, Error> {
    if hubs.slots.is_some() {
        return Err(super::enrollment_refused("static_slots_configured"));
    }
    let github_id = i64::try_from(github_id).map_err(|_| Error::Fleet)?;
    let db = state
        .runner_pool
        .as_ref()
        .ok_or(Error::RunnerPoolUnavailable)?;
    let pin = {
        let mut tx = TenantTx::begin(db, account).await?;
        let pin = approved_pin(aura_db::fleet_selection(&mut tx, Some(github_id)).await?)?;
        if let Some(channel) = aura_db::FleetChannel::find(&mut tx, &pin).await? {
            return channel
                .enabled
                .then_some(Catalog::Main(channel))
                .ok_or(Error::RunnerReleaseUnavailable);
        }
        pin
    };
    let store = state
        .uploads
        .as_deref()
        .ok_or(Error::RunnerReleaseUnavailable)?;
    tokio::time::timeout(std::time::Duration::from_secs(3), fixed(store, &pin))
        .await
        .map_err(|_| Error::NoRelease)?
}

/// A configured private receipt takes precedence, even when invalid.
async fn fixed(store: &crate::blob::BlobStore, pin: &str) -> Result<Catalog, Error> {
    let key = release::key(pin).ok_or(Error::RunnerReleaseUnavailable)?;
    match store
        .get(&key, release::MAX_RECEIPT)
        .await
        .map_err(|_| Error::NoRelease)?
    {
        Some(bytes) => release::checked(&bytes, pin)
            .map(Catalog::Fixed)
            .ok_or(Error::RunnerReleaseUnavailable),
        None => super::images::approved(store, pin)
            .await
            .map(Catalog::Image)
            .map_err(|_| Error::RunnerReleaseUnavailable),
    }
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
    use axum::{http::StatusCode, response::IntoResponse, routing::get, Json, Router};
    use serde_json::json;

    #[tokio::test]
    async fn grant_refusals_are_distinct_private_and_actionable() {
        for (selection, code) in [
            (FleetSelection::Missing, "RUNNER_GRANT_MISSING"),
            (FleetSelection::Conflict, "RUNNER_GRANT_CONFLICT"),
        ] {
            let response = approved_pin(selection).unwrap_err().into_response();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
            assert_eq!(response.headers()["cache-control"], "no-store");
            let bytes = axum::body::to_bytes(response.into_body(), 4096)
                .await
                .unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["error"]["code"], code);
            assert!(body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("operator"));
        }
    }

    async fn store(app: Router) -> crate::blob::BlobStore {
        use crate::config::{BlobConfig, Secret};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let config = BlobConfig {
            read_write_token: Secret::new("fixture"),
            store_id: "Store01".into(),
            timeout: std::time::Duration::from_secs(3),
        };
        crate::blob::BlobStore::with_urls(&config, &origin, &origin).unwrap()
    }

    #[tokio::test]
    async fn fixed_grant_reuses_only_an_exact_ci_capture_without_a_private_receipt() {
        let pin = "b".repeat(64);
        let image = json!({"build":"a".repeat(16), "commit":"d".repeat(40), "sha256":pin,
            "snapshot":{"id":"approved", "version":1, "name":"fixture"}});
        let app = Router::new().route(
            "/cloud-images/v2/builds/{file}",
            get(async move || Json(image)),
        );
        let blobs = store(app.clone()).await;
        let catalog = fixed(&blobs, &pin).await.unwrap();
        assert_eq!(catalog.pin(), pin);
        catalog.check_slot("runner", "approved").unwrap();
        assert!(catalog.check_slot("runner", "other").is_err());
        let installed = catalog.installed("runner").unwrap();
        assert_eq!(installed.sha256, pin);
        assert!(installed.source.is_none());
        assert!(fixed(&blobs, &"c".repeat(64)).await.is_err());
        let invalid = app.route("/fleet-releases/v1/{file}", get(async || "bad receipt"));
        assert!(fixed(&store(invalid).await, &pin).await.is_err());
    }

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
