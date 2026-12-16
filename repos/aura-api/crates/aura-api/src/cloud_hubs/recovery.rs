//! Operator enrollment is configuration; authority lives only on the reservation.
use super::{BoxdError, NewHubVm};
use crate::config::{is_sha256, Secret};
use serde::Deserialize;

#[derive(Clone, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Seed {
    pub org: aura_db::Uuid,
    pub user: aura_db::Uuid,
    pub member: String,
    pub commit: String,
    pub branch: String,
    pub size: u64,
    pub digest: String,
}

#[derive(PartialEq, Eq)]
pub(crate) struct Allocation {
    pub tenant: aura_db::Tenant,
    pub slot: NewHubVm,
    pub instance: String,
    pub seed_grant: String,
}

/// Absent enrollment means no helper invocation and no grant authority.
#[derive(Default)]
pub struct Recovery {
    pub(crate) seed: Option<Seed>,
}

impl Recovery {
    pub(super) fn configured(config: Option<&Secret>) -> Result<Self, BoxdError> {
        let Some(text) = config else {
            return Ok(Self::default());
        };
        let invalid = || BoxdError::PermissionDenied {
            op: "recovery enrollment",
        };
        let seed: Seed = serde_json::from_str(text.expose()).map_err(|_| invalid())?;
        if !is_sha256(&seed.member)
            || !is_sha256(&seed.digest)
            || seed.size == 0
            || !seed.branch.starts_with("aura/")
            || !crate::github::flow::plain_branch(&seed.branch)
            || seed.commit.len() != 40
            || !seed.commit.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid());
        }
        Ok(Self { seed: Some(seed) })
    }
}
