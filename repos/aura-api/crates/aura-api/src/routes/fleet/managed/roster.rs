//! A static-roster runner is made from the release CI published and keeps
//! it. The release is recorded in the machine's labels, which only the API
//! sets, and bound again by its sealed installation receipt, so a newer
//! publish never orphans a bound runner.
use super::super::catalog::{BUILD, RELEASE};
use super::super::channel::Version;
use super::super::images;
use super::{AppState, CloudHubs, Error, NewHubVm};
use std::collections::BTreeMap;

/// `slot` with its release labels, and that release: the one an existing
/// machine was made from, else the one published now.
///
/// # Errors
/// [`Error::NoRelease`] for a new machine while no release is published;
/// [`Error::Fleet`] when boxd can't say or a machine names no release.
pub(super) async fn release(
    state: &AppState,
    hubs: &CloudHubs,
    mut slot: NewHubVm,
) -> Result<(NewHubVm, Version), Error> {
    let existing = hubs
        .boxd
        .get(&slot.name)
        .await
        .map_err(|_| Error::Managed(super::Reason::Instance))?;
    let version = match existing {
        Some(vm) => installed(&vm.labels)?,
        None => images::published(state, hubs).await?.into(),
    };
    slot.labels.insert(RELEASE.into(), version.sha256.clone());
    slot.labels.insert(BUILD.into(), version.build.clone());
    Ok((slot, version))
}

/// The release a made machine records. It needs no download source: it is
/// never installed again.
fn installed(labels: &BTreeMap<String, String>) -> Result<Version, Error> {
    let hex = |value: &str, len: usize| {
        value.len() == len
            && value
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    };
    let sha256 = labels.get(RELEASE).filter(|s| hex(s, 64));
    let build = labels.get(BUILD).filter(|b| hex(b, 16));
    match (sha256, build) {
        (Some(sha256), Some(build)) => Ok(Version {
            build: build.clone(),
            sha256: sha256.clone(),
            source: None,
        }),
        _ => Err(Error::Fleet),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_made_runner_keeps_only_a_well_formed_recorded_release() {
        let labels = |pairs: &[(&str, String)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_string(), v.clone()))
                .collect()
        };
        let good = labels(&[(RELEASE, "b".repeat(64)), (BUILD, "a".repeat(16))]);
        let version = installed(&good).unwrap();
        assert_eq!(
            (version.sha256, version.build),
            ("b".repeat(64), "a".repeat(16))
        );
        assert!(version.source.is_none());
        for bad in [
            labels(&[(RELEASE, "b".repeat(64))]),
            labels(&[(BUILD, "a".repeat(16))]),
            labels(&[(RELEASE, "B".repeat(64)), (BUILD, "a".repeat(16))]),
            labels(&[(RELEASE, "b".repeat(64)), (BUILD, "a".repeat(15))]),
        ] {
            assert!(installed(&bad).is_err(), "{bad:?}");
        }
    }
}
