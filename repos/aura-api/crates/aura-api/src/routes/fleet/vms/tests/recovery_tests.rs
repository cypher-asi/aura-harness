use super::*;
use crate::cloud_hubs::recovery::Seed;

#[tokio::test]
async fn recovery_provision_is_one_shot_stdin_on_claimed_id_not_hub_receipt() {
    let (f, result) = enrolled().await;
    verify_receipt(&f, &result);
    verify_replicas(&f, &result).await;
    verify_liveness(&f).await;
    verify_replacement(&f).await;
}

async fn enrolled() -> (Fixture, Value) {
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
    (f, result)
}

async fn verify_replacement(f: &Fixture) {
    let t = tenant();
    let allocation = recovery::load(&f.hubs).await.unwrap();
    let name = &allocation.slot.name;
    f.hubs
        .makings
        .release_vm(t, &allocation.slot.labels[GENERATION])
        .await
        .unwrap();
    assert!(f
        .hubs
        .makings
        .reserve_vm(t, name, &"f".repeat(64))
        .await
        .unwrap());
    assert!(recovery::load(&f.hubs).await.is_err());
}

async fn verify_liveness(f: &Fixture) {
    let allocation = recovery::load(&f.hubs).await.unwrap();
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

async fn verify_replicas(f: &Fixture, result: &Value) {
    let original = recovery::load(&f.hubs).await.unwrap();
    let receipt = f
        .hubs
        .makings
        .read_recovery(
            tenant(),
            &original.slot.name,
            &original.slot.labels[GENERATION],
        )
        .await
        .unwrap()
        .unwrap();
    assert!(!receipt.contains(result["node_token"].as_str().unwrap()));
    assert!(!receipt.contains(f.account.recovery.as_ref().unwrap().expose()));
    for _ in 0..2 {
        let mut replica = Fixture::new().hubs;
        replica.makings = f.hubs.makings.clone();
        replica.boxd = f.hubs.boxd.clone();
        replica.recovery.seed = f.hubs.recovery.seed.clone();
        let cold = recovery::load(&replica).await.unwrap();
        assert!(original == cold);
        cold.live(&replica).await.unwrap();
        replica.recovery.seed.as_mut().unwrap().size += 1;
        assert!(recovery::load(&replica).await.is_err());
    }
    let seed = f.hubs.recovery.seed.as_ref().unwrap();
    for claim in ["a".repeat(64), "b".repeat(64)] {
        let proof = json!({"node":original.slot.name,"member":seed.member,"claim":claim,"seed":{"commit":seed.commit,"branch":seed.branch,"size":seed.size,"digest":seed.digest,"grant":original.seed_grant}});
        f.boxd.state().guest_exec = Some(Arc::new(move |cmd, stdin, _| {
            assert_eq!(cmd, "sudo -n /usr/local/libexec/aura-recovery-probe");
            assert!(stdin.is_empty());
            crate::cloud_hubs::boxd::ExecOut {
                exit_code: 0,
                stdout: proof.to_string().into_bytes(),
                stderr: vec![],
            }
        }));
        assert_eq!(original.seeded(&f.hubs).await.unwrap(), claim);
    }
    f.boxd.state().guest_exec = None;
}

fn owner() -> Account {
    Account::new("tenant".into(), "subject")
}

#[tokio::test]
async fn diagnosis_is_owner_only_and_never_returns_machine_data() {
    let (mut f, _) = enrolled().await;
    let t = tenant();
    let before = f.boxd.calls().len();
    let other = aura_db::Uuid::from_u128(1);
    for foreign in [
        aura_db::Tenant { org_id: other, ..t },
        aura_db::Tenant {
            user_id: other,
            ..t
        },
    ] {
        assert_eq!(
            diagnostics::compare(&f.hubs, foreign, owner()).await,
            json!({"comparison":"unknown"})
        );
    }
    assert_eq!(f.boxd.calls().len(), before);
    assert!(
        serde_json::from_value::<Request>(json!({"action":"diagnose","name":f.slot.name})).is_err()
    );
    let reservation = f.hubs.makings.account_vm(t).await.unwrap();
    assert_eq!(
        diagnostics::compare(&f.hubs, t, owner()).await,
        json!({"comparison":"match"})
    );
    f.hubs.recovery.seed = None;
    assert_eq!(
        diagnostics::compare(&f.hubs, t, owner()).await,
        json!({"comparison":"unknown"})
    );
    let get = format!("GetVm {}", f.slot.name);
    assert_eq!(&f.boxd.calls()[before..], &[get.clone(), get]);
    assert_eq!(f.hubs.makings.account_vm(t).await.unwrap(), reservation);
}

#[tokio::test]
async fn diagnosis_rejects_replaced_instances_and_racing_generations() {
    let (f, _) = enrolled().await;
    let t = tenant();
    let snapshot = owner().reserved(&f.hubs, t).await.unwrap();
    verify_replacement(&f).await;
    assert_eq!(
        diagnostics::check_snapshot(&f.hubs, t, &snapshot)
            .await
            .unwrap(),
        diagnostics::Comparison::Mismatch
    );
    assert_eq!(
        diagnostics::compare(&f.hubs, t, owner()).await,
        json!({"comparison":"mismatch"})
    );
    let (f, _) = enrolled().await;
    let (vm, _) = f.hubs.boxd.runner_instance(&f.slot.name).await.unwrap();
    f.boxd.put_machine(vm);
    assert_eq!(
        diagnostics::compare(&f.hubs, t, owner()).await,
        json!({"comparison":"mismatch"})
    );
}
