use super::*;
use crate::cloud_hubs::recovery::Seed;

#[tokio::test]
async fn recovery_provision_is_one_shot_stdin_on_claimed_id_not_hub_receipt() {
    let mut f = Fixture::new();
    let t = tenant();
    assert!(recovery::prepare(&f.hubs, t, &mut f.slot)
        .unwrap()
        .is_none());
    f.hubs.recovery.seed = Some(Seed {
        org: t.org_id,
        user: t.user_id,
        member: "d".repeat(64),
        commit: f.image.commit.clone(),
        size: 120,
        branch: "aura/task".into(),
        digest: "e".repeat(64),
    });
    assert!(recovery::prepare(
        &f.hubs,
        aura_db::Tenant {
            user_id: aura_db::Uuid::from_u128(1),
            ..t
        },
        &mut f.slot
    )
    .unwrap()
    .is_none());
    f.account.recovery = recovery::prepare(&f.hubs, t, &mut f.slot).unwrap();
    let result = launch(
        &f.hubs,
        t,
        &f.account,
        f.slot.clone(),
        &f.image,
        &mut Diagnostic::default(),
    )
    .await
    .unwrap();
    verify_receipt(&f, &result);
    verify_liveness(&f).await;
}

async fn verify_liveness(f: &Fixture) {
    let allocation = f.hubs.recovery.allocation.lock().unwrap().clone().unwrap();
    allocation.live(&f.hubs).await.unwrap();
    // A successful exec without the exact completion receipt is insufficient.
    assert!(allocation.seeded(&f.hubs).await.is_err());
    let (mut vm, _) = f.hubs.boxd.runner_instance(&f.slot.name).await.unwrap();
    vm.status = VmStatus::Stopped;
    f.boxd.put_machine(vm.clone());
    assert!(allocation.live(&f.hubs).await.is_err());
    vm.status = VmStatus::Running;
    f.boxd.put_machine(vm);
    // Same name and labels, different instance.
    assert!(allocation.live(&f.hubs).await.is_err());
}

fn verify_receipt(f: &Fixture, result: &Value) {
    let state = f.boxd.state();
    let (cmd, stdin) = state.stdins.last().unwrap();
    assert_eq!(cmd, "sudo -n /usr/local/libexec/aura-recovery-provision");
    let config: Value = serde_json::from_slice(stdin).unwrap();
    let secret = config["secret"].as_str().unwrap();
    assert!(crate::config::is_sha256(secret));
    assert!(!result.to_string().contains(secret));
    assert_ne!(result["node_token"], config["secret"]);
    assert_eq!(
        result["machines"][0]["labels"]["aura.recovery"],
        blake3::hash(secret.as_bytes()).to_string()
    );
    assert_eq!(
        config["endpoint"],
        "https://test.invalid/v1/cloud/recovery/grant"
    );
    assert_eq!(config["binding"]["members"], json!(["d".repeat(64)]));
}
