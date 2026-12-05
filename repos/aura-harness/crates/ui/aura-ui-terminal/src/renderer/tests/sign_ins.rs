use super::*;

/// The header row, without the blanks after the hamburger.
fn header(app: &mut crate::App) -> String {
    render_rows(app, 120)[0].trim_end().to_string()
}

/// Whether `header` names the account by its full label anywhere.
fn shows_a_long_label(header: &str) -> bool {
    let lower = header.to_lowercase();
    ["claude max", "openrouter", "(zos)", "alice", "local"]
        .iter()
        .any(|label| lower.contains(label))
}

#[test]
fn test_header_shows_the_zos_slug_for_a_logged_in_user() {
    let rows = render_with_user(Some("alice"), 120);
    let header = rows[0].trim_end();
    assert!(header.ends_with("● qwen3:4b · auto · ZO ☰"), "{header:?}");
    assert!(!shows_a_long_label(header), "{header:?}");
}

#[test]
fn test_header_shows_a_linked_plans_slug_without_zos() {
    let shown = header(&mut app_with_auth(None, &["Claude Max 20x"]));
    assert!(shown.ends_with("● qwen3:4b · auto · CM ☰"), "{shown:?}");
    assert!(!shows_a_long_label(&shown), "{shown:?}");
}

#[test]
fn test_header_shows_only_one_slug() {
    let shown = header(&mut app_with_auth(
        Some("alice"),
        &["ChatGPT Pro", "Claude"],
    ));
    assert!(shown.ends_with("· auto · ZO ☰"), "{shown:?}");
    assert!(!shown.contains(" CG "), "{shown:?}");
    assert!(!shown.contains(" CL "), "{shown:?}");
}

fn select_model(app: &mut crate::App, id: &str, provider: Option<&str>, route: Option<&str>) {
    use crate::events::{ModelOptionView, UiCommand};

    app.process_command(UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: id.to_string(),
            label: id.to_string(),
            local: false,
            installed: true,
            group: "Cloud".to_string(),
            provider: provider.map(str::to_string),
            available: true,
            context_window: None,
        }],
        current: id.to_string(),
        route: route.map(str::to_string),
        user: app.user().map(str::to_string),
        account: None,
        linked: Vec::new(),
        plans: app.plans().to_vec(),
        thinking: None,
    });
}

#[test]
fn test_header_shows_the_slug_of_the_sign_in_serving_the_model() {
    let mut app = app_with_auth(Some("alice"), &["Claude Max 20x", "OpenRouter"]);

    select_model(&mut app, "openrouter/qwen", Some("openrouter"), None);
    let shown = header(&mut app);
    assert!(
        shown.ends_with("● openrouter/qwen · auto · OR ☰"),
        "{shown:?}"
    );
    assert!(!shown.contains("OPENROUTER"), "{shown:?}");
    assert!(!shown.contains(" CM "), "{shown:?}");
    assert!(!shown.contains("alice"), "{shown:?}");

    select_model(&mut app, "claude/claude-sonnet-4-6", Some("claude"), None);
    let shown = header(&mut app);
    assert!(shown.ends_with("· auto · CM ☰"), "{shown:?}");
    assert!(!shows_a_long_label(&shown), "{shown:?}");

    select_model(&mut app, "aura-claude-haiku-4-5", Some("zos"), None);
    let shown = header(&mut app);
    assert!(
        shown.ends_with("● aura-claude-haiku-4-5 · auto · ZO ☰"),
        "{shown:?}"
    );
    assert!(!shows_a_long_label(&shown), "{shown:?}");
}

#[test]
fn test_header_follows_gates_pick() {
    let mut app = app_with_auth(Some("alice"), &["Claude Max 20x", "OpenRouter"]);
    select_model(
        &mut app,
        "gate",
        None,
        Some("claude-sonnet-4-6 (claude plan)"),
    );
    let shown = header(&mut app);
    assert!(shown.ends_with("● GATE · auto · CM ☰"), "{shown:?}");
    assert!(!shows_a_long_label(&shown), "{shown:?}");
    assert!(!shown.contains("claude-sonnet"), "{shown:?}");
}

#[test]
fn test_header_shows_the_first_sign_ins_slug_for_a_local_model() {
    let shown = header(&mut app_with_auth(Some("alice"), &["Claude Max 20x"]));
    assert!(shown.ends_with("● qwen3:4b · auto · ZO ☰"), "{shown:?}");
    assert!(!shown.contains(" CM "), "{shown:?}");
}

#[test]
fn test_header_shows_the_database_offline_before_the_model() {
    use crate::events::UiCommand;

    let mut app = app_with_auth(Some("alice"), &[]);
    let line = "Database offline, 3 changes waiting to sync";
    app.process_command(UiCommand::SetDbSync(Some(line.to_string())));
    let shown = header(&mut app);
    assert!(
        shown.ends_with(&format!("{line} · ● qwen3:4b · auto · ZO ☰")),
        "{shown:?}"
    );
    app.process_command(UiCommand::SetDbSync(None));
    let shown = header(&mut app);
    assert!(!shown.contains("Database"), "{shown:?}");
}

/// An app on Claude Sonnet 4.6 served by a Claude Max plan, thinking
/// pinned to `high`.
fn app_on_a_claude_plan() -> crate::App {
    use crate::events::{ModelOptionView, UiCommand};

    let mut app = app_with_auth(Some("alice"), &["Claude Max 20x"]);
    app.process_command(UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: "claude/claude-sonnet-4-6".to_string(),
            label: "Claude Sonnet 4.6".to_string(),
            local: false,
            installed: true,
            group: "Claude plan".to_string(),
            provider: Some("claude".to_string()),
            available: true,
            context_window: None,
        }],
        current: "claude/claude-sonnet-4-6".to_string(),
        route: None,
        user: Some("alice".to_string()),
        account: None,
        linked: Vec::new(),
        plans: vec!["Claude Max 20x".to_string()],
        thinking: Some("high".to_string()),
    });
    app
}

#[test]
fn test_header_reads_model_then_thinking_then_slug() {
    let mut app = app_on_a_claude_plan();
    let shown = header(&mut app);
    assert!(shown.ends_with("● Sonnet 4.6 · high · CM ☰"), "{shown:?}");
    let at = |needle: &str| shown.find(needle).unwrap_or_else(|| panic!("{needle}"));
    assert!(at("Sonnet 4.6") < at("high") && at("high") < at(" CM "));
    assert!(!shows_a_long_label(&shown), "{shown:?}");
}

#[test]
fn test_header_slug_is_secondary_like_the_model() {
    let app = app_on_a_claude_plan();
    let theme = test_theme();
    let spans = crate::header_status_spans(&app, &theme);
    let color_of = |text: &str| {
        spans
            .iter()
            .find(|span| span.content == text)
            .and_then(|span| span.style.fg)
            .unwrap_or_else(|| panic!("no {text:?} in {spans:?}"))
    };
    assert_eq!(color_of("CM"), theme.colors.muted);
    assert_eq!(
        color_of("CM"),
        color_of("Sonnet 4.6"),
        "no louder than the model"
    );
    assert_eq!(color_of(" · "), theme.colors.faint);
    let texts: Vec<&str> = spans.iter().map(|span| span.content.as_ref()).collect();
    assert_eq!(texts, ["● ", "Sonnet 4.6", " · ", "high", " · ", "CM"]);
}

#[test]
fn test_input_shows_gate_instead_of_its_pick() {
    use crate::events::{ModelOptionView, UiCommand};

    let mut app = app_with_model(None);
    app.process_command(UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: "gate".to_string(),
            label: "Gate".to_string(),
            local: false,
            installed: true,
            group: "Gate".to_string(),
            provider: None,
            available: true,
            context_window: None,
        }],
        current: "gate".to_string(),
        route: Some("claude-sonnet-4-6 (claude plan)".to_string()),
        user: None,
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });
    let rows = render_rows(&mut app, 120);
    let status = &rows[rows.len() - 1];
    assert!(status.contains("GATE"), "{status:?}");
    assert!(status.contains("● Ready"), "{status:?}");
    assert!(!status.contains("claude-sonnet-4-6"), "{status:?}");
}

#[test]
fn test_status_line_under_gate_counts_models_instead_of_context() {
    use crate::events::{CallStats, ModelOptionView, UiCommand};

    let mut app = app_with_model(None);
    app.process_command(UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: "gate".to_string(),
            label: "Gate".to_string(),
            local: false,
            installed: true,
            group: "Gate".to_string(),
            provider: None,
            available: true,
            context_window: None,
        }],
        current: "gate".to_string(),
        route: None,
        user: None,
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });
    for model in ["aura-claude-haiku-4-5", "aura-claude-sonnet-4-6"] {
        app.process_command(UiCommand::CallStats(CallStats {
            model: model.to_string(),
            input_tokens: 40_000,
            cost_usd: Some(0.1),
            context_limit: Some(200_000),
            ..CallStats::default()
        }));
    }
    let rows = render_rows(&mut app, 180);
    let status = &rows[rows.len() - 1];
    assert!(!status.contains("context"), "{status:?}");
    assert!(status.contains("$0.200 · 2 models · 2 calls"), "{status:?}");
}

#[test]
fn test_on_one_model_the_ring_measures_context_against_its_window() {
    use crate::events::{CallStats, ModelOptionView, UiCommand};

    let mut app = app_with_model(None);
    app.process_command(UiCommand::CallStats(CallStats {
        model: "aura-claude-sonnet-4-6".to_string(),
        input_tokens: 40_000,
        context_limit: Some(1_000_000),
        ..CallStats::default()
    }));
    app.process_command(UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: "aura-claude-haiku-4-5".to_string(),
            label: "Claude Haiku 4.5".to_string(),
            local: false,
            installed: true,
            group: "Cloud (aura-router)".to_string(),
            provider: Some("zos".to_string()),
            available: true,
            context_window: Some(200_000),
        }],
        current: "aura-claude-haiku-4-5".to_string(),
        route: None,
        user: None,
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });
    let rows = render_rows(&mut app, 160);
    let input = &rows[rows.len() - INPUT_FROM_BOTTOM];
    assert!(!input.contains('◔'), "{input:?}");
    let ring = app.context_ring_area().expect("the ring");
    let chars: Vec<char> = rows[usize::from(ring.y)].chars().collect();
    assert_eq!(
        columns(&chars, usize::from(ring.x), usize::from(ring.right())),
        "◔ 20%"
    );
    let status = &rows[rows.len() - 1];
    assert!(
        status.contains("Haiku 4.5 · auto") && !status.contains("Claude"),
        "{status:?}"
    );
    assert!(!status.contains("model"), "{status:?}");
}
