//! Phase 2, preflight: is everything launch needs there before anything
//! is made? The schema, the published release, its snapshot, and the API
//! key's reach to the account's machines. Read only; nothing to clean.

use super::{timed, Env};
use crate::provider::Fault;
use crate::record::Release;
use crate::wire::messages::{self, Prerequisite, ProviderOp, ProviderStatus};
use crate::wire::{Ident, LaunchFailure, Phase};

/// The schema version launch needs: migration 0013, ordinals with no
/// ceiling at 63 (0012 added `vm_launches`).
pub const SCHEMA_NEEDED: u32 = 13;
/// Seconds each preflight call may take.
const CALL_SECS: u32 = 5;

/// What aura-api read before the launch: the database schema it applied
/// and the release CI published (`POST /v1/cloud/images`), the same for
/// every account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prerequisites {
    pub schema: u32,
    pub release: Option<Release>,
}

/// The release to pin, or the missing prerequisite.
///
/// # Errors
/// `SERVICE_NOT_READY` naming it; `PROVIDER_UNAVAILABLE` when boxd did not
/// answer.
pub(crate) async fn preflight(
    env: Env<'_>,
    prerequisites: &Prerequisites,
    primary: &Ident,
) -> Result<Release, LaunchFailure> {
    if prerequisites.schema < SCHEMA_NEEDED {
        return Err(messages::service_not_ready(&Prerequisite::Schema {
            found: prerequisites.schema,
            needed: SCHEMA_NEEDED,
        }));
    }
    let release = prerequisites
        .release
        .clone()
        .ok_or_else(|| messages::service_not_ready(&Prerequisite::NoRelease))?;
    let snapshot = Ident::parse_or(&release.snapshot.name, "release-snapshot");
    match timed(
        ProviderOp::GetSnapshot,
        CALL_SECS,
        env.provider.snapshot_ready(&release.snapshot),
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => {
            return Err(messages::service_not_ready(
                &Prerequisite::SnapshotBuilding { snapshot },
            ))
        }
        Err(error) => return Err(super::provider_failure(Phase::Preflight, error, &snapshot)),
    }
    reach(env, primary).await?;
    Ok(release)
}

/// One read of the account's primary name proves the key may read the
/// account's machines.
async fn reach(env: Env<'_>, primary: &Ident) -> Result<(), LaunchFailure> {
    match timed(
        ProviderOp::GetVm,
        CALL_SECS,
        env.provider.get(primary.as_str()),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(error) => match error.fault {
            Fault::Refused(
                status @ (ProviderStatus::PermissionDenied | ProviderStatus::Unauthenticated),
            ) => Err(messages::service_not_ready(&Prerequisite::ProviderReach {
                op: ProviderOp::GetVm,
                status,
                vm: primary.clone(),
            })),
            _ => Err(super::provider_failure(Phase::Preflight, error, primary)),
        },
    }
}

#[cfg(test)]
mod tests;
