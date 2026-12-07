use super::notice::columns;
use super::*;

#[test]
fn plan_mode_status_says_how_to_leave() {
    let theme = Theme::default();
    let hud = crate::app::hud::Hud {
        mode: Some(PermissionMode::Plan),
        ..crate::app::hud::Hud::default()
    };
    let parts = status_parts(&hud, FooterModel::Model, &theme);
    assert_eq!(parts[0].0, "plan mode (/plan to leave)");
}

#[test]
fn non_agent_modes_are_drawn_in_the_accent_color() {
    let theme = Theme::default();
    for mode in [
        PermissionMode::Plan,
        PermissionMode::ReadOnly,
        PermissionMode::Debug,
    ] {
        let hud = crate::app::hud::Hud {
            mode: Some(mode),
            ..crate::app::hud::Hud::default()
        };
        let parts = status_parts(&hud, FooterModel::Model, &theme);
        assert_eq!(parts[0].1, theme.colors.success, "{mode:?}");
    }
}

#[test]
fn agent_mode_is_left_out_of_the_status() {
    let theme = Theme::default();
    let hud = crate::app::hud::Hud {
        mode: Some(PermissionMode::Agent),
        ..crate::app::hud::Hud::default()
    };
    assert!(status_parts(&hud, FooterModel::Model, &theme).is_empty());
}

#[test]
fn the_status_labels_estimates_and_counts_even_wholly_unpriced_calls() {
    use crate::app::hud::SessionStats;
    let theme = Theme::default();
    let cost_part = |stats: SessionStats| {
        let hud = Hud {
            stats,
            ..Hud::default()
        };
        status_parts(&hud, FooterModel::Gate, &theme)
            .into_iter()
            .map(|(text, _)| text)
            .find(|text| text.starts_with("est.") || text.ends_with("missing rate or usage"))
    };
    let stats = |priced, unpriced_calls| SessionStats {
        calls: 3,
        cost_usd: 0.25,
        priced,
        unpriced_calls,
        ..SessionStats::default()
    };
    assert_eq!(cost_part(stats(true, 0)).as_deref(), Some("est. $0.250"));
    assert_eq!(
        cost_part(stats(true, 2)).as_deref(),
        Some("est. $0.250 (2 calls missing rate or usage)")
    );
    assert_eq!(
        cost_part(stats(false, 3)).as_deref(),
        Some("3 calls missing rate or usage")
    );
}

#[test]
fn the_call_count_takes_thousands_separators() {
    use crate::app::hud::SessionStats;
    let theme = Theme::default();
    let calls_part = |calls| {
        let hud = Hud {
            stats: SessionStats {
                calls,
                ..SessionStats::default()
            },
            ..Hud::default()
        };
        status_parts(&hud, FooterModel::Model, &theme)
            .into_iter()
            .map(|(text, _)| text)
            .find(|text| text.contains("call"))
    };
    let cases = [
        (0, None),
        (1, Some("1 call")),
        (999, Some("999 calls")),
        (1_000, Some("1,000 calls")),
        (1_234_567, Some("1,234,567 calls")),
    ];
    for (calls, want) in cases {
        assert_eq!(calls_part(calls).as_deref(), want, "{calls}");
    }
}

#[test]
fn columns_slice_by_width_and_pad_cut_wide_characters() {
    assert_eq!(columns("hello world", 6, 5), "world");
    assert_eq!(columns("hello world", 0, 5), "hello");
    assert_eq!(columns("a漢字b", 2, 3), " 字");
    assert_eq!(columns("a漢字b", 0, 2), "a ");
}

#[test]
fn truncate_marks_the_cut() {
    assert_eq!(truncate("hello", 5), "hello");
    assert_eq!(truncate("hello world", 6), "hello…");
}
