use super::*;

fn cloud(session: &str) -> Registration {
    Registration {
        kind: HubKind::Cloud,
        state: HubState::Active,
        device_id: None,
        machine: Some("aura-hub-1".into()),
        region: Some("fra".into()),
        domain: Some("aura-hub-1.boxd.sh".into()),
        wire_version: 1,
        public_key: Some("a".repeat(64)),
        session_id: Some(session.into()),
    }
}

fn local(device: &str) -> Registration {
    Registration {
        kind: HubKind::Local,
        state: HubState::Active,
        device_id: Some(device.into()),
        machine: None,
        region: None,
        domain: None,
        wire_version: 1,
        public_key: None,
        session_id: None,
    }
}

/// A registrant of session `session`, signed in recently.
fn fresh_in(session: &str) -> Registrant<'_> {
    Registrant {
        session_id: Some(session),
        fresh: true,
    }
}

/// A registrant of session `session` whose sign-in is old.
fn stale_in(session: &str) -> Registrant<'_> {
    Registrant {
        session_id: Some(session),
        fresh: false,
    }
}

#[test]
fn the_first_registration_makes_a_hub_even_with_an_old_sign_in() {
    let hub = decide(None, cloud("s1"), stale_in("s1"), 1_000).expect("made");
    assert_eq!(hub.created_at_ms, 1_000);
    assert_eq!(hub.last_seen_at_ms, 1_000);
    assert_eq!(hub.registration, cloud("s1"));
}

#[test]
fn the_session_kept_is_the_tokens_not_the_bodys() {
    let hub = decide(None, cloud("echoed"), fresh_in("s1"), 1_000).expect("made");
    assert_eq!(hub.registration.session_id.as_deref(), Some("s1"));
    let none = Registrant {
        session_id: None,
        fresh: true,
    };
    let hub = decide(None, cloud("echoed"), none, 1_000).expect("made");
    assert_eq!(hub.registration.session_id, None);
}

#[test]
fn a_hub_replaces_itself_and_keeps_its_id() {
    let hub = decide(None, cloud("s1"), fresh_in("s1"), 1_000).expect("made");
    let mut moved = cloud("s1");
    moved.domain = Some("elsewhere.boxd.sh".into());
    let again = decide(Some(&hub), moved, fresh_in("s1"), 2_000).expect("itself");
    assert_eq!(again.hub_id, hub.hub_id);
    assert_eq!(again.created_at_ms, 1_000);
    assert_eq!(again.last_seen_at_ms, 2_000);
    assert_eq!(
        again.registration.domain.as_deref(),
        Some("elsewhere.boxd.sh")
    );
}

#[test]
fn echoing_the_session_id_from_another_session_is_taken() {
    let hub = decide(None, cloud("s1"), fresh_in("s1"), 1_000).expect("made");
    assert_eq!(
        decide(Some(&hub), cloud("s1"), fresh_in("s2"), 2_000),
        Err(Refusal::Taken)
    );
}

#[test]
fn a_live_hub_changes_only_with_a_fresh_sign_in() {
    let hub = decide(None, cloud("s1"), fresh_in("s1"), 1_000).expect("made");
    assert_eq!(
        decide(Some(&hub), cloud("s1"), stale_in("s1"), 2_000),
        Err(Refusal::NotFresh)
    );
    let later = 1_000 + STALE_AFTER_MS + 1;
    assert!(
        decide(Some(&hub), cloud("s1"), stale_in("s1"), later).is_ok(),
        "a hub silent too long is not live"
    );
}

#[test]
fn another_session_cant_take_a_live_hub_but_takes_a_stale_activating_or_retired_one() {
    let hub = decide(None, cloud("s1"), fresh_in("s1"), 1_000).expect("made");
    assert_eq!(
        decide(Some(&hub), cloud("s2"), fresh_in("s2"), 2_000),
        Err(Refusal::Taken)
    );
    assert_eq!(
        decide(Some(&hub), local("laptop"), fresh_in("s2"), 2_000),
        Err(Refusal::Taken)
    );
    let later = 1_000 + STALE_AFTER_MS + 1;
    let stale = decide(Some(&hub), cloud("s2"), stale_in("s2"), later).expect("stale");
    assert_ne!(stale.hub_id, hub.hub_id, "a new hub");
    for state in [HubState::Activating, HubState::Retired] {
        let mut held = hub.clone();
        held.registration.state = state;
        assert!(!is_live(&held, 2_000));
        let replaced = decide(Some(&held), cloud("s2"), stale_in("s2"), 2_000);
        assert!(replaced.is_ok(), "{state:?}");
    }
}

#[test]
fn a_local_hub_replaces_itself_by_its_device() {
    let hub = decide(None, local("laptop"), fresh_in("s1"), 1_000).expect("made");
    let again = decide(Some(&hub), local("laptop"), fresh_in("s2"), 2_000).expect("itself");
    assert_eq!(again.hub_id, hub.hub_id);
    assert_eq!(again.registration.session_id.as_deref(), Some("s2"));
    assert_eq!(
        decide(Some(&hub), local("laptop"), stale_in("s2"), 2_000),
        Err(Refusal::NotFresh)
    );
    assert_eq!(
        decide(Some(&hub), local("phone"), fresh_in("s3"), 2_000),
        Err(Refusal::Taken)
    );
}

#[test]
fn malformed_registrations_are_refused() {
    let mut no_domain = cloud("s");
    no_domain.domain = None;
    let mut bad_key = cloud("s");
    bad_key.public_key = Some("XYZ".into());
    let mut odd_name = cloud("s");
    odd_name.machine = Some("a b".into());
    let mut no_device = local("d");
    no_device.device_id = None;
    for bad in [no_domain, bad_key, odd_name, no_device] {
        let refused = decide(None, bad, fresh_in("s"), 1);
        assert!(matches!(refused, Err(Refusal::Invalid(_))));
    }
    let odd_session = decide(None, cloud("s"), fresh_in("a b"), 1);
    assert!(matches!(odd_session, Err(Refusal::Invalid(_))));
}

#[test]
fn a_record_round_trips_and_the_table_code_is_assigned() {
    let hub = decide(None, cloud("s1"), fresh_in("s1"), 1_000).expect("made");
    let json = serde_json::to_vec(&hub).expect("json");
    assert_eq!(parsed(&json), Some(hub));
    assert!(aura_db::ASSIGNED.contains(&(HUBS.code(), HUBS.name())));
}
