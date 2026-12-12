use super::charge::check_cost;
use super::{append_cost_observability_properties, effective_required_cents, CheckBalanceRequest};

#[test]
fn check_cost_allows_zero_to_the_maximum() {
    assert!(check_cost(0, 100).is_ok());
    assert!(check_cost(100, 100).is_ok());
    assert!(check_cost(101, 100).is_err());
    assert!(check_cost(-1, 100).is_err());
    assert!(check_cost(i64::MIN, 100).is_err());
    assert!(check_cost(i64::MAX, 100).is_err());
}

#[test]
fn effective_required_cents_uses_model_pricing_for_zero_required_balance() {
    let pricing = z_billing_core::PricingConfig::default();
    let request = CheckBalanceRequest {
        user_id: "user-1".to_string(),
        required_cents: 0,
        zero_pro_user: None,
        provider: Some("openai".to_string()),
        model: Some("aura-gpt-5-4".to_string()),
    };

    assert_eq!(effective_required_cents(&pricing, false, &request), 3);
}

#[test]
fn effective_required_cents_same_for_zero_pro_and_non_pro() {
    let pricing = z_billing_core::PricingConfig::default();
    let request = CheckBalanceRequest {
        user_id: "user-1".to_string(),
        required_cents: 0,
        zero_pro_user: Some(true),
        provider: Some("anthropic".to_string()),
        model: Some("aura-claude-opus-4-7".to_string()),
    };

    // 20% markup for everyone — Zero Pro gets same reserve
    assert_eq!(effective_required_cents(&pricing, true, &request), 5);
}

#[test]
fn effective_required_cents_preserves_explicit_requirement() {
    let pricing = z_billing_core::PricingConfig::default();
    let request = CheckBalanceRequest {
        user_id: "user-1".to_string(),
        required_cents: 50,
        zero_pro_user: None,
        provider: Some("openai".to_string()),
        model: Some("aura-gpt-5-4".to_string()),
    };

    assert_eq!(effective_required_cents(&pricing, false, &request), 50);
}

#[test]
fn cost_observability_metadata_becomes_financial_mixpanel_properties() {
    let metadata = serde_json::json!({
        "org_id": "org-1",
        "cost_observability": {
            "schema_version": 1,
            "estimated_provider_cost_microusd": 80_000,
            "estimate_source": "static_model_rates",
            "pricing_source": "test-pricing",
            "markup_bps": 2_000,
            "uncached_input_tokens": 12,
            "cache_read_input_tokens": 34,
            "web_search_requests": 1,
            "code_execution_requests": 2,
            "service_tier": "standard",
            "speed": "fast"
        }
    });
    let mut props = serde_json::json!({ "billed_cost_cents": 10 });

    append_cost_observability_properties(&mut props, &metadata, 10, "aura-gateway");

    assert_eq!(props["estimated_provider_cost_cents"], 8.0);
    assert_eq!(props["estimated_gross_margin_cents"], 2.0);
    assert_eq!(props["estimated_gross_margin_percent"], 20.0);
    assert_eq!(props["cache_read_input_tokens"], 34);
    assert_eq!(props["web_search_requests"], 1);
    assert_eq!(props["code_execution_requests"], 2);
    assert_eq!(props["org_id"], "org-1");
    assert_eq!(props["service_tier"], "standard");
    assert_eq!(props["speed"], "fast");
}

#[test]
fn cost_observability_metadata_is_ignored_from_other_services() {
    let metadata = serde_json::json!({
        "cost_observability": {
            "estimated_provider_cost_microusd": 1
        }
    });
    let mut props = serde_json::json!({});

    append_cost_observability_properties(&mut props, &metadata, 10, "untrusted-service");

    assert!(props.get("estimated_provider_cost_microusd").is_none());
}
