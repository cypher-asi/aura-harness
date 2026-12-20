//! Synthetic wire messages only; no provider or owner credentials.

use super::*;
use crate::cloud_hubs::{fake::FakeBoxd, Boxd, NewHubVm};

const ID: &str = "allocation-id";
const NAME: &str = "PLAN_TEST";
const VALUE: &str = "sentinel-not-a-credential";

#[test]
fn plan_secret_is_private_and_headers_only_on_one_fixed_host() {
    for (plan, id, host) in [
        (ManagedPlan::Claude, "claude", "api.anthropic.com"),
        (ManagedPlan::Chatgpt, "chatgpt", "chatgpt.com"),
    ] {
        assert_eq!(plan.id(), id);
        let set = set_request("org".into(), plan, NAME, VALUE);
        assert_eq!(set.org, "org");
        assert_eq!(set.kind, "secret");
        assert_eq!(set.name, NAME);
        assert!(set.value == VALUE);
        assert_eq!(set.scope, "private-unattached");
        assert_eq!(set.domains, [host]);
        assert_eq!(set.replace_in, ["headers"]);
        assert!(!format!("{set:?}").contains(VALUE));
    }
    assert_eq!(
        remove_request("org".into(), NAME),
        proto::RemoveVarRequest {
            org: "org".into(),
            kind: "secret".into(),
            name: NAME.into(),
            scope: "private-unattached".into(),
        }
    );
}

fn restore() -> proto::GetVmResponse {
    let spec = proto::MachineSpec {
        version: 1,
        isolated: true,
        base: Some(proto::MachineSpecBase {
            kind: Some(proto::machine_spec_base::Kind::Snapshot("pin".into())),
        }),
        size: "2x8".into(),
        labels: [("role".into(), "node".into())].into(),
        ..Default::default()
    };
    proto::GetVmResponse {
        name: "machine".into(),
        vm_id: ID.into(),
        isolated: true,
        delete_at_ms: 1,
        created_spec: Some(spec.clone()),
        spec: Some(spec),
        ..Default::default()
    }
}

#[test]
fn patch_only_replaces_the_empty_list_on_the_verified_id() -> Result<(), BoxdError> {
    let vm = restore();
    let request = patch_request(&vm, ID, NAME)?;
    assert_eq!(request.vm, ID);
    assert_eq!(request.patch, r#"{"secrets":["PLAN_TEST"]}"#);
    assert!(!request.reboot && !request.dry_run && !request.retry_packages);
    let expected = serde_json::json!({
        "version": 1, "isolated": true, "size": "2x8", "labels": {"role":"node"},
        "base": {"snapshot":"pin"}, "egress": [],
    });
    assert_eq!(request.expected_spec, expected.to_string());
    assert!(!format!("{request:?}").contains(VALUE));
    assert!(patch_request(&vm, &vm.name, NAME).is_err());
    assert!(patch_request(&vm, "different-id", NAME).is_err());
    Ok(())
}

#[test]
fn reject_claimed_instances_and_inherited_access() -> Result<(), BoxdError> {
    for field in [
        "claimed", "shared", "network", "env", "secret", "agent", "missing",
    ] {
        let mut vm = restore();
        vm.created_spec = None;
        let spec = vm.spec.as_mut().ok_or_else(refused)?;
        match field {
            "claimed" => vm.delete_at_ms = 0,
            "shared" => vm.org_id = "other".into(),
            "network" => vm.networks.push("other".into()),
            "env" => {
                spec.env.insert("KEY".into(), VALUE.into());
            }
            "secret" => spec.secrets.push(NAME.into()),
            "agent" => spec.agents.push("other".into()),
            "missing" => vm.spec = None,
            _ => unreachable!(),
        }
        assert!(patch_request(&vm, ID, NAME).is_err(), "accepted {field}");
    }
    Ok(())
}

#[test]
fn applied_reply_never_substitutes_for_an_exact_readback() -> Result<(), BoxdError> {
    let before = restore();
    let mut after = before.clone();
    after
        .spec
        .as_mut()
        .ok_or_else(refused)?
        .secrets
        .push(NAME.into());
    let mut reply = proto::UpdateMachineSpecResponse {
        spec: after.spec.clone(),
        ..Default::default()
    };
    assert!(verify_update(&before, &after, &reply, Some(NAME), None).is_err());
    reply.applied = true;
    assert!(verify_update(&before, &after, &reply, Some(NAME), None).is_ok());
    assert!(verify_update(&before, &before, &reply, Some(NAME), None).is_err());
    for field in ["replacement", "shared", "extra", "wrong", "connection"] {
        let mut changed = after.clone();
        let spec = changed.spec.as_mut().ok_or_else(refused)?;
        match field {
            "replacement" => changed.vm_id = "other".into(),
            "shared" => changed.org = "org".into(),
            "extra" => spec.secrets.push(NAME.into()),
            "wrong" => spec.secrets = vec!["OTHER".into()],
            "connection" => {
                spec.connections.insert("key".into(), "personal".into());
            }
            _ => unreachable!(),
        }
        assert!(verify_update(&before, &changed, &reply, Some(NAME), None).is_err());
    }
    Ok(())
}

#[test]
fn claimed_switch_cas_removes_labels_and_checks_readback() -> Result<(), BoxdError> {
    let before = claimed_restore()?;
    let expected: Labels = before.labels.clone().into_iter().collect();
    let mut labels = expected.clone();
    labels.remove("aura.plan");
    labels.insert("aura.model_revision".into(), "2".into());
    let request = switch_request(&before, ID, &expected, &labels, Some(NAME), None)?;
    assert_eq!(request.vm, ID);
    assert!(!request.reboot && !request.retry_packages && !request.dry_run);
    assert_eq!(
        request.patch,
        serde_json::json!({
            "labels": {"aura.plan": null, "aura.model_revision": "2"}, "secrets": []
        })
        .to_string()
    );
    assert_eq!(
        request.expected_spec,
        serde_json::json!({
            "version": 1, "isolated": true, "size": "2x8", "labels": expected,
            "base": {"snapshot":"pin"}, "egress": [], "secrets": [NAME]
        })
        .to_string()
    );
    assert!(switch_request(&before, ID, &labels, &labels, Some(NAME), None).is_err());
    assert!(switch_request(&before, ID, &expected, &labels, None, None).is_err());
    let mut wrong = labels.clone();
    wrong.remove("role");
    assert!(switch_request(&before, ID, &expected, &wrong, Some(NAME), None).is_err());

    let mut after = before.clone();
    after.labels = labels.clone().into_iter().collect();
    let spec = after.spec.as_mut().ok_or_else(refused)?;
    spec.labels.clone_from(&after.labels);
    spec.secrets.clear();
    let mut reply = proto::UpdateMachineSpecResponse {
        applied: true,
        spec: after.spec.clone(),
        ..Default::default()
    };
    verify_update(&before, &after, &reply, None, Some(&labels))?;
    reply.reboot_required = true;
    assert!(verify_update(&before, &after, &reply, None, Some(&labels)).is_err());
    reply.reboot_required = false;
    after.labels.clear();
    assert!(verify_update(&before, &after, &reply, None, Some(&labels)).is_err());
    after.labels = labels.clone().into_iter().collect();
    after.networks.push("other".into());
    assert!(verify_update(&before, &after, &reply, None, Some(&labels)).is_err());
    assert!(switch_request(&after, ID, &labels, &expected, None, Some(NAME)).is_err());
    Ok(())
}

#[tokio::test]
async fn fake_switch_is_atomic_and_model_claim_echoes_only_revision() -> Result<(), BoxdError> {
    let fake = FakeBoxd::new();
    let vm = NewHubVm {
        name: "node".into(),
        size: "2x8".into(),
        labels: Labels::from([("aura.user".into(), "owner".into())]),
    };
    let (_, publisher) = fake.build_machine(&vm, None).await?;
    let pin = fake.capture(&publisher, &vm.name).await?;
    let (machine, id) = fake
        .build_machine(
            &NewHubVm {
                name: "restore".into(),
                ..vm
            },
            Some(&pin),
        )
        .await?;
    for name in [NAME, "NEXT"] {
        fake.set_plan_secret(ManagedPlan::Claude, name, VALUE)
            .await?;
    }
    let initial = &machine.labels;
    let mut labels = initial.clone();
    labels.insert("aura.plan_binding".into(), "binding".into());
    labels.insert("aura.model_nonce".into(), "nonce".into());
    assert!(fake
        .switch_plan(&id, initial, &labels, None, Some(NAME))
        .await
        .is_err());
    fake.attach_plan_secret(&id, NAME).await?;
    fake.retain_claimed(&id).await?;
    assert!(fake
        .switch_plan(&id, initial, &labels, None, Some("NEXT"))
        .await
        .is_err());
    fake.switch_plan(&id, initial, &labels, Some(NAME), Some("NEXT"))
        .await?;
    assert!(fake
        .switch_plan(&id, initial, initial, Some("NEXT"), None)
        .await
        .is_err());
    assert_eq!(fake.get(&id).await?.ok_or_else(refused)?.labels, labels);
    fake.switch_plan(&id, &labels, initial, Some("NEXT"), None)
        .await?;
    fake.switch_plan(&id, initial, &labels, None, Some(NAME))
        .await?;
    assert!(fake.attach_plan_secret(&id, NAME).await.is_err());
    check_model_echo(&fake, &id).await
}

async fn check_model_echo(fake: &FakeBoxd, id: &str) -> Result<(), BoxdError> {
    let out = fake
        .exec(
            id,
            "aura node claim --stdin --model-only",
            Some(br#"{"revision":42,"plans":[]}"#.to_vec()),
            CALL_TIMEOUT,
        )
        .await?;
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, br#"{"revision":42}"#);
    Ok(())
}

#[tokio::test]
async fn fake_records_only_names_and_binds_once_by_fresh_id() -> Result<(), BoxdError> {
    let fake = FakeBoxd::new();
    let mut vm = NewHubVm {
        name: "publisher".into(),
        size: "2x8".into(),
        labels: Default::default(),
    };
    let (_, publisher) = fake.build_machine(&vm, None).await?;
    let pin = fake.capture(&publisher, &vm.name).await?;
    vm.name = "restore".into();
    let (_, id) = fake.build_machine(&vm, Some(&pin)).await?;
    fake.set_plan_secret(ManagedPlan::Claude, NAME, VALUE)
        .await?;
    assert!(fake.attach_plan_secret(&vm.name, NAME).await.is_err());
    fake.attach_plan_secret(&id, NAME).await?;
    assert!(fake.attach_plan_secret(&id, NAME).await.is_err());
    vm.name = "already-claimed".into();
    let (_, claimed) = fake.build_machine(&vm, Some(&pin)).await?;
    fake.retain_claimed(&claimed).await?;
    assert!(fake.attach_plan_secret(&claimed, NAME).await.is_err());
    fake.remove_plan_secret(NAME).await?;
    fake.fail_next("RemovePlanSecret", BoxdError::NotFound { op: "RemoveVar" });
    fake.remove_plan_secret(NAME).await?;
    let calls = fake.calls();
    assert!(calls.contains(&format!("SetPlanSecret {NAME}")));
    assert!(calls.contains(&format!("AttachPlanSecret {id} {NAME}")));
    assert!(calls.contains(&format!("RemovePlanSecret {NAME}")));
    assert!(!calls.join("\n").contains(VALUE));
    assert!(fake.state().stdins.is_empty());
    Ok(())
}

#[tokio::test]
async fn fake_discards_provider_errors_even_on_readback_and_cleanup() {
    let fake = FakeBoxd::new();
    for op in ["SetPlanSecret", "AttachPlanSecret", "RemovePlanSecret"] {
        fake.fail_next(
            op,
            BoxdError::Unavailable {
                op,
                why: VALUE.into(),
            },
        );
    }
    for result in [
        fake.set_plan_secret(ManagedPlan::Chatgpt, NAME, VALUE)
            .await,
        fake.attach_plan_secret(ID, NAME).await,
        fake.remove_plan_secret(NAME).await,
    ] {
        assert!(matches!(result, Err(BoxdError::Unavailable { .. })));
        assert!(!format!("{result:?}").contains(VALUE));
    }
    assert!(!fake.calls().join("\n").contains(VALUE));
}

fn claimed_restore() -> Result<proto::GetVmResponse, BoxdError> {
    let mut before = restore();
    before.delete_at_ms = 0;
    let spec = before.spec.as_mut().ok_or_else(refused)?;
    spec.secrets.push(NAME.into());
    spec.labels.insert("aura.plan".into(), "claude".into());
    before.labels.clone_from(&spec.labels);
    Ok(before)
}
