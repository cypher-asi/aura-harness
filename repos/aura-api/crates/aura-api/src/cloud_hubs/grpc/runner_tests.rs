//! Offline checks of runner allocation, secret handling and ID routing.

use super::*;
use crate::cloud_hubs::fake::FakeBoxd;
use crate::config::{CloudHubConfig, Secret, DEFAULT_BOXD_BASE_URL};

const NAME: &str = "queue-one";
const SNAPSHOT: &str = "clean-toolchain-7";
const SECRET: &str = "RUNNER_GITHUB";
const VALUE: &str = "sentinel-must-never-be-logged";

fn runner() -> NewHubVm {
    NewHubVm {
        name: NAME.into(),
        size: "4x16".into(),
        labels: [("aura.role".into(), "queue-runner".into())].into(),
    }
}

#[test]
fn runner_uses_only_the_reviewed_base_and_one_named_secret() {
    let vm = runner();
    let request = wire::create_runner_request(&vm, "org", SECRET, SNAPSHOT);
    assert_eq!(
        request,
        proto::CreateVmRequest {
            name: NAME.into(),
            org: "org".into(),
            shared: false,
            spec: Some(proto::MachineSpec {
                version: 1,
                base: Some(proto::MachineSpecBase {
                    kind: Some(proto::machine_spec_base::Kind::Snapshot(SNAPSHOT.into())),
                }),
                isolated: true,
                size: vm.size,
                labels: vm.labels.into_iter().collect(),
                secrets: vec![SECRET.into()],
                ..Default::default()
            }),
            ..Default::default()
        }
    );
}

fn capture_pin() -> Capture {
    Capture {
        id: "snapshot-id-123".into(),
        name: SNAPSHOT.into(),
        version: 1,
    }
}

#[test]
fn build_snapshot_requests_use_the_exact_id_and_no_runner_secret() {
    let pin = capture_pin();
    assert_eq!(
        snapshot_request(&pin, "org".into()),
        proto::GetSnapshotRequest {
            name: pin.id.clone(),
            org: "org".into()
        }
    );
    for snapshot in [None, Some(&pin)] {
        let vm = runner();
        let request = build_machine_request(&vm, "org", snapshot);
        assert_eq!(
            request,
            proto::CreateVmRequest {
                name: vm.name,
                org: "org".into(),
                delete_after_secs: Some(600),
                spec: Some(proto::MachineSpec {
                    version: 1,
                    isolated: true,
                    size: vm.size,
                    labels: vm.labels.into_iter().collect(),
                    base: snapshot.map(|_| proto::MachineSpecBase {
                        kind: Some(proto::machine_spec_base::Kind::Snapshot(pin.id.clone()))
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }
        );
    }
}

#[test]
fn build_snapshot_restore_refuses_each_form_of_inherited_access() {
    let mut clean = reply();
    clean.machine.as_mut().unwrap().spec =
        build_machine_request(&runner(), "org", Some(&capture_pin())).spec;
    assert!(wire::created_private(clean.clone(), NAME, &[]).is_ok());
    for field in [
        "machine network",
        "network",
        "env",
        "connection",
        "agent",
        "secret",
    ] {
        let mut inherited = clean.clone();
        let machine = inherited.machine.as_mut().unwrap();
        let spec = machine.spec.as_mut().unwrap();
        match field {
            "machine network" => machine.networks.push("private".into()),
            "network" => spec.networks.push("private".into()),
            "env" => {
                spec.env.insert("KEY".into(), "value".into());
            }
            "connection" => {
                spec.connections.insert("key".into(), "connection".into());
            }
            "agent" => spec.agents.push("agent".into()),
            "secret" => spec.secrets.push(SECRET.into()),
            _ => unreachable!(),
        }
        assert!(
            wire::created_private(inherited, NAME, &[]).is_err(),
            "accepted inherited {field}"
        );
    }
}

#[test]
fn build_snapshot_readiness_waits_only_for_the_pinned_pending_capture() -> Result<(), BoxdError> {
    let pin = capture_pin();
    for (status, version, ready) in [("pending", 0, false), ("ready", 1, true)] {
        let info = proto::SnapshotInfo {
            name: pin.name.clone(),
            snapshot_id: pin.id.clone(),
            status: status.into(),
            version,
            ..Default::default()
        };
        assert_eq!(snapshot_ready(&pin, &info)?, ready);
        for invalid in [
            proto::SnapshotInfo {
                snapshot_id: "replacement-id".into(),
                ..info.clone()
            },
            proto::SnapshotInfo {
                name: "different-name".into(),
                ..info.clone()
            },
            proto::SnapshotInfo {
                archived: true,
                ..info.clone()
            },
            proto::SnapshotInfo {
                failed_version: 1,
                ..info.clone()
            },
            proto::SnapshotInfo { version: 2, ..info },
        ] {
            assert!(
                matches!(
                    snapshot_ready(&pin, &invalid),
                    Err(BoxdError::Failed {
                        op: "GetSnapshot",
                        ..
                    })
                ),
                "accepted {invalid:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn github_header_secret_is_redacted_even_if_the_server_echoes_it() {
    let request = wire::runner_secret_request("org", SECRET, VALUE);
    assert_eq!(request.org, "org");
    assert_eq!(request.kind, "secret");
    assert_eq!(request.name, SECRET);
    assert!(request.value == VALUE);
    assert_eq!(request.scope, "private-unattached");
    assert_eq!(request.domains, ["github.com", "api.github.com"]);
    assert_eq!(request.replace_in, ["headers"]);
    assert!(!format!("{:?}", tonic::Request::new(request)).contains(VALUE));
    for status in [
        tonic::Status::invalid_argument(VALUE),
        tonic::Status::unavailable(VALUE),
    ] {
        let error = wire::status_error("SetVar", &status);
        assert_eq!(
            error.is_transient(),
            status.code() == tonic::Code::Unavailable
        );
        assert!(!format!("{error} {error:?}").contains(VALUE));
    }
}

fn reply() -> proto::CreateVmResponse {
    proto::CreateVmResponse {
        vm_id: "provider-id".into(),
        name: NAME.into(),
        machine: Some(proto::GetVmResponse {
            name: NAME.into(),
            vm_id: "provider-id".into(),
            isolated: true,
            region: "nyc".into(),
            spec: wire::create_runner_request(&runner(), "org", SECRET, SNAPSHOT).spec,
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn no_runner_from_an_incomplete_or_conflicting_receipt_or_inherited_secrets() {
    let mut missing = reply();
    missing.machine = None;
    assert!(wire::created_runner(missing, NAME, SECRET).is_err());
    let mut conflict = reply();
    conflict.vm_id = "different-instance".into();
    assert!(wire::created_runner(conflict, NAME, SECRET).is_err());
    let mut inherited = reply();
    if let Some(spec) = inherited.machine.as_mut().and_then(|vm| vm.spec.as_mut()) {
        spec.secrets.push("OTHER".into());
    }
    assert!(wire::created_runner(inherited, NAME, SECRET).is_err());
}

#[test]
fn exec_keeps_the_instance_id_and_region_when_a_name_moves() -> Result<(), BoxdError> {
    let client = GrpcBoxd::new(&CloudHubConfig {
        vm_accounts: None,
        recovery_seed: None,
        releases: None,
        slots: None,
        boxd_api_key: Secret::new("unused"),
        org: None,
        base_url: DEFAULT_BOXD_BASE_URL.into(),
    })?;
    let made = wire::created_runner(reply(), NAME, SECRET)?;
    for invalid in ["", " ", NAME] {
        let mut vm = made.clone();
        vm.vm_id = invalid.into();
        assert!(client.remember_runner("GetVm", vm).is_err());
    }
    let (_, id) = client.remember_runner("CreateVm", made)?;
    client.remember(NAME, "other");
    assert_eq!(id, "provider-id");
    assert_eq!(client.endpoint_of(&id), "https://nyc.boxd.sh:9443");
    assert_eq!(wire::exec_chunks(&id, "true", None)[0].vm_id, id);
    Ok(())
}

#[tokio::test]
async fn fake_never_records_values_or_reuses_an_id() -> Result<(), BoxdError> {
    let fake = FakeBoxd::new();
    let vm = runner();
    fake.set_runner_secret(SECRET, VALUE).await?;
    assert!(fake.create_runner(&vm, SECRET, " ").await.is_err());
    let (made, id) = fake.create_runner(&vm, SECRET, SNAPSHOT).await?;
    assert_eq!(fake.calls(), ["SetVar RUNNER_GITHUB", "CreateVm queue-one"]);
    assert_ne!(id, NAME);
    assert_eq!(fake.runner_instance(NAME).await?, (made, id.clone()));
    let timeout = Duration::from_secs(1);
    fake.exec(&id, "true", None, timeout).await?;
    fake.destroy(&id).await?;
    let (_, replacement) = fake.create_runner(&vm, SECRET, SNAPSHOT).await?;
    assert_ne!(replacement, id);
    assert!(matches!(
        fake.exec(&id, "true", None, timeout).await,
        Err(BoxdError::NotFound { .. })
    ));
    fake.fail_next(
        "SetVar",
        BoxdError::Failed {
            op: "SetVar",
            why: VALUE.into(),
        },
    );
    let failed = fake.set_runner_secret(SECRET, VALUE).await;
    assert!(failed.is_err() && !format!("{failed:?}").contains(VALUE));
    assert!(!fake.calls().join("\n").contains(VALUE));
    assert!(fake.state().stdins.is_empty());
    Ok(())
}

#[test]
fn incomplete_build_create_requires_its_own_provider_id() {
    let mut answer = reply();
    answer.machine = None;
    assert_eq!(super::allocation_id(&answer, NAME).unwrap(), "provider-id");
    for id in ["", NAME, " provider-id"] {
        answer.vm_id = id.into();
        assert!(super::allocation_id(&answer, NAME).is_err());
    }
    answer.vm_id = "provider-id".into();
    answer.name = "someone-else".into();
    assert!(super::allocation_id(&answer, NAME).is_err());
}

#[test]
fn encoded_create_omits_shared_and_defaults_to_private() {
    use prost::Message;
    #[derive(Message)]
    struct Visibility {
        #[prost(bool, optional, tag = "10")]
        shared: Option<bool>,
    }
    for pin in [None, Some(&capture_pin())] {
        let mut create = build_machine_request(&runner(), "billing", pin);
        let encoded = create.encode_to_vec();
        assert_eq!(Visibility::decode(&*encoded).unwrap().shared, None);
        assert!(!proto::CreateVmRequest::decode(&*encoded).unwrap().shared);
        create.shared = true;
        assert_eq!(
            Visibility::decode(&*create.encode_to_vec()).unwrap().shared,
            Some(true)
        );
    }
}

#[test]
fn visibility_is_independent_of_billing_on_the_wire() {
    use prost::Message;
    // Literal protobuf fields 11,23 (billing) versus 10,22 (sharing).
    for (bytes, shared) in [
        (b"\x5a\x01b\xba\x01\x01c".as_slice(), false),
        (b"\x52\x01o", true),
        (b"\xb2\x01\x01i", true),
    ] {
        let mut answer = reply();
        let machine = answer.machine.as_mut().unwrap();
        machine.merge(bytes).unwrap();
        assert_eq!(wire::vm_from(machine.clone()).shared, shared);
        assert_eq!(wire::created_runner(answer, NAME, SECRET).is_err(), shared);
    }
}

#[test]
fn image_needs_consistent_private_readbacks() {
    let mut answer = reply();
    let machine = answer.machine.as_mut().unwrap();
    machine.spec.as_mut().unwrap().secrets.clear();
    machine.billing_org_id = "payer".into();
    let private = machine.clone();
    assert!(wire::checked_image(&answer, private.clone(), NAME).is_ok());
    let mut shared = private.clone();
    shared.org_id = "shared".into();
    assert!(wire::checked_image(&answer, shared.clone(), NAME).is_err());
    answer.machine = Some(shared);
    assert!(wire::checked_image(&answer, private.clone(), NAME).is_err());
    answer.machine = None;
    assert!(wire::checked_image(&answer, private.clone(), NAME).is_ok());
    let mut other = private;
    other.vm_id = "replacement".into();
    assert!(wire::checked_image(&answer, other, NAME).is_err());
}
