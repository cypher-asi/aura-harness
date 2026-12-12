//! Each failed step stops the run with its reason, and nothing after it
//! runs.

use super::*;

/// Whether the hub got a key or a grant: nothing past a failed check may.
fn nothing_handed_over(harness: &Harness) -> bool {
    handed_over(harness).is_none()
        && harness.grants.granted.lock().is_empty()
        && !harness.ran(RESTART)
}

#[tokio::test]
async fn a_build_whose_hash_isnt_the_adopted_ones_is_not_installed() {
    let harness = Harness::new().await;
    harness.answers.lock().fetch_exit = 5;
    let err = harness.run_minting().await.expect_err("hash mismatch");
    assert!(matches!(err, ActivationError::Build { .. }), "{err}");
    assert!(err.to_string().contains("hash mismatch"), "{err}");
    assert!(!harness.ran(INSTALL_BINARY) && !harness.ran(&install_hub_unit_script()));
    assert!(harness.fake.api_keys().is_empty());
    assert!(nothing_handed_over(&harness));
}

#[tokio::test]
async fn a_build_whose_holder_is_gone_stops_the_run() {
    let harness = Harness::new().await;
    harness.fake.destroy(HOLDER).await.expect("destroy");
    let err = harness.run_minting().await.expect_err("no holder");
    assert!(err.to_string().contains("is gone"), "{err}");
    assert!(!harness.ran_fetch());
    assert!(nothing_handed_over(&harness));
}

#[tokio::test]
async fn a_sleeping_holder_is_woken_for_the_fetch() {
    let harness = Harness::new().await;
    harness.fake.set_status(HOLDER, MachineStatus::Hibernated);
    harness.run_minting().await.expect("activated");
    assert_eq!(
        harness
            .fake
            .calls_matching(&format!("Wake({HOLDER})"))
            .len(),
        1
    );
}

#[tokio::test]
async fn a_unit_that_doesnt_install_stops_the_run() {
    let harness = Harness::new().await;
    harness.answers.lock().unit_exit = 1;
    let err = harness.run_minting().await.expect_err("unit");
    assert!(matches!(err, ActivationError::StepFailed { .. }), "{err}");
    assert!(!harness.ran(&hub_checks_script()));
    assert!(nothing_handed_over(&harness));
}

#[tokio::test]
async fn each_failed_hub_check_stops_before_any_key_is_minted() {
    let no_cloud = "/usr/local/bin/aura hub serve --dir /var/lib/aura-hub";
    let granted = "User aura-hub may run the following commands on hub1: (ALL : ALL) ALL";
    for (exec_start, sudo, features, reason) in [
        (no_cloud, "none", "zid-gate", "--cloud"),
        (GOOD_EXEC, granted, "zid-gate", "sudo"),
        (GOOD_EXEC, "none", "zid-gate,local-shell", "local-shell"),
        (GOOD_EXEC, "none", "unknown", "did not report its features"),
    ] {
        let harness = Harness::new().await;
        harness.answers.lock().checks = checks_report(exec_start, sudo, features);
        let err = harness.run_minting().await.expect_err(reason);
        assert!(matches!(err, ActivationError::Refused { .. }), "{err}");
        assert!(err.to_string().contains(reason), "{reason}: {err}");
        assert!(harness.fake.calls_matching("CreateApiKey").is_empty());
        assert!(nothing_handed_over(&harness), "{reason}");
    }
}

#[tokio::test]
async fn a_hub_machine_shared_with_the_org_is_refused() {
    let harness = Harness::new().await;
    harness.run_minting().await.expect("first");
    let mut shared = harness.fake.machine(HUB1).expect("hub");
    shared.shared = true;
    harness.fake.insert_machine(shared);
    harness.seen.lock().clear();
    harness.grants.granted.lock().clear();
    let err = harness.run_minting().await.expect_err("shared");
    assert!(err.to_string().contains("shared with the org"), "{err}");
    assert!(nothing_handed_over(&harness));
}

#[tokio::test]
async fn a_minted_key_that_reaches_the_hub_is_deleted_not_handed_over() {
    let harness = Harness::new().await;
    harness.fake.mint_member_keys(true);
    let err = harness.run_minting().await.expect_err("breach");
    assert!(
        matches!(err, ActivationError::FenceBreached { .. }),
        "{err}"
    );
    assert!(
        harness.fake.api_keys().is_empty(),
        "the minted key is deleted"
    );
    assert!(nothing_handed_over(&harness));
}

#[tokio::test]
async fn a_refused_grant_stops_before_the_restart() {
    let harness = Harness::new().await;
    *harness.grants.refuse_grant.lock() = true;
    let err = harness.run_minting().await.expect_err("grant");
    assert!(matches!(err, ActivationError::Api { .. }), "{err}");
    assert!(err.to_string().contains("FRESH_SIGN_IN_REQUIRED"), "{err}");
    assert!(!harness.ran(RESTART));
}

#[tokio::test]
async fn a_hub_that_doesnt_start_says_so() {
    let harness = Harness::new().await;
    harness.answers.lock().restart_exit = 1;
    let err = harness.run_minting().await.expect_err("restart");
    assert!(err.to_string().contains("restarting the hub"), "{err}");
}
