//! What an old `/vms` refusal means, as a [`LaunchFailure`] (B2 of
//! `docs/cloud-boot/`). The old `error.code` stays as it was, for old
//! clients; this adds `phase`, `message`, `next` and `cleanup` beside it,
//! following `errors.md`, "Old codes, mapped". Removed with the old path.

use aura_launch::wire::messages::{
    self, AccessRule, MachineState, Prerequisite, ProviderFault, ProviderOp, ProviderStatus,
    Remaining, RequestField, SecureStep,
};
use aura_launch::wire::{CleanupState, Ident, LaunchFailure, Next, Phase};

mod model;

/// Where and how a request was refused: what [`explain`] reads.
#[derive(Debug, Clone, Copy)]
pub(super) struct Refused<'a> {
    /// The stage reached.
    pub(super) stage: &'a str,
    /// The operation within a model stage, when one was begun.
    pub(super) operation: Option<&'a str>,
    /// The exit status of the command on the node that failed, if one did.
    pub(super) exit_code: Option<i32>,
    /// What the rollback left.
    pub(super) cleanup: &'a str,
    /// The machine the request was about, when one was known.
    pub(super) vm: Option<&'a str>,
}

impl<'a> Refused<'a> {
    /// A refusal at `stage` that began no operation and ran no command.
    #[cfg(test)]
    pub(super) const fn at(stage: &'a str, cleanup: &'a str, vm: Option<&'a str>) -> Self {
        Self {
            stage,
            operation: None,
            exit_code: None,
            cleanup,
            vm,
        }
    }
}

/// The failure `refused` stands for, with what its cleanup left; `None`
/// for a stage that is not part of launching or selecting a model.
pub(super) fn explain(refused: Refused<'_>) -> Option<LaunchFailure> {
    let Refused {
        stage,
        operation,
        exit_code,
        cleanup,
        vm,
    } = refused;
    let vm = vm.and_then(|name| Ident::parse(name).ok());
    if let Some(failure) = model::failure(stage, operation, exit_code, vm.as_ref()) {
        return Some(failure);
    }
    let failure = match &vm {
        Some(vm) => machine_stage(stage, vm).or_else(|| account_stage(stage))?,
        None => account_stage(stage)?,
    };
    Some(with_cleanup(failure, cleanup, vm))
}

/// Stages about the account and request, which need no machine.
fn account_stage(stage: &str) -> Option<LaunchFailure> {
    Some(match stage {
        "github_link_missing" => messages::access_denied(AccessRule::NoGithubLink),
        "writer_denied" => messages::access_denied(AccessRule::NoGrantNotWriter),
        "github_configuration" | "github_link_lookup" | "writer_lookup" => {
            messages::access_unavailable()
        }
        "owner_mismatch" => messages::request_invalid(RequestField::Owner),
        "name_mismatch" => messages::request_invalid(RequestField::Name),
        "slot_validation" => messages::request_invalid(RequestField::Member),
        "digest_mismatch" => messages::release_changed(),
        "capacity" => messages::capacity_exhausted(&[]),
        "image_selection" | "snapshot_ready" => {
            messages::service_not_ready(&Prerequisite::NoRelease)
        }
        "plan_validation" => messages::plan_setup_failed(&selected(), true),
        "plan_setup" | "plan_attachment" => messages::plan_setup_failed(&selected(), false),
        _ => return None,
    })
}

/// Stages about one machine, whose message names it.
fn machine_stage(stage: &str, vm: &Ident) -> Option<LaunchFailure> {
    Some(match stage {
        "member_placed" => messages::member_already_placed(None, vm, MachineState::Unknown),
        "namesake_exists" | "reservation_occupied" => messages::slot_conflict(Phase::Reserve, vm),
        "namesake_lookup" => messages::provider_unavailable(
            Phase::Reserve,
            ProviderOp::GetVm,
            ProviderFault::Unreachable,
            vm,
        ),
        "restore" => messages::provider_refused(
            Phase::Create,
            ProviderOp::CreateVm,
            ProviderStatus::Other,
            vm,
        ),
        "restore_binding" | "domain" => messages::slot_conflict(Phase::Boot, vm),
        "running" | "running_recheck" => messages::provider_unavailable(
            Phase::Boot,
            ProviderOp::GetVm,
            ProviderFault::Unreachable,
            vm,
        ),
        // The old path polls 10 times, 400 ms apart.
        "running_timeout" => messages::boot_timeout(vm, MachineState::Starting, 4),
        "node_exec" | "node_start" => {
            messages::node_start_failed(vm, None, &aura_launch::wire::MaskedTail::default())
        }
        "claim" | "plan_claim" => messages::claim_unconfirmed(vm),
        "proxy_port" => messages::secure_failed(vm, SecureStep::PortPin),
        "proxy_challenge" => messages::secure_failed(vm, SecureStep::Challenge),
        "retain" => messages::secure_failed(vm, SecureStep::Retain),
        _ => return None,
    })
}

/// Attach the old rollback's outcome. The old path never retries a
/// cleanup it could not confirm, so that case asks for support instead of
/// a retry that would meet the leftover machine.
fn with_cleanup(failure: LaunchFailure, cleanup: &str, vm: Option<Ident>) -> LaunchFailure {
    let remaining = match cleanup {
        "none" => return failure,
        "destroy_confirmed" => return failure.with_cleanup(CleanupState::Done),
        "plan_cleanup_uncertain" => Remaining::PlanSecret,
        "release_uncertain" | "generation_missing" => Remaining::Reservation,
        _ => match vm {
            Some(vm) => Remaining::Vm(vm),
            None => Remaining::Reservation,
        },
    };
    let mut failure = failure.with_cleanup(messages::pending_cleanup(&[remaining]));
    failure.next = Next::ContactSupport;
    failure.retry_after = None;
    failure
}

/// The plan's provider is not known to the old refusal path: "The
/// selected plan could not be attached".
fn selected() -> Ident {
    // A constant that satisfies `Ident`.
    Ident::parse("selected").unwrap_or_else(|_| unreachable!("`selected` is a valid Ident"))
}
