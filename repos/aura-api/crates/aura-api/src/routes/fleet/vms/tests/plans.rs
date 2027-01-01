use super::*;
use crate::cloud_hubs::BoxdError;
use model::Plan;

const ACCESS: &str = "synthetic-plan-access";
const ACCOUNT: &str = "test-account_42";

fn claude(token: &str) -> Plan {
    Plan::Claude {
        access_token: token.into(),
    }
}

fn chatgpt(account: &str) -> Plan {
    Plan::Chatgpt {
        access_token: ACCESS.into(),
        account_id: account.into(),
    }
}

fn fixture(plan: Plan) -> Fixture {
    let mut f = Fixture::new();
    f.account.plan = Some(plan);
    f
}

fn claim(f: &Fixture) -> Value {
    let state = f.boxd.state();
    assert_eq!(state.stdins.len(), 1);
    let (cmd, stdin) = &state.stdins[0];
    assert!(cmd.ends_with("node claim --stdin"));
    assert!(!String::from_utf8_lossy(stdin).contains(ACCESS));
    assert!(!state.calls.iter().any(|call| call.contains(ACCESS)));
    serde_json::from_slice(stdin).unwrap()
}

#[tokio::test]
async fn grok_claim_has_only_the_host_bound_placeholder_and_fixed_headers() {
    let f = fixture(Plan::Grok {
        access_token: ACCESS.to_owned(),
    });
    let receipt = f.launch(&mut Diagnostic::default()).await.unwrap();
    assert_eq!(receipt["machines"][0]["labels"]["aura.plan"], "grok");
    assert!(!receipt.to_string().contains(ACCESS));
    let input = claim(&f);
    let plan = &input["plans"][0];
    assert_eq!(plan["provider"], "grok");
    assert!(plan["env"].as_str().unwrap().ends_with("_GROK"));
    assert_eq!(
        plan["headers"],
        serde_json::json!([
            ["X-XAI-Token-Auth", "xai-grok-cli"],
            ["x-grok-client-version", "1.0.13"],
            ["x-grok-client-identifier", "aura"],
            ["x-grok-client-mode", "cli"],
            ["x-authenticateresponse", "authenticate-response"]
        ])
    );
}

#[tokio::test]
async fn bootstrap_attaches_only_the_allocation_placeholder_before_claim() {
    let f = fixture(chatgpt(ACCOUNT));
    let receipt = f.launch(&mut Diagnostic::default()).await.unwrap();
    let labels = &receipt["machines"][0]["labels"];
    assert_eq!(labels["aura.plan"], "chatgpt");
    let binding = labels["aura.plan_binding"].as_str().unwrap();
    assert!(crate::config::is_sha256(binding));
    assert!(!receipt.to_string().contains(ACCOUNT));
    assert!(!receipt.to_string().contains(ACCESS));

    let input = claim(&f);
    let env = input["plans"][0]["env"].as_str().unwrap();
    assert!(env.starts_with(&format!(
        "AURA_{}_VM_",
        f.account.owner.to_ascii_uppercase()
    )));
    assert!(env.ends_with("_CHATGPT"));
    assert_eq!(
        input["plans"],
        json!([{
            "provider":"chatgpt", "env":env,
            "headers":[["originator","codex_cli_rs"],["User-Agent","codex_cli_rs/0.177.4"],
                       ["ChatGPT-Account-ID",ACCOUNT]]
        }])
    );
    let calls = f.boxd.calls();
    let setup = calls
        .iter()
        .position(|c| c.starts_with("SetPlanSecret "))
        .unwrap();
    assert!(calls[..setup].iter().any(|c| c.contains("sha256sum -c")));
    assert_eq!(calls[setup], format!("SetPlanSecret {env}"));
    assert_eq!(calls[setup + 1], format!("AttachPlanSecret fake:1 {env}"));
    assert!(calls[setup + 2..]
        .iter()
        .any(|c| c.ends_with("node claim --stdin")));
}

#[tokio::test]
async fn cancel_revokes_only_this_generation_and_holds_capacity_if_revocation_fails() {
    let f = fixture(chatgpt(ACCOUNT));
    let first = f.publish().await;
    let input = claim(&f);
    let env = input["plans"][0]["env"].as_str().unwrap();
    let binding = f.boxd.state().machines[&f.slot.name].labels["aura.plan_binding"].clone();
    f.cancel(&first).await.unwrap();
    let calls = f.boxd.calls();
    assert_eq!(calls[calls.len() - 2], "DestroyVm fake:1");
    assert_eq!(calls.last().unwrap(), &format!("RemovePlanSecret {env}"));
    assert!(f.hubs.makings.account_vm(tenant()).await.unwrap().is_none());

    let replacement = f.publish().await;
    let next: Value = serde_json::from_slice(&f.boxd.state().stdins[1].1).unwrap();
    let next_env = next["plans"][0]["env"].as_str().unwrap();
    assert_ne!(next_env, env);
    assert_ne!(
        f.boxd.state().machines[&f.slot.name].labels["aura.plan_binding"],
        binding
    );
    let op = "RemovePlanSecret";
    f.boxd.fail_next(op, BoxdError::PermissionDenied { op });
    assert!(matches!(f.cancel(&replacement).await, Err(Error::Fleet)));
    let calls = f.boxd.calls();
    assert_eq!(
        calls.last().unwrap(),
        &format!("RemovePlanSecret {next_env}")
    );
    assert!(f.boxd.state().machines.is_empty());
    assert_eq!(
        f.hubs.makings.account_vm(tenant()).await.unwrap(),
        Some((f.slot.name, replacement))
    );
}

#[tokio::test]
async fn failed_claim_revokes_claude_grant_even_if_destroy_is_uncertain() {
    for fail_destroy in [false, true] {
        let f = fixture(claude(ACCESS));
        f.boxd.state().claim_reply = None;
        if fail_destroy {
            let op = "DestroyVm";
            f.boxd.fail_next(op, BoxdError::PermissionDenied { op });
        }
        let mut diagnostic = Diagnostic::default();
        assert!(matches!(f.launch(&mut diagnostic).await, Err(Error::Fleet)));
        assert_eq!(diagnostic.stage, "plan_claim");
        let input = claim(&f);
        let plan = &input["plans"][0];
        assert_eq!(plan["provider"], "claude");
        assert_eq!(
            plan["headers"],
            json!([["anthropic-beta", "oauth-2025-04-20"]])
        );
        let env = plan["env"].as_str().unwrap();
        assert!(env.ends_with("_CLAUDE"));
        let calls = f.boxd.calls();
        assert_eq!(calls.last().unwrap(), &format!("RemovePlanSecret {env}"));
        assert_eq!(f.boxd.state().machines.is_empty(), !fail_destroy);
        let reservation = f.hubs.makings.account_vm(tenant()).await.unwrap();
        assert_eq!(reservation.is_some(), fail_destroy);
    }
}

#[tokio::test]
async fn failed_attachment_never_claims_and_failed_cleanup_keeps_reservation() {
    for fail_remove in [false, true] {
        let f = fixture(claude(ACCESS));
        let op = "AttachPlanSecret";
        f.boxd.fail_next(op, BoxdError::PermissionDenied { op });
        if fail_remove {
            let op = "RemovePlanSecret";
            f.boxd.fail_next(op, BoxdError::PermissionDenied { op });
        }
        let mut diagnostic = Diagnostic::default();
        assert!(matches!(f.launch(&mut diagnostic).await, Err(Error::Fleet)));
        assert_eq!(diagnostic.stage, "plan_attachment");
        let calls = f.boxd.calls();
        let env = calls
            .iter()
            .find_map(|c| c.strip_prefix("SetPlanSecret "))
            .unwrap();
        assert_eq!(calls.last().unwrap(), &format!("RemovePlanSecret {env}"));
        assert!(f.boxd.state().stdins.is_empty());
        assert!(f.boxd.state().machines.is_empty());
        let reservation = f.hubs.makings.account_vm(tenant()).await.unwrap();
        if fail_remove {
            assert_eq!(diagnostic.cleanup, "plan_cleanup_uncertain");
            assert_eq!(reservation.unwrap().0, f.account.name);
        } else {
            assert_eq!(diagnostic.cleanup, "destroy_confirmed");
            assert!(reservation.is_none());
        }
    }
}

#[tokio::test]
async fn invalid_plan_fields_fail_before_reservation_or_creation() {
    for plan in [
        claude(""),
        claude("invalid\nvalue"),
        claude(&"x".repeat(16385)),
        chatgpt(""),
        chatgpt("other\r\nheader"),
        chatgpt(&"a".repeat(129)),
    ] {
        let f = fixture(plan);
        let mut diagnostic = Diagnostic::default();
        let result = f.launch(&mut diagnostic).await;
        assert!(matches!(result, Err(Error::Fleet)));
        assert_eq!(diagnostic.stage, "plan_validation");
        assert!(f.hubs.makings.account_vm(tenant()).await.unwrap().is_none());
        assert!(f.boxd.calls().iter().all(|c| c.starts_with("Get")));
    }
}

#[test]
fn client_cannot_choose_a_template_or_supply_a_refresh_grant() {
    for (field, value) in [
        ("env", json!("CUSTOM_ENV")),
        ("host", json!("test.invalid")),
        ("headers", json!([["X-Test", "override"]])),
        ("system_preamble", json!("override")),
        ("refresh_token", json!("synthetic-refresh")),
    ] {
        let mut plan = json!({"provider":"claude","access_token":ACCESS});
        plan[field] = value;
        assert!(serde_json::from_value::<Plan>(plan).is_err());
    }
    let no_account = json!({"provider":"chatgpt","access_token":ACCESS});
    assert!(serde_json::from_value::<Plan>(no_account).is_err());
}

#[tokio::test]
async fn a_starting_member_must_reach_running_on_the_same_allocation() {
    for changed in [false, true] {
        let mut f = fixture(chatgpt(ACCOUNT));
        f.account.generation = Some(f.publish().await);
        let name = &f.slot.name;
        let agent = &f.slot.labels["aura.agent"];
        let mut diagnostic = Diagnostic::default();
        f.boxd.state().machines.get_mut(name).unwrap().status = VmStatus::Starting;
        let before = f.boxd.calls().len();
        let wait = model::running_target(&f.hubs, &f.account, agent, &mut diagnostic);
        tokio::pin!(wait);
        tokio::select! {
            result = &mut wait => panic!("authorized before VM was running: {result:?}"),
            () = tokio::time::sleep(Duration::from_millis(10)) => {}
        }
        {
            let mut state = f.boxd.state();
            let vm = state.machines.get_mut(name).unwrap();
            vm.status = VmStatus::Running;
            if changed {
                vm.labels.insert(GENERATION.into(), "0".repeat(64));
            }
        }
        assert_eq!(wait.await.is_ok(), !changed);
        assert!(f.boxd.calls()[before..]
            .iter()
            .all(|call| call.starts_with("GetVm ")));
    }
}
