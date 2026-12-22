use super::*;

fn ident(text: &str) -> Ident {
    Ident::parse(text).unwrap()
}

#[test]
fn capacity_names_every_occupant_and_asks_for_support() {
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
    let failure = capacity_exhausted(&occupied);
    assert_eq!(
        failure.message,
        "No cloud VM can be placed for this agent. Slot 0 (`aura-vm-3f2a`) holds member RUS1002, sleeping. \
         Slot 1 (`aura-vm-3f2a-1`) exists at boxd with no reservation, left by an interrupted launch. \
         Machines at boxd with no reservation are never taken over; ask support to remove the ones not needed."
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

/// No admin grant adds room, so nothing asks for one.
#[test]
fn capacity_with_an_unreadable_member_says_why_it_blocks() {
    let occupied = [Occupant {
        ordinal: 0,
        vm: ident("aura-vm-a"),
        by: Occupier::Unassigned {
            state: MachineState::Unknown,
        },
    }];
    let failure = capacity_exhausted(&occupied);
    assert_eq!(failure.next, Next::ContactSupport);
    assert!(failure.message.contains("no member recorded"));
    assert!(failure.message.ends_with("destroy it if it is not needed."));
    assert!(!failure.message.contains("grant"), "{}", failure.message);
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
    assert!(failure.to_string().starts_with(
        "Cloud VM boot failed at boxd: VM `aura-vm-a` did not reach running in 5 minutes"
    ));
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

/// The error contract: a failure says its stage, who stopped it, what
/// happened and what to do, and never names a party that did not stop it.
#[test]
fn every_sample_failure_names_its_stage_and_the_party_that_stopped_it() {
    use crate::wire::Party;
    for failure in crate::fixtures::failures() {
        let code = &failure.code;
        let party = failure.party();
        assert!(Party::NAMED.contains(&party), "{code}");
        if *code != Code::ModelAccess {
            assert_eq!(party, code.party(), "{code}");
        }
        let place = party.place().unwrap();
        let shown = failure.to_string();
        let head = format!("Cloud {} failed {place}: ", failure.phase.label());
        assert!(shown.starts_with(&head), "{code}: {shown}");
        assert!(shown.contains(failure.message.trim_end()), "{code}");
        if failure.request_id.is_some() {
            assert!(
                shown.contains("9c1e5d2a7b3f4e60a1b2c3d4e5f60718"),
                "{shown}"
            );
        }
        // Blaming another party would send the reader to the wrong
        // place: boxd is said to refuse only when boxd stopped it.
        let blames = [
            "boxd refused",
            "boxd did not",
            "boxd could not",
            "boxd sign-in",
        ];
        if blames.iter().any(|blame| failure.message.contains(blame)) {
            assert_eq!(party, Party::Boxd, "{code}: {}", failure.message);
        }
    }
}

#[test]
fn every_known_code_has_a_party_and_every_phase_a_label() {
    use crate::wire::Party;
    for code in Code::ALL {
        // A model request's failure names its party itself.
        let named = Party::NAMED.contains(&code.party());
        assert_eq!(named, *code != Code::ModelAccess, "{code}");
    }
    let mut labels = std::collections::BTreeSet::new();
    for phase in Phase::ALL {
        assert!(labels.insert(phase.label()), "{phase} shares its label");
    }
}
