use super::*;

#[test]
fn only_distinct_managed_names_and_valid_snapshots_are_accepted() {
    assert!(candidate_owner("runner:aura-queue-1234abcd-4321aaaa"));
    for value in [
        "runner:aura-queue-1234abcd",
        "hub:aura-queue-1234abcd-4321aaaa",
        "runner:aura-queue-1234abcd-zzzzzzzz",
    ] {
        assert!(!candidate_owner(value));
    }
    assert!(checkpoint(b"{}").is_err());
    assert!(checkpoint(&serde_json::to_vec(&QueueState::default()).unwrap()).is_ok());
}
const OWNER: &str = "runner:aura-queue-1234abcd-4321aaaa";

fn record(owner: &str, epoch: u64) -> LeaseRecord {
    LeaseRecord {
        owner: owner.into(),
        epoch,
        expires_at: chrono::DateTime::<chrono::Utc>::MAX_UTC,
    }
}

#[test]
fn transferred_epoch_needs_a_live_matching_page_and_readback() {
    let lease = record(OWNER, 4);
    let page = RunnerPage {
        owner: OWNER.into(),
        repository_id: Some(7),
        ..RunnerPage::default()
    };
    assert!(verify_page(Ok(page.clone()), OWNER).is_ok());
    assert!(matches!(
        verified_lease(OWNER, 4, Some(&lease)),
        Ok(LeaseSeen::Live { owner, until }) if owner == OWNER && until == lease.expires_at
    ));
    let missing = Err(RunnerError("unavailable".into()));
    let drained = Ok(RunnerPage {
        drained: true,
        ..page.clone()
    });
    let wrong = Ok(RunnerPage {
        owner: "runner:other".into(),
        ..page.clone()
    });
    let unbound = Ok(RunnerPage {
        repository_id: None,
        ..page
    });
    for response in [missing, drained, wrong, unbound] {
        assert!(verify_page(response, OWNER).is_err());
    }
    let expired = LeaseRecord {
        expires_at: chrono::DateTime::<chrono::Utc>::MIN_UTC,
        ..lease
    };
    for observed in [
        None,
        Some(expired),
        Some(record(OWNER, 5)),
        Some(record("hub:other", 4)),
    ] {
        assert!(verified_lease(OWNER, 4, observed.as_ref()).is_err());
    }
}

#[test]
fn page_failure_keeps_the_provider_diagnosis_without_a_lease() {
    let failed = Err(RunnerError("account changed".into()));
    assert!(matches!(
        verify_page(failed, OWNER),
        Err(why) if why.contains("account changed")
    ));
}

#[tokio::test]
async fn only_confirmed_local_readback_reopens_after_lost_reply() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, _) = super::super::tests::hook_in(dir.path());
    hook.show(status::Shown::stopped);
    let local = record("hub:old", 3);
    hook.open_gate();
    hook.close_for_transfer(local.epoch);
    let expired = LeaseRecord {
        expires_at: chrono::DateTime::<chrono::Utc>::MIN_UTC,
        ..local.clone()
    };
    for observed in [
        None,
        Some(expired),
        Some(record(OWNER, 5)),
        Some(record("hub:other", 3)),
    ] {
        let why = hook
            .resolve_transfer(&local, OWNER, observed.as_ref(), "lost")
            .unwrap_err();
        assert!(why.contains("do not repeat transfer"));
        assert!(!hook.gate.load(Ordering::SeqCst));
    }
    assert_eq!(
        hook.resolve_transfer(&local, OWNER, Some(&record(OWNER, 4)), "lost"),
        Ok(4)
    );
    assert!(hook.stop().await.contains("admission closed"));
    assert!(!hook.gate.load(Ordering::SeqCst));
    assert!(hook
        .resolve_transfer(&local, OWNER, Some(&local), "lost")
        .is_err());
    assert!(hook.gate.load(Ordering::SeqCst));
}
