//! A channel authorizes a specific private publisher, not a machine name.
//! Consult it only for new launches. A bound machine never follows a new tip.
use super::denial::Denial;
use super::{CloudHubs, Error, VmStatus, LABEL_ROLE, ROLE_BUILD_PROVIDER};
use crate::cloud_hubs::{release, CloudBuildSource};
use aura_db::{FleetChannel, TenantTx};
use std::time::Duration;

pub(super) enum Catalog {
    Fixed(CloudBuildSource),
    Main(FleetChannel),
}

/// Bound versions need no download credential. Only a fresh allocation
/// can obtain the corresponding source.
pub(super) struct Version {
    pub build: String,
    pub sha256: String,
    pub source: Option<CloudBuildSource>,
}

impl From<CloudBuildSource> for Version {
    fn from(source: CloudBuildSource) -> Self {
        Self {
            build: source.build.clone(),
            sha256: source.sha256.clone(),
            source: Some(source),
        }
    }
}

impl Catalog {
    pub fn pin(&self) -> &str {
        match self {
            Self::Fixed(r) => &r.sha256,
            Self::Main(c) => &c.pin,
        }
    }

    pub fn holder(&self) -> &str {
        match self {
            Self::Fixed(r) => &r.holder,
            Self::Main(c) => &c.holder,
        }
    }

    pub fn installed(&self, name: &str) -> Result<Version, Error> {
        let (build, sha256) = match self {
            Self::Fixed(r) => (&r.build, &r.sha256),
            Self::Main(c) => {
                let pair = c
                    .versions
                    .get(name)
                    .ok_or_else(|| Denial::BoundVersionMissing.refuse())?;
                (&pair.0, &pair.1)
            }
        };
        Ok(Version {
            build: build.clone(),
            sha256: sha256.clone(),
            source: None,
        })
    }

    pub async fn latest(&self, hubs: &CloudHubs) -> Result<CloudBuildSource, Error> {
        match self {
            Self::Fixed(r) => Ok(r.clone()),
            Self::Main(c) => read_published(hubs, c).await,
        }
    }

    pub async fn record(
        &self,
        tx: &mut TenantTx,
        machine: &str,
        source: &CloudBuildSource,
    ) -> Result<(), Error> {
        if let Self::Main(c) = self {
            if !c.record(tx, machine, &source.build, &source.sha256).await? {
                return Err(Error::Fleet);
            }
        }
        Ok(())
    }
}

#[derive(serde::Deserialize)]
struct Published {
    repository_id: u64,
    target: String,
    protocol: u32,
    #[serde(flatten)]
    source: CloudBuildSource,
}

async fn read_published(hubs: &CloudHubs, c: &FleetChannel) -> Result<CloudBuildSource, Error> {
    let (vm, id) = hubs
        .boxd
        .runner_instance(&c.holder)
        .await
        .map_err(|_| Error::NoRelease)?;
    if !c.enabled {
        return Err(Denial::ChannelDisabled.refuse());
    }
    if id != c.instance_id
        || id == vm.name
        || id.trim().is_empty()
        || vm.name != c.holder
        || !vm.isolated
        || vm.shared
        || vm.status != VmStatus::Running
        || !vm.has_label(LABEL_ROLE, ROLE_BUILD_PROVIDER)
    {
        return Err(Denial::PublisherMismatch.refuse());
    }
    super::bootstrap::domain(&vm).map_err(|_| Denial::PublisherDomainInvalid.refuse())?;
    // A fixed private receipt from the provider, by immutable ID. Never
    // request its cache index, signing key or a device-selected path.
    let out = hubs
        .boxd
        .exec(
            &id,
            "cat /home/boxd/aura-builds/main-v1.json",
            None,
            Duration::from_secs(4),
        )
        .await
        .map_err(|_| Error::NoRelease)?;
    if !out.success() || out.stdout.len() > release::MAX_RECEIPT {
        return Err(Error::NoRelease);
    }
    let receipt: Published = serde_json::from_slice(&out.stdout).map_err(|_| Error::NoRelease)?;
    let source = receipt.source;
    if receipt.repository_id != 1_127_937_869
        || receipt.target != "main"
        || receipt.protocol != 2
        || source.commit.len() != 40
        || source.holder != c.holder
        || source.check().is_err()
    {
        return Err(Error::NoRelease);
    }
    Ok(source)
}
