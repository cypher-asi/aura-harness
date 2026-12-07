#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test fixtures compute expected credit counts"
)]

use z_billing_core::Plan;

use super::stripe_checkout::plan_from_invoice_lines_with_resolver;
use super::stripe_subscriptions::prorated_upgrade_credits;

// ----- prorated_upgrade_credits -----

#[test]
fn prorated_upgrade_credits_basic_upgrade_with_prior_grant() {
    // Pro → Crusader: (12,000 − 5,000) × (1.89 / 30) ≈ 441
    let cycle = 30 * 86_400_i64;
    let remaining = (1.89_f64 * 86_400_f64) as i64;
    let credits = prorated_upgrade_credits(12_000, 5_000, cycle, remaining);
    assert!(
        (credits - 441).abs() <= 1,
        "expected credits ≈ 441, got {credits}",
    );
}

#[test]
fn prorated_upgrade_credits_no_prior_grant_returns_full_proration() {
    // Edge case: no prior grant in cycle → grant full new-tier × ratio.
    let cycle = 30 * 86_400_i64;
    let remaining = 10 * 86_400_i64;
    let credits = prorated_upgrade_credits(12_000, 0, cycle, remaining);
    assert_eq!(credits, 4_000); // 12_000 × 10/30
}

#[test]
fn prorated_upgrade_credits_zero_remaining_returns_zero() {
    let cycle = 30 * 86_400_i64;
    assert_eq!(prorated_upgrade_credits(12_000, 5_000, cycle, 0), 0);
}

#[test]
fn prorated_upgrade_credits_negative_remaining_clamps_to_zero() {
    let cycle = 30 * 86_400_i64;
    assert_eq!(prorated_upgrade_credits(12_000, 5_000, cycle, -10_000), 0);
}

#[test]
fn prorated_upgrade_credits_zero_or_negative_cycle_returns_zero() {
    assert_eq!(prorated_upgrade_credits(12_000, 5_000, 0, 86_400), 0);
    assert_eq!(prorated_upgrade_credits(12_000, 5_000, -1, 86_400), 0);
}

#[test]
fn prorated_upgrade_credits_full_cycle_returns_full_diff() {
    // remaining == cycle → ratio = 1.0 → diff = plan − already.
    let cycle = 30 * 86_400_i64;
    assert_eq!(prorated_upgrade_credits(12_000, 5_000, cycle, cycle), 7_000);
}

#[test]
fn prorated_upgrade_credits_remaining_exceeds_cycle_clamps_to_full_diff() {
    // Defensive: a remaining > cycle should never happen, but ratio clamps to 1.0.
    let cycle = 30 * 86_400_i64;
    assert_eq!(
        prorated_upgrade_credits(12_000, 5_000, cycle, cycle * 2),
        7_000
    );
}

#[test]
fn prorated_upgrade_credits_already_granted_equals_plan_returns_zero() {
    // No remaining differential to grant.
    let cycle = 30 * 86_400_i64;
    let remaining = 10 * 86_400_i64;
    assert_eq!(
        prorated_upgrade_credits(12_000, 12_000, cycle, remaining),
        0
    );
}

#[test]
fn prorated_upgrade_credits_already_granted_exceeds_plan_returns_zero() {
    // Downgrade-like input: already-granted > new-tier-credits → no grant.
    let cycle = 30 * 86_400_i64;
    let remaining = 10 * 86_400_i64;
    assert_eq!(prorated_upgrade_credits(5_000, 12_000, cycle, remaining), 0);
}

#[test]
fn prorated_upgrade_credits_short_calendar_month() {
    // Cycle anchored Jan 31 → Feb 28: 28-day cycle.
    // Pro → Crusader with 5 days remaining: (12,000 − 5,000) × (5/28) ≈ 1250.
    let cycle = 28 * 86_400_i64;
    let remaining = 5 * 86_400_i64;
    let credits = prorated_upgrade_credits(12_000, 5_000, cycle, remaining);
    assert!(
        (credits - 1250).abs() <= 1,
        "expected credits ≈ 1250, got {credits}",
    );
}

// ----- plan_from_invoice_lines_with_resolver -----

fn test_resolver(price_id: &str) -> Plan {
    match price_id {
        "price_pro" => Plan::Pro,
        "price_crusader" => Plan::Crusader,
        "price_sage" => Plan::Sage,
        _ => Plan::Mortal,
    }
}

#[test]
fn plan_from_invoice_lines_picks_largest_positive() {
    // Proration invoice: negative line for unused old tier + positive line for new tier.
    let data = serde_json::json!({
        "lines": {
            "data": [
                {"amount": -63, "price": {"id": "price_pro"}},
                {"amount": 378, "price": {"id": "price_crusader"}}
            ]
        }
    });
    let plan = plan_from_invoice_lines_with_resolver(&data, test_resolver);
    assert_eq!(plan, Some(Plan::Crusader));
}

#[test]
fn plan_from_invoice_lines_picks_largest_among_multiple_positive() {
    let data = serde_json::json!({
        "lines": {
            "data": [
                {"amount": 100, "price": {"id": "price_pro"}},
                {"amount": 6000, "price": {"id": "price_crusader"}},
                {"amount": 200, "price": {"id": "price_pro"}}
            ]
        }
    });
    let plan = plan_from_invoice_lines_with_resolver(&data, test_resolver);
    assert_eq!(plan, Some(Plan::Crusader));
}

#[test]
fn plan_from_invoice_lines_no_positive_returns_none() {
    let data = serde_json::json!({
        "lines": {
            "data": [
                {"amount": -500, "price": {"id": "price_pro"}},
                {"amount": -300, "price": {"id": "price_crusader"}}
            ]
        }
    });
    let plan = plan_from_invoice_lines_with_resolver(&data, test_resolver);
    assert_eq!(plan, None);
}

#[test]
fn plan_from_invoice_lines_empty_data_returns_none() {
    let data = serde_json::json!({"lines": {"data": []}});
    let plan = plan_from_invoice_lines_with_resolver(&data, test_resolver);
    assert_eq!(plan, None);
}

#[test]
fn plan_from_invoice_lines_missing_lines_returns_none() {
    let data = serde_json::json!({});
    let plan = plan_from_invoice_lines_with_resolver(&data, test_resolver);
    assert_eq!(plan, None);
}

#[test]
fn plan_from_invoice_lines_lines_without_price_skipped() {
    let data = serde_json::json!({
        "lines": {
            "data": [
                {"amount": 1000},
                {"amount": 500, "price": {"id": "price_pro"}}
            ]
        }
    });
    let plan = plan_from_invoice_lines_with_resolver(&data, test_resolver);
    // Line without price is filtered out; only the price_pro line remains.
    assert_eq!(plan, Some(Plan::Pro));
}
