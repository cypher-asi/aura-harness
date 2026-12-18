//! What a refusal of a kept `/vms` action means, as a [`LaunchFailure`]
//! beside its old `error.code` (B2 of `docs/cloud-boot/`). Only the stages
//! the kept actions can refuse at; the launch stages left with the
//! one-request path (B9).
use aura_launch::wire::messages::{self, AccessRule};
use aura_launch::wire::{Ident, LaunchFailure, Phase};

/// The failure a refusal at `stage` stands for; `None` for a stage with
/// nothing to add. `vm` is the machine the request was about, when known.
pub(super) fn explain(stage: &str, vm: Option<&str>) -> Option<LaunchFailure> {
    Some(match stage {
        "github_link_missing" => messages::access_denied(AccessRule::NoGithubLink),
        "writer_denied" => messages::access_denied(AccessRule::NotAllowedOrWriter),
        "github_configuration" | "github_link_lookup" | "writer_lookup" => {
            messages::access_unavailable()
        }
        "reservation_occupied" => messages::slot_conflict(Phase::Reserve, &Ident::parse(vm?).ok()?),
        "model_access" => messages::model_access(false),
        _ => return None,
    })
}
