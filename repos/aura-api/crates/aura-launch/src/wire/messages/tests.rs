use super::*;

fn ident(text: &str) -> Ident {
    Ident::parse(text).unwrap()
}

#[test]
fn capacity_names_every_occupied_slot_and_the_grants() {
    let occupied = [
        Occupant {
            ordinal: 0,
            vm: ident("aura-vm-3f2a"),
            by: Occupier::Member {
                member: ident("RUS1002"),
                state: MachineState::Sleeping,
            },
        },
        Occupant {
            ordinal: 1,
            vm: ident("aura-vm-3f2a-1"),
            by: Occupier::ProviderOnly,
        },
    ];
    let failure = capacity_exhausted(&occupied, false);
    assert_eq!(
        failure.message,
        "No free cloud VM slot. Slot 0 (`aura-vm-3f2a`) holds member RUS1002, sleeping. \
         Slot 1 (`aura-vm-3f2a-1`) exists at boxd with no reservation, left by an interrupted launch. \
         This account has no other slot grants."
    );
    assert_eq!(
        (failure.phase, failure.code, failure.next),
        (
            Phase::Reserve,
            Code::CapacityExhausted,
            Next::ContactSupport
        )
    );
}

#[test]
fn capacity_without_an_orphan_asks_an_admin() {
    let occupied = [Occupant {
        ordinal: 0,
        vm: ident("aura-vm-a"),
        by: Occupier::Launching {
            member: ident("EXP294"),
        },
    }];
    let failure = capacity_exhausted(&occupied, true);
    assert_eq!(failure.next, Next::AskAdmin);
    assert!(failure.message.contains("launch for member EXP294"));
    assert!(failure
        .message
        .ends_with("Every slot this account is granted is in use."));
}

#[test]
fn provider_refusals_name_the_operation_and_status_only() {
    let vm = ident("aura-vm-a");
    let denied = provider_refused(
        Phase::Preflight,
        ProviderOp::GetVm,
        ProviderStatus::PermissionDenied,
        &vm,
    );
    assert!(denied
        .message
        .starts_with("boxd GetVm returned PermissionDenied for `aura-vm-a`"));
    assert_eq!(denied.next, Next::ContactSupport);
    let quota = provider_refused(
        Phase::Create,
        ProviderOp::CreateVm,
        ProviderStatus::ResourceExhausted,
        &vm,
    );
    assert_eq!(quota.next, Next::AskAdmin);
    assert!(quota.message.contains("quota"));
}

#[test]
fn a_building_snapshot_retries_after_a_delay() {
    let failure = service_not_ready(&Prerequisite::SnapshotBuilding {
        snapshot: ident("release-7"),
    });
    assert_eq!(failure.next, Next::RetryAfter);
    assert_eq!(failure.retry_after, Some(SNAPSHOT_RETRY_SECS));
    assert!(failure.to_string().ends_with("Aura tries again in 60 s."));
    let schema = service_not_ready(&Prerequisite::Schema {
        found: 11,
        needed: 12,
    });
    assert!(schema.message.contains("schema is at 11, launch needs 12"));
    assert_eq!(
        (schema.next, schema.retry_after),
        (Next::ContactSupport, None)
    );
}

#[test]
fn an_api_without_launches_asks_for_the_api_to_be_updated() {
    let failure = service_not_ready(&Prerequisite::LaunchProtocol);
    assert_eq!(
        (failure.phase, failure.code.clone(), failure.next),
        (
            Phase::Preflight,
            Code::ServiceNotReady,
            Next::ContactSupport
        )
    );
    assert!(failure.message.contains("does not offer cloud launches"));
}

#[test]
fn node_start_failure_carries_exit_code_and_a_masked_tail() {
    let log = MaskedTail::from_output("starting\nAURA_NODE_TOKEN=abc\npanicked at main.rs\n");
    let failure = node_start_failed(&ident("aura-vm-a"), Some(1), &log);
    assert!(failure.message.contains("exit code 1"));
    assert!(failure.message.contains("panicked at main.rs"));
    assert!(failure.message.contains("AURA_NODE_TOKEN=[masked]"));
    assert!(!failure.message.contains("abc"));
}

#[test]
fn cleanup_pending_names_what_remains() {
    let failure = cleanup_pending(&[Remaining::Vm(ident("aura-vm-a")), Remaining::Reservation]);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::CleanupPending, Next::Wait)
    );
    assert_eq!(failure.http_status(), 202);
    assert!(failure
        .to_string()
        .contains("Still to clean up: VM `aura-vm-a` still exists; reservation not yet released."));
}

#[test]
fn a_failed_phase_keeps_its_cause_as_the_headline() {
    let vm = ident("aura-vm-a");
    let failure = boot_timeout(&vm, MachineState::Starting, 300)
        .with_cleanup(pending_cleanup(&[Remaining::Vm(vm)]));
    assert_eq!(failure.code, Code::BootTimeout);
    assert!(failure
        .to_string()
        .starts_with("VM `aura-vm-a` did not reach running in 5 minutes"));
}

#[test]
fn boot_timeout_says_seconds_or_whole_minutes() {
    let vm = ident("aura-vm-a");
    let short = boot_timeout(&vm, MachineState::Starting, 4);
    assert!(short.message.contains("did not reach running in 4 s;"));
    let long = boot_timeout(&vm, MachineState::Stopped, 300);
    assert!(long.message.contains("in 5 minutes; it was last stopped."));
}

#[test]
fn every_sample_failure_is_well_formed() {
    let samples = crate::fixtures::failures();
    for code in Code::ALL {
        let failure = samples
            .iter()
            .find(|failure| &failure.code == code)
            .unwrap_or_else(|| panic!("no sample for {code}"));
        assert!(!failure.message.trim().is_empty(), "{code}");
        if *code != Code::LaunchNotFound {
            assert_ne!(failure.phase, Phase::Unknown, "{code}");
        }
        assert_ne!(failure.next, Next::Unknown, "{code}");
        assert_eq!(
            failure.retry_after.is_some(),
            failure.next == Next::RetryAfter,
            "{code}"
        );
    }
}

#[test]
fn a_first_turn_model_failure_names_its_reason_and_keeps_the_vm() {
    use ModelAccessReason as Reason;
    for (reason, next) in [
        (Reason::Denied, Next::SignIn),
        (Reason::NoCredits, Next::Retry),
        (Reason::UsageLimit, Next::Retry),
        (Reason::RateLimit, Next::Retry),
        (Reason::NoModel, Next::Retry),
        (Reason::CallFailed, Next::Retry),
        (Reason::OutputLimit, Next::Retry),
        (Reason::TimedOut, Next::Retry),
    ] {
        let failure = model_access_failed(reason);
        assert_eq!(
            (failure.phase, failure.code, failure.next),
            (Phase::FirstTurn, Code::ModelAccess, next)
        );
        assert_eq!(
            failure.message,
            format!(
                "The model or plan this agent uses could not be reached ({}); its VM is kept.",
                reason.as_str()
            )
        );
    }
}
