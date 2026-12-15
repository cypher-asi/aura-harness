use super::*;
use reqwest::header::{HeaderName, HeaderValue};

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.insert(
            HeaderName::from_bytes(name.as_bytes()).unwrap(),
            HeaderValue::from_str(value).unwrap(),
        );
    }
    map
}

fn window(plan: Plan, window: &str, used: f64, resets_at: Option<u64>) -> PlanUsage {
    PlanUsage {
        plan,
        account: None,
        window: window.to_string(),
        used,
        resets_at,
    }
}

#[test]
fn claude_unified_windows_are_read() {
    let map = headers(&[
        ("anthropic-ratelimit-unified-status", "allowed"),
        ("anthropic-ratelimit-unified-reset", "1764554400"),
        ("anthropic-ratelimit-unified-7d-utilization", "0.53"),
        ("anthropic-ratelimit-unified-5h-utilization", "0.018"),
        ("anthropic-ratelimit-unified-5h-reset", "1764554400"),
        ("anthropic-ratelimit-unified-5h-status", "allowed"),
        ("anthropic-ratelimit-unified-7d_opus-utilization", "0.2"),
        ("anthropic-ratelimit-tokens-remaining", "40000"),
        ("x-request-id", "req_1"),
    ]);
    assert_eq!(
        from_headers(&map, 0),
        [
            window(Plan::Claude, "5h", 0.018, Some(1_764_554_400)),
            window(Plan::Claude, "7d", 0.53, None),
            window(Plan::Claude, "7d_opus", 0.2, None),
        ]
    );
}

#[test]
fn chatgpt_codex_windows_are_read() {
    let map = headers(&[
        ("x-codex-primary-used-percent", "12.5"),
        ("x-codex-primary-window-minutes", "300"),
        ("x-codex-primary-reset-at", "1704069000"),
        ("x-codex-secondary-used-percent", "80"),
        ("x-codex-secondary-window-minutes", "10080"),
        ("x-codex-secondary-reset-after-seconds", "600"),
    ]);
    assert_eq!(
        from_headers(&map, 1_000),
        [
            window(Plan::Chatgpt, "5h", 0.125, Some(1_704_069_000)),
            window(Plan::Chatgpt, "7d", 0.8, Some(1_600)),
        ]
    );
    let no_window = headers(&[("x-codex-primary-used-percent", "3")]);
    assert_eq!(
        from_headers(&no_window, 0),
        [window(Plan::Chatgpt, "primary", 0.03, None)]
    );
    assert_eq!(window_name(90), "90m");
    assert_eq!(window_name(1440), "1d");
}

#[test]
fn missing_headers_give_no_reading() {
    assert!(from_headers(&HeaderMap::new(), 0).is_empty());
    let api_key_only = headers(&[
        ("anthropic-ratelimit-tokens-limit", "80000"),
        ("anthropic-ratelimit-requests-remaining", "49"),
        ("x-ratelimit-remaining-tokens", "1000"),
        ("retry-after", "3"),
    ]);
    assert!(from_headers(&api_key_only, 0).is_empty());
    let reset_without_usage = headers(&[
        ("anthropic-ratelimit-unified-5h-reset", "1764554400"),
        ("x-codex-primary-window-minutes", "300"),
    ]);
    assert!(from_headers(&reset_without_usage, 0).is_empty());
    let all_zero = headers(&[("x-codex-primary-used-percent", "0")]);
    assert!(from_headers(&all_zero, 0).is_empty());
}

#[test]
fn a_refused_claude_call_names_the_window_that_ran_out() {
    let claimed = headers(&[
        ("anthropic-ratelimit-unified-status", "rejected"),
        ("anthropic-ratelimit-unified-reset", "1764554400"),
        (
            "anthropic-ratelimit-unified-representative-claim",
            "seven_day",
        ),
        ("anthropic-ratelimit-unified-7d-utilization", "1.02"),
        ("anthropic-ratelimit-unified-7d-reset", "1764900000"),
    ]);
    let limit = claude_limit(&claimed).unwrap();
    assert!(limit.rejected);
    assert_eq!(limit.window.as_deref(), Some("7d"));
    assert_eq!(
        limit.resets_at,
        Some(1_764_900_000),
        "the window's own reset"
    );

    let by_status = headers(&[
        ("anthropic-ratelimit-unified-5h-utilization", "0.4"),
        ("anthropic-ratelimit-unified-7d_opus-utilization", "1.0"),
        ("anthropic-ratelimit-unified-7d_opus-status", "rejected"),
        ("anthropic-ratelimit-unified-reset", "1764554400"),
    ]);
    let limit = claude_limit(&by_status).unwrap();
    assert!(limit.rejected, "a refused window refuses the call");
    assert_eq!(limit.window.as_deref(), Some("7d_opus"));
    assert_eq!(limit.resets_at, Some(1_764_554_400), "the overall reset");

    let by_use = headers(&[
        ("anthropic-ratelimit-unified-5h-utilization", "1.1"),
        ("anthropic-ratelimit-unified-7d-utilization", "0.9"),
    ]);
    let limit = claude_limit(&by_use).unwrap();
    assert!(!limit.rejected, "nothing said the plan refused it");
    assert_eq!(limit.window.as_deref(), Some("5h"));

    assert_eq!(claim_window("seven_day_sonnet"), "7d_sonnet");
    assert_eq!(claim_window("five_hour"), "5h");
    assert!(claude_limit(&headers(&[("retry-after", "30")])).is_none());
}

#[test]
fn malformed_values_give_no_reading_for_that_window() {
    let map = headers(&[
        ("anthropic-ratelimit-unified-5h-utilization", "lots"),
        ("anthropic-ratelimit-unified-7d-utilization", "-0.1"),
        ("anthropic-ratelimit-unified-1d-utilization", "NaN"),
        ("anthropic-ratelimit-unified--utilization", "0.5"),
        ("anthropic-ratelimit-unified-a-b-utilization", "0.5"),
        ("anthropic-ratelimit-unified-7d_sonnet-utilization", "0.4"),
        ("anthropic-ratelimit-unified-7d_sonnet-reset", "soon"),
        ("x-codex-primary-used-percent", "12%"),
        ("x-codex-secondary-used-percent", "inf"),
    ]);
    assert_eq!(
        from_headers(&map, 0),
        [window(Plan::Claude, "7d_sonnet", 0.4, None)],
        "a bad reset drops only the reset"
    );
}

/// A 429's headers on the weekly claim, refused, plus `extra`.
fn weekly_refusal(extra: &[(&str, &str)]) -> HeaderMap {
    let mut pairs = vec![
        ("anthropic-ratelimit-unified-status", "rejected"),
        (
            "anthropic-ratelimit-unified-representative-claim",
            "seven_day",
        ),
        ("anthropic-ratelimit-unified-7d-reset", "1764900000"),
    ];
    pairs.extend_from_slice(extra);
    headers(&pairs)
}

#[test]
fn allowed_overage_means_extra_usage_serves_the_account() {
    for status in ["allowed", "allowed_warning"] {
        let limit = claude_limit(&weekly_refusal(&[(
            "anthropic-ratelimit-unified-overage-status",
            status,
        )]))
        .unwrap();
        assert!(limit.rejected, "{status}");
        assert_eq!(limit.overage, Overage::Allowed, "{status}");
        assert!(limit.on_extra_usage(), "{status}");
        assert_eq!(limit.extra_usage_refusal(), None, "{status}");
    }
}

#[test]
fn rejected_overage_says_why_from_the_disabled_reason() {
    let cases = [
        (Some("out_of_credits"), ExtraUsageRefusal::OutOfCredits),
        (Some("org_level_disabled"), ExtraUsageRefusal::Off),
        (None, ExtraUsageRefusal::Refused),
    ];
    for (reason, refusal) in cases {
        let mut extra = vec![("anthropic-ratelimit-unified-overage-status", "rejected")];
        if let Some(reason) = reason {
            extra.push((
                "anthropic-ratelimit-unified-overage-disabled-reason",
                reason,
            ));
        }
        let limit = claude_limit(&weekly_refusal(&extra)).unwrap();
        assert!(!limit.on_extra_usage(), "{reason:?}");
        assert_eq!(limit.extra_usage_refusal(), Some(refusal), "{reason:?}");
        assert_eq!(limit.back_at(), Some(1_764_900_000), "{reason:?}");
    }
}

#[test]
fn the_account_is_back_at_the_earlier_of_the_two_resets() {
    let sooner = claude_limit(&weekly_refusal(&[
        ("anthropic-ratelimit-unified-overage-status", "rejected"),
        ("anthropic-ratelimit-unified-overage-reset", "1764600000"),
    ]))
    .unwrap();
    assert_eq!(sooner.back_at(), Some(1_764_600_000));
    let later = claude_limit(&weekly_refusal(&[
        ("anthropic-ratelimit-unified-overage-status", "rejected"),
        ("anthropic-ratelimit-unified-overage-reset", "1765000000"),
    ]))
    .unwrap();
    assert_eq!(later.back_at(), Some(1_764_900_000));
}

#[test]
fn the_weekly_claim_without_overage_headers_reads_as_before() {
    let limit = claude_limit(&weekly_refusal(&[])).unwrap();
    assert_eq!(
        limit,
        ClaudeLimit {
            rejected: true,
            window: Some("7d".to_string()),
            resets_at: Some(1_764_900_000),
            overage: Overage::Unknown,
        }
    );
    assert!(!limit.on_extra_usage());
    assert_eq!(limit.back_at(), Some(1_764_900_000));
    let unknown = claude_limit(&weekly_refusal(&[(
        "anthropic-ratelimit-unified-overage-status",
        "paused",
    )]))
    .unwrap();
    assert_eq!(unknown.overage, Overage::Unknown);
}

#[test]
fn unified_headers_lists_only_the_unified_ones_in_order() {
    let map = headers(&[
        ("anthropic-ratelimit-unified-status", "rejected"),
        ("anthropic-ratelimit-unified-overage-status", "allowed"),
        ("anthropic-ratelimit-tokens-remaining", "40000"),
        ("retry-after", "12"),
        ("authorization", "Bearer secret"),
    ]);
    assert_eq!(
        unified_headers(&map),
        "anthropic-ratelimit-unified-overage-status=allowed, \
         anthropic-ratelimit-unified-status=rejected"
    );
    assert_eq!(unified_headers(&headers(&[("retry-after", "1")])), "");
}

#[test]
fn unified_headers_caps_count_and_value_length() {
    let names: Vec<String> = (0..40)
        .map(|i| format!("anthropic-ratelimit-unified-w{i:02}-status"))
        .collect();
    let long = "x".repeat(200);
    let pairs: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), long.as_str())).collect();
    let logged = unified_headers(&headers(&pairs));
    let entries: Vec<&str> = logged.split(", ").collect();
    assert_eq!(entries.len(), MAX_LOGGED_HEADERS);
    let first_value = entries[0].split_once('=').unwrap().1;
    assert_eq!(first_value.len(), MAX_LOGGED_VALUE_CHARS);
}
