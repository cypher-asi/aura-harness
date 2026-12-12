use std::sync::Arc;

use parking_lot::Mutex;

use super::*;
use crate::fake::FakeProvider;
use crate::provider::VmProvider;

const HUB1: &str = "aura-hub-1";
const KEY: &str = "bxd_org_key_0123456789abcdef";
const GOOD_EXEC: &str = "{ path=/usr/local/bin/aura ; argv[]=/usr/local/bin/aura hub serve \
                         --cloud --dir /var/lib/aura-hub ; ignore_errors=no }";

fn plan(install: &str, machine: &str) -> HubActivation {
    HubActivation {
        install_id: install.to_string(),
        machine: machine.to_string(),
        origin: MachineOrigin::Fresh,
        size: MachineSize::S2x8,
    }
}

async fn with_hub() -> FakeProvider {
    let fake = FakeProvider::new();
    create_hub_machine(&fake, &plan("inst-1", HUB1))
        .await
        .expect("hub");
    fake
}

/// Make the hub's checks report `exec_start`, `user`, `sudo` and
/// `features`; every other command succeeds silently.
fn report_checks(fake: &FakeProvider, exec_start: &str, user: &str, sudo: &str, features: &str) {
    let report =
        format!("exec_start={exec_start}\nuser={user}\nsudo={sudo}\nfeatures={features}\n");
    fake.on_exec(Arc::new(move |_, command, _| {
        let stdout = if command == hub_checks_script() {
            report.clone().into_bytes()
        } else {
            Vec::new()
        };
        ExecOutput {
            exit_code: 0,
            stdout,
            stderr: Vec::new(),
        }
    }));
}

#[tokio::test]
async fn the_hub_machine_is_private_isolated_and_labelled() {
    let fake = FakeProvider::new();
    let made = create_hub_machine(&fake, &plan("inst-1", HUB1))
        .await
        .expect("hub");
    assert_eq!(made.name, HUB1);
    let info = fake.machine(HUB1).expect("made");
    assert!(info.isolated && !info.shared, "{info:?}");
    assert_eq!(
        info.labels.get(LABEL_ROLE).map(String::as_str),
        Some(ROLE_HUB)
    );
    assert_eq!(
        info.labels.get(LABEL_INSTALL).map(String::as_str),
        Some("inst-1")
    );
    assert!(fake.machine_secrets(HUB1).is_empty());
    let spec = plan("inst-1", HUB1).spec();
    assert!(spec.env.is_empty() && spec.networks.is_empty() && spec.secrets.is_empty());
    assert_eq!(spec.size, MachineSize::S2x8);
}

#[tokio::test]
async fn a_second_hub_for_the_same_install_is_refused() {
    let fake = with_hub().await;
    let err = create_hub_machine(&fake, &plan("inst-1", "aura-hub-2"))
        .await
        .expect_err("second");
    assert!(matches!(err, ActivationError::HubExists { .. }), "{err}");
    assert!(err.to_string().contains(HUB1), "{err}");
    assert!(fake.machine("aura-hub-2").is_none());
    create_hub_machine(&fake, &plan("inst-2", "aura-hub-2"))
        .await
        .expect("another install's hub");
}

#[tokio::test]
async fn a_hub_machine_is_never_forked() {
    let fake = with_hub().await;
    let fork = HubActivation {
        origin: MachineOrigin::Fork(HUB1.into()),
        ..plan("inst-2", "aura-hub-2")
    };
    let err = create_hub_machine(&fake, &fork).await.expect_err("fork");
    assert!(err.to_string().contains("never forked"), "{err}");
    assert!(fake.calls_matching("Create(aura-hub-2").is_empty());
}

#[tokio::test]
async fn the_unit_is_installed_from_stdin_and_a_failure_says_why() {
    let fake = with_hub().await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&seen);
    fake.on_exec(Arc::new(move |_, command, stdin| {
        record
            .lock()
            .push((command.to_string(), stdin.map(<[u8]>::to_vec)));
        ExecOutput::default()
    }));
    install_hub_unit(&fake, HUB1).await.expect("install");
    let seen = seen.lock().clone();
    assert_eq!(
        seen,
        vec![(
            install_hub_unit_script(),
            Some(HUB_UNIT.as_bytes().to_vec())
        )]
    );
    fake.on_exec(Arc::new(|_, _, _| ExecOutput {
        exit_code: 1,
        stdout: Vec::new(),
        stderr: b"useradd: cannot lock /etc/passwd".to_vec(),
    }));
    let err = install_hub_unit(&fake, HUB1).await.expect_err("fails");
    assert!(err.to_string().contains("cannot lock /etc/passwd"), "{err}");
}

#[tokio::test]
async fn a_hub_in_cloud_mode_on_its_own_machine_passes() {
    let fake = with_hub().await;
    report_checks(&fake, GOOD_EXEC, HUB_USER, "none", "zid-gate");
    check_hub(&fake, HUB1).await.expect("passes");
}

#[tokio::test]
async fn a_hub_without_cloud_with_sudo_or_local_shell_is_refused() {
    let fake = with_hub().await;
    let no_cloud = "/usr/local/bin/aura hub serve --dir /var/lib/aura-hub";
    let granted = "User aura-hub may run the following commands on hub1: (ALL : ALL) ALL";
    for (exec_start, sudo, features, reason) in [
        (no_cloud, "none", "", "--cloud"),
        (GOOD_EXEC, granted, "", "sudo"),
        (GOOD_EXEC, "none", "desktop,local-shell", "local-shell"),
    ] {
        report_checks(&fake, exec_start, HUB_USER, sudo, features);
        let err = check_hub(&fake, HUB1).await.expect_err(reason);
        assert!(matches!(err, ActivationError::Refused { .. }), "{err}");
        assert!(err.to_string().contains(reason), "{reason}: {err}");
    }
}

#[tokio::test]
async fn a_shared_or_unisolated_hub_machine_is_refused() {
    let fake = with_hub().await;
    report_checks(&fake, GOOD_EXEC, HUB_USER, "none", "");
    let good = fake.machine(HUB1).expect("hub");
    for (machine, reason) in [
        (
            MachineInfo {
                shared: true,
                ..good.clone()
            },
            "shared",
        ),
        (
            MachineInfo {
                isolated: false,
                ..good.clone()
            },
            "not isolated",
        ),
        (
            MachineInfo {
                labels: BTreeMap::new(),
                ..good.clone()
            },
            "aura.role=hub",
        ),
    ] {
        fake.insert_machine(machine);
        let err = check_hub(&fake, HUB1).await.expect_err(reason);
        assert!(err.to_string().contains(reason), "{reason}: {err}");
    }
    fake.destroy(HUB1).await.expect("destroy");
    let err = check_hub(&fake, HUB1).await.expect_err("gone");
    assert!(matches!(err, ActivationError::Provider { .. }), "{err}");
}

#[tokio::test]
async fn an_org_key_that_reaches_only_shared_machines_passes_the_fence() {
    let fake = with_hub().await;
    fake.reach_only_shared(true);
    check_fence(&fake, HUB1).await.expect("fenced");
    assert_eq!(fake.calls_matching(&format!("Exec({HUB1}")).len(), 1);
}

#[tokio::test]
async fn a_key_that_reaches_the_hub_machine_is_refused() {
    let fake = with_hub().await;
    let err = check_fence(&fake, HUB1).await.expect_err("member key");
    assert!(
        matches!(err, ActivationError::FenceBreached { .. }),
        "{err}"
    );
    assert!(err.to_string().starts_with(FENCE_BREACH), "{err}");
}

#[tokio::test]
async fn a_fence_check_boxd_cant_answer_is_not_a_pass() {
    let fake = with_hub().await;
    fake.reach_only_shared(true);
    fake.refuse("GetVm");
    let err = check_fence(&fake, HUB1).await.expect_err("timed out");
    assert!(
        matches!(err, ActivationError::Provider { op: "GetVm", .. }),
        "{err}"
    );
}

#[tokio::test]
async fn the_fleet_key_goes_only_on_stdin() {
    let fake = with_hub().await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&seen);
    fake.on_exec(Arc::new(move |_, command, stdin| {
        record
            .lock()
            .push((command.to_string(), stdin.map(<[u8]>::to_vec)));
        ExecOutput::default()
    }));
    hand_over_fleet_key(&fake, HUB1, KEY)
        .await
        .expect("handed over");
    let seen = seen.lock().clone();
    assert_eq!(
        seen,
        vec![(hub_key_file_script(), Some(KEY.as_bytes().to_vec()))]
    );
    for call in fake.calls() {
        assert!(!call.contains(KEY), "{call}");
    }
    let err = hand_over_fleet_key(&fake, HUB1, " ")
        .await
        .expect_err("empty");
    assert!(err.to_string().contains("empty"), "{err}");
}

#[test]
fn the_key_file_is_the_hub_users_alone() {
    let script = hub_key_file_script();
    assert!(HUB_BOXD_KEY_FILE.starts_with(&format!("{HUB_DATA_DIR}/")));
    assert!(script.contains(&format!(
        "sudo install -o {HUB_USER} -g {HUB_USER} -m 0600 /dev/stdin {HUB_BOXD_KEY_FILE}"
    )));
    assert!(script.contains("umask 077"));
    assert!(!script.contains("echo") && !script.contains("BOXD_API_KEY"));
}
