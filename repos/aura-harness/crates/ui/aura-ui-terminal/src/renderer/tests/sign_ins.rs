//! The model, its thinking level and the two-letter slug of the account
//! serving the model show in the status line under the input, and
//! nowhere else: the header row keeps the title and the hamburger.

use super::*;

/// The status line: the screen's last row, without its trailing blanks.
fn footer(app: &mut crate::App) -> String {
    let rows = render_rows(app, 120);
    rows[rows.len() - 1].trim_end().to_string()
}

/// Whether `line` names the account by its full label anywhere.
fn shows_a_long_label(line: &str) -> bool {
    ["Claude Max", "CLAUDE MAX", "OPENROUTER", "(zID)", "alice"]
        .iter()
        .any(|label| line.contains(label))
}

#[test]
fn test_header_row_holds_no_model_thinking_or_slug() {
    let mut app = app_with_auth(Some("alice"), &["Claude Max 20x"]);
    let rows = render_rows(&mut app, 120);
    let header = rows[0].trim();
    assert!(header.starts_with("AURA CLI"), "{header:?}");
    assert!(header.ends_with('☰'), "{header:?}");
    for gone in ["●", "○", "qwen3:4b", "auto", " ZI", " CM"] {
        assert!(!header.contains(gone), "{gone} in {header:?}");
    }
}

#[test]
fn test_status_line_shows_the_zid_slug_for_a_logged_in_user() {
    let shown = footer(&mut app_with_auth(Some("alice"), &[]));
    assert!(shown.contains("qwen3:4b · auto · ZI"), "{shown:?}");
    assert!(!shows_a_long_label(&shown), "{shown:?}");
}

#[test]
fn test_status_line_shows_a_linked_plans_slug_without_zid() {
    let shown = footer(&mut app_with_auth(None, &["Claude Max 20x"]));
    assert!(shown.contains("qwen3:4b · auto · CM"), "{shown:?}");
    assert!(!shows_a_long_label(&shown), "{shown:?}");
}

#[test]
fn test_status_line_shows_only_one_slug() {
    let shown = footer(&mut app_with_auth(
        Some("alice"),
        &["ChatGPT Pro", "Claude"],
    ));
    assert!(shown.contains("· auto · ZI"), "{shown:?}");
    assert!(!shown.contains(" CG"), "{shown:?}");
    assert!(!shown.contains(" CL"), "{shown:?}");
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
fn test_status_line_shows_the_slug_of_the_sign_in_serving_the_model() {
    let mut app = app_with_auth(Some("alice"), &["Claude Max 20x", "OpenRouter"]);

    select_model(&mut app, "openrouter/qwen", Some("openrouter"), None);
    let shown = footer(&mut app);
    assert!(shown.contains("openrouter/qwen · auto · OR"), "{shown:?}");
    assert!(!shown.contains(" CM"), "{shown:?}");
    assert!(!shows_a_long_label(&shown), "{shown:?}");

    select_model(&mut app, "claude/claude-sonnet-4-6", Some("claude"), None);
    let shown = footer(&mut app);
    assert!(shown.contains("· auto · CM"), "{shown:?}");
    assert!(!shows_a_long_label(&shown), "{shown:?}");

    select_model(&mut app, "aura-claude-haiku-4-5", Some("zid"), None);
    let shown = footer(&mut app);
    assert!(
        shown.contains("aura-claude-haiku-4-5 · auto · ZI"),
        "{shown:?}"
    );
    assert!(!shows_a_long_label(&shown), "{shown:?}");
}

#[test]
fn test_status_line_follows_gates_pick() {
    let mut app = app_with_auth(Some("alice"), &["Claude Max 20x", "OpenRouter"]);
    select_model(
        &mut app,
        "gate",
        None,
        Some("claude-sonnet-4-6 (claude plan)"),
    );
    let shown = footer(&mut app);
    assert!(shown.contains("GATE · auto · CM"), "{shown:?}");
    assert!(!shows_a_long_label(&shown), "{shown:?}");
    assert!(!shown.contains("claude-sonnet"), "{shown:?}");
}

#[test]
fn test_status_line_shows_the_first_sign_ins_slug_for_a_local_model() {
    let shown = footer(&mut app_with_auth(Some("alice"), &["Claude Max 20x"]));
    assert!(shown.contains("qwen3:4b · auto · ZI"), "{shown:?}");
    assert!(!shown.contains(" CM"), "{shown:?}");
}

#[test]
fn test_status_line_has_no_slug_before_the_model_is_known() {
    let mut app = crate::App::new();
    let shown = footer(&mut app);
    assert!(!shown.contains("LO"), "{shown:?}");
    assert!(!shown.contains(" · "), "{shown:?}");
}

/// An app on Claude Sonnet 4.6 served by a Claude Max plan, thinking
/// pinned to `high`.
pub(super) fn app_on_a_claude_plan() -> crate::App {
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
fn test_status_line_reads_model_then_thinking_then_slug() {
    let mut app = app_on_a_claude_plan();
    let shown = footer(&mut app);
    assert!(shown.contains("Sonnet 4.6 · high · CM"), "{shown:?}");
    let at = |needle: &str| shown.find(needle).unwrap_or_else(|| panic!("{needle}"));
    assert!(at("Sonnet 4.6") < at("high") && at("high") < at(" CM"));
    assert!(!shows_a_long_label(&shown), "{shown:?}");
}

#[test]
fn test_status_line_slug_is_secondary_like_the_model() {
    let mut app = app_on_a_claude_plan();
    let colors = test_theme().colors;
    let buffer = render_buffer(&mut app, 120);
    let y = buffer.area.height - 1;
    let (sep, _) = find_cell(&buffer, y, " · CM").expect("the slug on the status line");
    let (model, model_style) = find_cell(&buffer, y, "Sonnet 4.6").expect("the model");
    assert!(model < sep);
    let slug = buffer[(sep + 3, y)].style().fg;
    assert_eq!(slug, Some(colors.muted));
    assert_eq!(slug, model_style.fg, "no louder than the model");
    assert_eq!(buffer[(sep + 1, y)].style().fg, Some(colors.faint));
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
            group: "Cloud (aura-gateway)".to_string(),
            provider: Some("zid".to_string()),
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
