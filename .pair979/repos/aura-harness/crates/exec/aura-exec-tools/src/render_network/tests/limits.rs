//! Reading the limits from config, and reporting bad values.

use crate::render_network::{SpendLimits, Tier};
use std::collections::HashMap;

fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    move |key| map.get(key).cloned()
}

#[test]
fn the_defaults_are_the_design_s() {
    let limits = SpendLimits::from_lookup(lookup(&[]));
    assert_eq!(limits, SpendLimits::default());
    assert!((limits.max_credits_per_job - 25.0).abs() < 1e-9);
    assert!((limits.max_credits_per_month - 100.0).abs() < 1e-9);
    assert_eq!(
        (limits.max_frames, limits.max_gpus, limits.max_vram_gb),
        (250, 2, 11)
    );
    assert_eq!(limits.allowed_tiers, [Tier::Economy]);
    assert!(!limits.allow_auto_approve);
    assert!(limits.ob_score.is_none() && limits.economy_rate.is_none());
    assert!((limits.watchdog_credits() - 37.5).abs() < 1e-9);
}

#[test]
fn set_values_are_read() {
    let limits = SpendLimits::from_lookup(lookup(&[
        ("max_credits_per_job", "40"),
        ("allowed_tiers", "economy, priority"),
        ("max_gpus", "4"),
        ("auto_approve", "true"),
        ("ob_score", "850.5"),
        ("priority_credits_per_obh", "0.004"),
    ]));
    assert!((limits.max_credits_per_job - 40.0).abs() < 1e-9);
    assert_eq!(limits.allowed_tiers, [Tier::Economy, Tier::Priority]);
    assert_eq!(limits.max_gpus, 4);
    assert!(limits.allow_auto_approve);
    assert_eq!(limits.ob_score, Some(850.5));
    assert_eq!(limits.rate(Tier::Priority), Some(0.004));
    assert_eq!(limits.rate(Tier::Economy), None);
}

#[test]
fn bad_values_are_reported_not_quietly_defaulted() {
    let cases = [
        (
            "max_credits_per_job",
            "lots",
            "max_credits_per_job must be a number",
        ),
        (
            "max_credits_per_month",
            "-5",
            "max_credits_per_month must be a number",
        ),
        (
            "max_frames_per_job",
            "2.5",
            "max_frames_per_job must be a whole number",
        ),
        (
            "allowed_tiers",
            "gold",
            "allowed_tiers must be economy, priority or both",
        ),
        ("allowed_tiers", ",", "allowed_tiers must be"),
        ("auto_approve", "yes", "auto_approve must be true or false"),
    ];
    for (key, value, says) in cases {
        let error = SpendLimits::validate(lookup(&[(key, value)])).unwrap_err();
        assert!(error.contains(says), "{key}={value}: {error}");
    }
    assert!(
        SpendLimits::validate(lookup(&[("max_gpus", "3"), ("max_frames_per_job", "")])).is_ok()
    );
}
