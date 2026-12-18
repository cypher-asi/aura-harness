//! Plan access, which the launch routes reuse (`model::Plan`).
use super::*;
use model::Plan;

const ACCESS: &str = "synthetic-plan-access";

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

#[test]
fn invalid_plan_fields_label_nothing() {
    for plan in [
        claude(""),
        claude("invalid\nvalue"),
        claude(&"x".repeat(16385)),
        chatgpt(""),
        chatgpt("other\r\nheader"),
        chatgpt(&"a".repeat(129)),
    ] {
        assert!(plan.launch_labels(&generation()).is_none());
    }
    let labels = chatgpt("test-account_42")
        .launch_labels(&generation())
        .unwrap();
    assert_eq!(labels["aura.plan"], "chatgpt");
    assert!(crate::config::is_sha256(&labels["aura.plan_binding"]));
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
