//! Recovery enrollment of machines the launch routes made
//! (`docs/cloud-boot/phases.md`, secure): only for the instance a launch
//! created and recorded, never a legacy machine or one found by label.
//!
//! The old path draws a random bearer per fresh bootstrap and can enroll
//! only in that one request. A launch enrolls as a re-runnable step, so
//! its bearer is derived per generation from aura-api's hub signing key:
//! independent of the client, the same on every run, and never stored.

use super::*;
use crate::hub_auth::HubSigner;
use std::collections::BTreeMap;

/// The recovery bearer of the machine of `generation`.
pub(in crate::routes) fn launch_bearer(signer: &HubSigner, generation: &str) -> Option<Secret> {
    let claims = json!({"purpose": "aura-launch recovery bearer v1", "generation": generation});
    let signed = signer.sign_with_typ("aura-launch-recovery", &claims).ok()?;
    Some(Secret::new(
        blake3::hash(signed.as_bytes()).to_hex().to_string(),
    ))
}

/// The label that makes `member`'s machine enrollable, when the tenant and
/// member are the configured recovery seed's; none otherwise.
pub(in crate::routes) fn launch_labels(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    member: &str,
    bearer: Option<&Secret>,
) -> BTreeMap<String, String> {
    let configured = hubs.recovery.seed.as_ref().is_some_and(|seed| {
        seed.org == tenant.org_id && seed.user == tenant.user_id && seed.member == member
    });
    match bearer {
        Some(bearer) if configured => BTreeMap::from([(
            HASH.to_owned(),
            blake3::hash(bearer.expose().as_bytes())
                .to_hex()
                .to_string(),
        )]),
        _ => BTreeMap::new(),
    }
}

/// Enroll the launched machine `instance` described by `slot`. Already
/// enrolled for this generation is success, so a re-run attaches once;
/// a machine without the recovery label has nothing to enroll.
pub(in crate::routes) async fn enroll_launched(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    slot: &NewHubVm,
    instance: &str,
    node_token: &str,
    bearer: &Secret,
) -> Result<(), Error> {
    if !slot.labels.contains_key(HASH) {
        return Ok(());
    }
    let generation = slot.labels.get(GENERATION).ok_or(Error::Fleet)?;
    if original(hubs, tenant, &slot.name, generation).await.is_ok() {
        return Ok(());
    }
    provision_with(hubs, tenant, slot, instance, bearer, node_token).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bearer_is_the_same_per_generation_and_secret_to_the_signer() {
        let signer = HubSigner::from_seed(&[9; 32]);
        let one = launch_bearer(&signer, &"a".repeat(64)).unwrap();
        let again = launch_bearer(&signer, &"a".repeat(64)).unwrap();
        let other = launch_bearer(&signer, &"b".repeat(64)).unwrap();
        let elsewhere = launch_bearer(&HubSigner::from_seed(&[8; 32]), &"a".repeat(64)).unwrap();
        assert_eq!(
            one.expose(),
            again.expose(),
            "a re-run finds the same bearer"
        );
        assert_ne!(one.expose(), other.expose());
        assert_ne!(
            one.expose(),
            elsewhere.expose(),
            "it depends on the server's key"
        );
        assert!(is_sha256(one.expose()));
    }
}
