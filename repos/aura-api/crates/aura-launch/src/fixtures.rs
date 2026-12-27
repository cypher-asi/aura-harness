//! Golden JSON fixtures of the launch wire, read by server and client tests.
//!
//! The files live in `fixtures/wire/` of this crate. Each is pinned to a
//! value built here from the typed wire, so a change to a type, a code or
//! a message template changes the value, fails `tests/it/wire.rs` and must
//! be blessed on purpose (`AURA_LAUNCH_BLESS=1 cargo test -p aura-launch`).
//! The client reads the same files through [`dir`].

use crate::wire::messages::{
    self, AccessRule, ClaimField, MachineState, Occupant, Occupier, Prerequisite, ProviderFault,
    ProviderOp, ProviderStatus, Remaining, RequestField, SecureStep, SyncStep,
};
use crate::wire::{
    AdvanceRequest, Capabilities, ClaimRequest, EnrollRequest, Ident, LaunchFailure, LaunchState,
    LaunchView, MachineStatus, MachineView, MaskedTail, NodeToken, NodeView, Phase, PlanAccess,
    PlanChoice, ReadyRequest, StartRequest,
};
use serde_json::Value;
use std::path::PathBuf;
use uuid::Uuid;

/// The folder of the golden files.
#[must_use]
pub fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/wire")
}

/// The launch id every fixture uses.
pub const LAUNCH: Uuid = Uuid::from_u128(0x0192_f0c4_5a1e_7c3b_9d2e_4f60_a1b2_c3d4);
/// The request id every fixture uses.
pub const REQUEST_ID: &str = "9c1e5d2a7b3f4e60a1b2c3d4e5f60718";
/// The machine name every fixture uses.
pub const VM: &str = "aura-vm-3f2a9b8c7d6e5f4a3b2c1d0e9f8a7b6c";

fn ident(text: &str) -> Ident {
    // The fixture names are constants that satisfy `Ident`.
    Ident::parse(text).unwrap_or_else(|_| unreachable!("fixture name {text} is a valid Ident"))
}

/// The node token the request fixtures carry.
#[must_use]
pub fn node_token() -> NodeToken {
    NodeToken::from_bytes([0x5a; 32])
}

/// One sample failure per [`crate::wire::Code`], from its template,
/// attached to [`LAUNCH`] and [`REQUEST_ID`].
#[must_use]
pub fn failures() -> Vec<LaunchFailure> {
    let mut all = server_failures();
    all.extend(client_failures());
    for failure in &mut all {
        failure.launch = Some(LAUNCH);
        failure.request_id = Some(REQUEST_ID.into());
    }
    all
}

fn server_failures() -> Vec<LaunchFailure> {
    let vm = ident(VM);
    let member = ident("RUS1002");
    vec![
        messages::sign_in_required(),
        messages::access_denied(AccessRule::NoGrantNotWriter),
        messages::access_unavailable(),
        messages::service_not_ready(&Prerequisite::Schema {
            found: 11,
            needed: 12,
        }),
        messages::request_invalid(RequestField::Agent),
        messages::member_already_placed(Some(&member), &vm, MachineState::Sleeping),
        messages::capacity_exhausted(&occupants(&vm, &member)),
        messages::slot_contended(),
        messages::slot_conflict(Phase::Create, &vm),
        messages::provider_refused(
            Phase::Create,
            ProviderOp::CreateVm,
            ProviderStatus::PermissionDenied,
            &vm,
        ),
        messages::provider_unavailable(
            Phase::Create,
            ProviderOp::CreateVm,
            ProviderFault::Timeout { seconds: 30 },
            &vm,
        ),
        messages::boot_timeout(&vm, MachineState::Starting, 300)
            .with_cleanup(messages::pending_cleanup(&[Remaining::Vm(vm.clone())])),
        messages::node_start_failed(&vm, Some(1), &node_log()),
        messages::release_mismatch(&vm, &ident("a1b2c3d4e5f60718")),
        messages::plan_setup_failed(&ident("Claude"), true),
        messages::node_token_mismatch(),
        messages::claim_rejected(&vm, ClaimField::Build),
        messages::node_unreachable(Phase::Claim, &vm),
        messages::secure_failed(&vm, SecureStep::PortPin)
            .with_cleanup(crate::wire::CleanupState::Done),
        messages::cleanup_pending(&[Remaining::Vm(vm.clone()), Remaining::Reservation]),
        messages::update_app(Phase::Reserve),
    ]
}

fn client_failures() -> Vec<LaunchFailure> {
    let vm = ident(VM);
    let member = ident("RUS1002");
    vec![
        messages::hub_state_conflict(&member, &ident("aura-vm-old"), &vm),
        messages::workspace_sync_failed(
            SyncStep::Checkout,
            &MaskedTail::from_output("fatal: invalid reference: aura/agent"),
        ),
        messages::shell_probe_failed(
            "git -C /workspace rev-parse HEAD",
            Some(128),
            &MaskedTail::from_output("fatal: not a git repository"),
        ),
        messages::api_unreachable(Phase::Boot),
        messages::model_access(false),
        messages::launch_not_found(),
    ]
}

fn occupants(vm: &Ident, member: &Ident) -> [Occupant; 2] {
    [
        Occupant {
            ordinal: 0,
            vm: vm.clone(),
            by: Occupier::Member {
                member: member.clone(),
                state: MachineState::Sleeping,
            },
        },
        Occupant {
            ordinal: 1,
            vm: ident(&format!("{VM}-1")),
            by: Occupier::ProviderOnly,
        },
    ]
}

fn node_log() -> MaskedTail {
    MaskedTail::from_output(
        "aura-node starting on 0.0.0.0:8080\nAURA_NODE_TOKEN=not-shown\nerror: address already in use\n",
    )
}

/// Every request and response fixture: its path under [`dir`] and the
/// value it must hold.
///
/// # Errors
/// Only if a wire type stops serializing, which the tests catch.
pub fn messages() -> Result<Vec<(&'static str, Value)>, serde_json::Error> {
    use serde_json::to_value;
    Ok(vec![
        ("requests/start.json", to_value(start())?),
        (
            "requests/start_with_plan.json",
            to_value(start_with_plan())?,
        ),
        ("requests/advance.json", to_value(advance())?),
        ("requests/ready.json", to_value(ready())?),
        (
            "requests/enroll.json",
            to_value(EnrollRequest {
                protocol: 1,
                node_token: node_token(),
            })?,
        ),
        (
            "requests/claim.json",
            to_value(ClaimRequest {
                protocol: 1,
                agent: "d4".repeat(32),
                expected_generation: None,
                node_token: node_token(),
            })?,
        ),
        (
            "responses/capabilities.json",
            to_value(Capabilities::current())?,
        ),
        ("responses/launch_pending.json", to_value(pending())?),
        (
            "responses/launch_ready_server.json",
            to_value(ready_server())?,
        ),
        ("responses/launch_failed.json", to_value(failed())?),
    ])
}

/// The start request fixture.
#[must_use]
pub fn start() -> StartRequest {
    StartRequest {
        protocol: 1,
        agent: "d4".repeat(32),
        install: "desktop".into(),
        idempotency_key: "launch-0192f0c4".into(),
        node_token_hash: node_token().hash(),
        plan: None,
    }
}

fn start_with_plan() -> StartRequest {
    StartRequest {
        plan: Some(PlanChoice::Claude),
        ..start()
    }
}

fn advance() -> AdvanceRequest {
    AdvanceRequest {
        protocol: 1,
        node_token: node_token(),
        plan: Some(PlanAccess::Chatgpt {
            access_token: "fixture-access".into(),
            account_id: "fixture-account".into(),
        }),
    }
}

fn ready() -> ReadyRequest {
    ReadyRequest {
        protocol: 1,
        commit: "c0ffee".repeat(6) + "c0ff",
    }
}

fn view(phase: Phase, state: LaunchState) -> LaunchView {
    LaunchView {
        id: LAUNCH,
        phase,
        state,
        retry_after: None,
        failure: None,
        cleanup: crate::wire::CleanupState::Nothing,
        machine: None,
    }
}

fn pending() -> LaunchView {
    LaunchView {
        retry_after: Some(2),
        ..view(Phase::Boot, LaunchState::Pending)
    }
}

fn ready_server() -> LaunchView {
    LaunchView {
        machine: Some(MachineView {
            name: VM.into(),
            ordinal: 0,
            status: MachineStatus::Running,
            domain: Some(format!("{VM}.boxd.sh")),
            region: Some("eu".into()),
            node: Some(NodeView {
                node_id: VM.into(),
                build: "a1b2c3d4e5f60718".into(),
                port: 8080,
                protocol: 2,
                tools: vec!["git_ship".into(), "git_push".into()],
                features: vec!["turn_input".into()],
            }),
            labels: std::collections::BTreeMap::from([
                ("aura.agent".to_owned(), "d4".repeat(32)),
                ("aura.generation".to_owned(), "9".repeat(64)),
            ]),
        }),
        ..view(Phase::Secure, LaunchState::ReadyServer)
    }
}

fn failed() -> LaunchView {
    let vm = ident(VM);
    let failure = messages::node_start_failed(&vm, Some(1), &node_log())
        .for_launch(LAUNCH)
        .with_request_id(REQUEST_ID)
        .with_cleanup(crate::wire::CleanupState::Done);
    LaunchView {
        cleanup: crate::wire::CleanupState::Done,
        failure: Some(failure),
        ..view(Phase::Cleanup, LaunchState::Failed)
    }
}
