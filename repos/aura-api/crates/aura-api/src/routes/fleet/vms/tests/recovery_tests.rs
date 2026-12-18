//! Recovery enrollment and its checks, which launched machines use
//! (`recovery::launched`).
use super::*;
use crate::cloud_hubs::recovery::Seed;
use crate::config::Secret;
use crate::routes::fleet::vms::recovery::launched::enroll_launched;

const NODE_TOKEN: &str = "synthetic-node-bearer";

#[tokio::test]
async fn enrollment_is_one_shot_stdin_on_the_recorded_instance() {
    let (f, bearer) = enrolled().await;
    verify_receipt(&f, &bearer);
    verify_replicas(&f, &bearer).await;
    verify_liveness(&f).await;
    verify_replacement(&f).await;
}

/// A legacy-labelled machine of the seed's member, enrolled for recovery.
async fn enrolled() -> (Fixture, Secret) {
    let mut f = Fixture::new();
    let t = tenant();
    f.hubs.recovery.seed = Some(Seed {
        org: t.org_id,
        user: t.user_id,
        member: "d".repeat(64),
        commit: "b".repeat(40),
        size: 120,
        branch: "aura/task".into(),
        digest: "e".repeat(64),
    });
    let bearer = Secret::new("f".repeat(64));
    let mut labels = f.labels();
    labels.insert(
        "aura.recovery".into(),
        blake3::hash(bearer.expose().as_bytes()).to_string(),
    );
    let slot = f.legacy(labels).await;
    enroll_launched(&f.hubs, t, &slot, "fake:1", NODE_TOKEN, &bearer)
        .await
        .unwrap();
    let execs = f.boxd.state().stdins.len();
    // Already enrolled for this generation: a re-run attaches nothing.
    enroll_launched(&f.hubs, t, &slot, "fake:1", NODE_TOKEN, &bearer)
        .await
        .unwrap();
    assert_eq!(f.boxd.state().stdins.len(), execs);
    (f, bearer)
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
    let (mut vm, _) = f.hubs.boxd.runner_instance(&f.account.name).await.unwrap();
    vm.status = VmStatus::Stopped;
    f.boxd.put_machine(vm.clone());
    assert!(allocation.live(&f.hubs).await.is_err());
    vm.status = VmStatus::Running;
    f.boxd.put_machine(vm);
    // Same name and labels, different instance.
    assert!(allocation.live(&f.hubs).await.is_err());
}

fn verify_receipt(f: &Fixture, bearer: &Secret) {
    let state = f.boxd.state();
    let (cmd, stdin) = state.stdins.last().unwrap();
    assert_eq!(cmd, "sudo -n /usr/local/libexec/aura-recovery-provision");
    let config: Value = serde_json::from_slice(stdin).unwrap();
    assert_eq!(config["secret"], bearer.expose());
    assert_eq!(
        config["endpoint"],
        "https://test.invalid/v1/cloud/recovery/grant"
    );
    assert_eq!(config["binding"]["members"], json!(["d".repeat(64)]));
    assert_eq!(config["binding"]["node"], f.account.name);
}

async fn verify_replicas(f: &Fixture, bearer: &Secret) {
    let original = recovery::load(&f.hubs).await.unwrap();
    assert_eq!(
        original.seed_grant,
        blake3::hash(format!("Bearer {NODE_TOKEN}").as_bytes()).to_string()
    );
    let receipt = f
        .hubs
        .makings
        .read_recovery(tenant(), &original.slot.name, &generation())
        .await
        .unwrap()
        .unwrap();
    assert!(!receipt.contains(NODE_TOKEN));
    assert!(!receipt.contains(bearer.expose()));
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
    verify_probe(f, &original).await;
}

async fn verify_probe(f: &Fixture, original: &crate::cloud_hubs::recovery::Allocation) {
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
