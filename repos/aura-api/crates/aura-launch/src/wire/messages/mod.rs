//! The message templates: one constructor per [`Code`], filled only with
//! the safe values in [`values`] (`docs/cloud-boot/errors.md`, "Rules").
//!
//! A constructor sets the phase, code, next action and message. The caller
//! attaches the launch, request id and cleanup state.

mod values;

pub use values::{
    AccessRule, ClaimField, MachineState, NoReceipt, Occupant, Occupier, Prerequisite,
    ProviderFault, ProviderOp, ProviderStatus, Remaining, RequestField, SecureStep, SyncStep,
};

use super::{CleanupState, Code, Ident, LaunchFailure, MaskedTail, Next, Party, Phase};
use std::fmt::Write as _;

/// How long a client waits before retrying while a snapshot builds.
pub const SNAPSHOT_RETRY_SECS: u32 = 60;

#[must_use]
pub fn sign_in_required() -> LaunchFailure {
    LaunchFailure::new(
        Phase::Authorize,
        Code::SignInRequired,
        Next::SignIn,
        "Launching a cloud VM needs a ZID sign-in less than 10 minutes old.".into(),
    )
}

#[must_use]
pub fn access_denied(rule: AccessRule) -> LaunchFailure {
    let message = match rule {
        AccessRule::NoGrantNotWriter => "This account has no cloud VM slot grant and is not a writer of the linked GitHub project.",
        AccessRule::NoGithubLink => "This account has no cloud VM slot grant and no linked GitHub account to check project access with.",
    };
    LaunchFailure::new(
        Phase::Authorize,
        Code::AccessDenied,
        Next::AskAdmin,
        message.into(),
    )
}

#[must_use]
pub fn access_unavailable() -> LaunchFailure {
    LaunchFailure::new(
        Phase::Authorize,
        Code::AccessUnavailable,
        Next::Retry,
        "Aura could not check whether this account may launch cloud VMs; try again shortly.".into(),
    )
}

#[must_use]
pub fn service_not_ready(missing: &Prerequisite) -> LaunchFailure {
    let (message, next) = match missing {
        Prerequisite::Schema { found, needed } => (
            format!("The cloud API is not ready: its database schema is at {found}, launch needs {needed}."),
            Next::ContactSupport,
        ),
        Prerequisite::CloudNotConfigured => (
            "The cloud API is not ready: cloud VMs are not configured on this server.".into(),
            Next::ContactSupport,
        ),
        Prerequisite::NoRelease => (
            "The cloud API is not ready: no cloud release has been published yet.".into(),
            Next::ContactSupport,
        ),
        Prerequisite::SnapshotBuilding { snapshot } => (
            format!("The cloud release snapshot `{snapshot}` is not ready yet."),
            Next::RetryAfter,
        ),
        Prerequisite::ProviderReach { op, status, vm } => (
            format!(
                "boxd {} returned {} for `{vm}`: the API's boxd key may not read this account's VMs.",
                op.as_str(),
                status.as_str()
            ),
            Next::ContactSupport,
        ),
    };
    let mut failure = LaunchFailure::new(Phase::Preflight, Code::ServiceNotReady, next, message);
    if next == Next::RetryAfter {
        failure.retry_after = Some(SNAPSHOT_RETRY_SECS);
    }
    failure
}

/// The old `/vms` path only (removed in B9): the approved release changed
/// between its select and bootstrap requests. The new path pins the
/// release at `reserve`.
#[must_use]
pub fn release_changed() -> LaunchFailure {
    LaunchFailure::new(
        Phase::Preflight,
        Code::ServiceNotReady,
        Next::Retry,
        "The approved cloud release changed while the launch was being prepared.".into(),
    )
}

#[must_use]
pub fn request_invalid(field: RequestField) -> LaunchFailure {
    LaunchFailure::new(
        Phase::Reserve,
        Code::RequestInvalid,
        Next::UpdateApp,
        format!(
            "The launch request's `{}` is not valid; this app and the cloud API are probably out of step.",
            field.as_str()
        ),
    )
}

/// `member` is the member's code, when the server knows it.
#[must_use]
pub fn member_already_placed(
    member: Option<&Ident>,
    vm: &Ident,
    state: MachineState,
) -> LaunchFailure {
    let who = member.map_or_else(|| "This agent".to_owned(), |code| format!("Member {code}"));
    LaunchFailure::new(
        Phase::Reserve,
        Code::MemberAlreadyPlaced,
        Next::None,
        format!("{who} already has cloud VM `{vm}`, which is {state}. Wake it instead of launching another."),
    )
}

/// No machine name could be reserved for the launch. A user has no fixed
/// number of slots, so this lists what blocks placement: a machine whose
/// member cannot be read (a second machine for that member must not be
/// made), machines at boxd with no reservation past the most one start
/// passes, or, past the last ordinal, every name in use.
#[must_use]
pub fn capacity_exhausted(occupied: &[Occupant]) -> LaunchFailure {
    let mut message = String::from("No cloud VM can be placed for this agent.");
    for occupant in occupied {
        let Occupant { ordinal, vm, by } = occupant;
        let _ = match by {
            Occupier::Member { member, state } => {
                write!(message, " Slot {ordinal} (`{vm}`) holds member {member}, {state}.")
            }
            Occupier::ProviderOnly => write!(
                message,
                " Slot {ordinal} (`{vm}`) exists at boxd with no reservation, left by an interrupted launch."
            ),
            Occupier::Launching { member } => write!(
                message,
                " Slot {ordinal} (`{vm}`) is taken by a launch for member {member} that has not finished."
            ),
            Occupier::Unassigned { state } => write!(
                message,
                " Slot {ordinal} (`{vm}`) holds a machine with no member recorded, {state}."
            ),
        };
    }
    let unassigned = occupied
        .iter()
        .any(|occupant| matches!(occupant.by, Occupier::Unassigned { .. }));
    let orphaned = occupied
        .iter()
        .any(|occupant| occupant.by == Occupier::ProviderOnly);
    message.push_str(if unassigned {
        " Its member cannot be read, and it might be this agent's: destroy it if it is not needed."
    } else if orphaned {
        " Machines at boxd with no reservation are never taken over; ask support to remove the ones not needed."
    } else {
        " Every cloud VM name of this account is in use."
    });
    LaunchFailure::new(
        Phase::Reserve,
        Code::CapacityExhausted,
        Next::ContactSupport,
        message,
    )
}

#[must_use]
pub fn slot_contended() -> LaunchFailure {
    LaunchFailure::new(
        Phase::Reserve,
        Code::SlotContended,
        Next::Retry,
        "Another launch took the same cloud VM slot at the same moment.".into(),
    )
}

#[must_use]
pub fn slot_conflict(phase: Phase, vm: &Ident) -> LaunchFailure {
    LaunchFailure::new(
        phase,
        Code::SlotConflict,
        Next::ContactSupport,
        format!("VM `{vm}` exists at boxd but is not this launch's; it was not touched."),
    )
}

#[must_use]
pub fn provider_refused(
    phase: Phase,
    op: ProviderOp,
    status: ProviderStatus,
    vm: &Ident,
) -> LaunchFailure {
    let (hint, next) = match status {
        ProviderStatus::ResourceExhausted => {
            ("the account's boxd quota is used up", Next::AskAdmin)
        }
        ProviderStatus::PermissionDenied | ProviderStatus::Unauthenticated => (
            "the API's boxd key is not allowed this operation",
            Next::ContactSupport,
        ),
        _ => ("boxd refused the request", Next::ContactSupport),
    };
    let message = format!(
        "boxd {} returned {} for `{vm}`: {hint}.",
        op.as_str(),
        status.as_str()
    );
    LaunchFailure::new(phase, Code::ProviderRefused, next, message)
}

#[must_use]
pub fn provider_unavailable(
    phase: Phase,
    op: ProviderOp,
    fault: ProviderFault,
    vm: &Ident,
) -> LaunchFailure {
    let what = match fault {
        ProviderFault::Timeout { seconds } => format!("did not answer within {seconds} s"),
        ProviderFault::Unreachable => "could not be reached".to_owned(),
    };
    LaunchFailure::new(
        phase,
        Code::ProviderUnavailable,
        Next::Retry,
        format!("boxd {} for `{vm}` {what}.", op.as_str()),
    )
}

/// `waited` is how long the launch waited, in seconds.
#[must_use]
pub fn boot_timeout(vm: &Ident, last: MachineState, waited: u32) -> LaunchFailure {
    let waited = if waited >= 120 && waited.is_multiple_of(60) {
        format!("{} minutes", waited / 60)
    } else {
        format!("{waited} s")
    };
    LaunchFailure::new(
        Phase::Boot,
        Code::BootTimeout,
        Next::Retry,
        format!("VM `{vm}` did not reach running in {waited}; it was last {last}."),
    )
}

#[must_use]
pub fn node_start_failed(vm: &Ident, exit_code: Option<i32>, log: &MaskedTail) -> LaunchFailure {
    let exit = exit_code.map_or_else(
        || "with no exit code".to_owned(),
        |code| format!("with exit code {code}"),
    );
    let mut message = format!("The Aura node on VM `{vm}` failed to start {exit}.");
    if !log.is_empty() {
        let _ = write!(message, " Last lines of its log:\n{log}");
    }
    LaunchFailure::new(Phase::Node, Code::NodeStartFailed, Next::Retry, message)
}

#[must_use]
pub fn release_mismatch(vm: &Ident, build: &Ident) -> LaunchFailure {
    LaunchFailure::new(
        Phase::Node,
        Code::ReleaseMismatch,
        Next::Retry,
        format!("The Aura binary on VM `{vm}` is not the pinned release {build}."),
    )
}

/// `reconnect` is whether the user must reconnect the plan to fix it.
#[must_use]
pub fn plan_setup_failed(provider: &Ident, reconnect: bool) -> LaunchFailure {
    let (cause, next) = if reconnect {
        ("its access was refused", Next::SignIn)
    } else {
        ("boxd did not confirm it", Next::Retry)
    };
    LaunchFailure::new(
        Phase::Plans,
        Code::PlanSetupFailed,
        next,
        format!("The {provider} plan could not be attached to the VM: {cause}."),
    )
}

#[must_use]
pub fn node_token_mismatch() -> LaunchFailure {
    LaunchFailure::new(
        Phase::Claim,
        Code::NodeTokenMismatch,
        Next::None,
        "The app sent a different node token than it started the launch with. This is a bug in Aura and was reported.".into(),
    )
}

/// The node took the claim and its receipt differs from the launch in
/// `field`. For a claim that brought no receipt, [`claim_unanswered`].
#[must_use]
pub fn claim_rejected(vm: &Ident, field: ClaimField) -> LaunchFailure {
    LaunchFailure::new(
        Phase::Claim,
        Code::ClaimRejected,
        Next::ContactSupport,
        format!(
            "The node on VM `{vm}` answered its claim with a `{}` other than the launch expected.",
            field.as_str()
        ),
    )
}

/// The old one-request launch's claim failed, and that path does not
/// keep why: the command failed, or its receipt did not match.
#[must_use]
pub fn claim_unconfirmed(vm: &Ident) -> LaunchFailure {
    LaunchFailure::new(
        Phase::Claim,
        Code::ClaimRejected,
        Next::ContactSupport,
        format!(
            "The node on VM `{vm}` did not take its claim: the claim command failed, or its receipt did not match the launch."
        ),
    )
}

/// The claim command on the node brought back no receipt, for `why`. A
/// command that exited non-zero is the node (or its CLI) refusing the
/// claim: nothing was compared, so no receipt "differs".
#[must_use]
pub fn claim_unanswered(vm: &Ident, why: NoReceipt) -> LaunchFailure {
    let what = match why {
        NoReceipt::CommandFailed { exit_code } => format!(
            "exited with status {exit_code} without a receipt, so the node did not take the claim"
        ),
        NoReceipt::Empty => "succeeded but printed no receipt".to_owned(),
        NoReceipt::Oversized => "printed more than a receipt holds".to_owned(),
        NoReceipt::Undecodable => "printed something that is not a receipt".to_owned(),
    };
    LaunchFailure::new(
        Phase::Claim,
        Code::ClaimRejected,
        Next::ContactSupport,
        format!("The claim command on VM `{vm}`'s node {what}."),
    )
}

#[must_use]
pub fn node_unreachable(phase: Phase, vm: &Ident) -> LaunchFailure {
    LaunchFailure::new(
        phase,
        Code::NodeUnreachable,
        Next::Retry,
        format!("The Aura node on VM `{vm}` did not answer."),
    )
}

#[must_use]
pub fn secure_failed(vm: &Ident, step: SecureStep) -> LaunchFailure {
    LaunchFailure::new(
        Phase::Secure,
        Code::SecureFailed,
        Next::Retry,
        format!("Securing VM `{vm}` failed while {}.", step.as_str()),
    )
}

#[must_use]
pub fn hub_state_conflict(member: &Ident, recorded: &Ident, launched: &Ident) -> LaunchFailure {
    LaunchFailure::new(
        Phase::Register,
        Code::HubStateConflict,
        Next::ContactSupport,
        format!("This hub already records VM `{recorded}` for member {member}, not the launched VM `{launched}`."),
    )
}

#[must_use]
pub fn workspace_sync_failed(step: SyncStep, node_error: &MaskedTail) -> LaunchFailure {
    let mut message = format!("Syncing the workspace failed while {}.", step.as_str());
    if !node_error.is_empty() {
        let _ = write!(message, " The node said:\n{node_error}");
    }
    LaunchFailure::new(Phase::Sync, Code::WorkspaceSyncFailed, Next::Retry, message)
}

/// `command` is the fixed probe command, never user input.
#[must_use]
pub fn shell_probe_failed(
    command: &'static str,
    exit_code: Option<i32>,
    output: &MaskedTail,
) -> LaunchFailure {
    let exit = exit_code.map_or_else(
        || "did not finish".to_owned(),
        |code| format!("exited with {code}"),
    );
    let mut message = format!("The first shell command on the VM, `{command}`, {exit}.");
    if !output.is_empty() {
        let _ = write!(message, " Its output ended:\n{output}");
    }
    LaunchFailure::new(Phase::Probe, Code::ShellProbeFailed, Next::Retry, message)
}

/// Cleanup itself is the news (a destroy the user asked for), with what
/// remains. A failed phase instead keeps its own failure and attaches
/// [`pending_cleanup`] to it.
#[must_use]
pub fn cleanup_pending(remaining: &[Remaining]) -> LaunchFailure {
    LaunchFailure::new(
        Phase::Cleanup,
        Code::CleanupPending,
        Next::Wait,
        "Aura has not finished removing this launch's machine.".into(),
    )
    .with_cleanup(pending_cleanup(remaining))
}

/// The cleanup state naming what remains.
#[must_use]
pub fn pending_cleanup(remaining: &[Remaining]) -> CleanupState {
    CleanupState::Pending {
        remaining: remaining.iter().map(ToString::to_string).collect(),
    }
}

#[must_use]
pub fn api_unreachable(phase: Phase) -> LaunchFailure {
    LaunchFailure::new(
        phase,
        Code::ApiUnreachable,
        Next::Retry,
        format!("The Aura API did not answer while the launch was in phase {phase}. The launch is kept and is read again on the next try."),
    )
}

/// `phase` is the one the app asked for, or [`Phase::Reserve`] for a start.
#[must_use]
pub fn update_app(phase: Phase) -> LaunchFailure {
    LaunchFailure::new(
        phase,
        Code::UpdateApp,
        Next::UpdateApp,
        "This version of Aura is older than the cloud API supports.".into(),
    )
}

/// The launch a request named is not this account's, or does not exist.
#[must_use]
pub fn launch_not_found() -> LaunchFailure {
    LaunchFailure::new(
        Phase::Unknown,
        Code::LaunchNotFound,
        Next::None,
        "This account has no such launch.".into(),
    )
}

/// The launch record could not be read or written; nothing changed.
#[must_use]
pub fn record_unavailable(phase: Phase) -> LaunchFailure {
    LaunchFailure::new(
        phase,
        Code::ServiceNotReady,
        Next::Retry,
        "The cloud API could not read or write the launch record; nothing changed.".into(),
    )
}

/// `reconnect` is whether the plan must be reconnected.
#[must_use]
pub fn model_access(reconnect: bool) -> LaunchFailure {
    let next = if reconnect { Next::SignIn } else { Next::Retry };
    LaunchFailure::new(
        Phase::FirstTurn,
        Code::ModelAccess,
        next,
        "The model or plan this agent uses could not be reached; its VM is kept.".into(),
    )
    .by(Party::Model)
}

#[cfg(test)]
mod tests;
