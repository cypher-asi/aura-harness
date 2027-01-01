//! Profile › Plans: each linked plan's details with the token masked,
//! plans that lack a detail, linking another plan, and the model
//! defaults living in Settings › Models.

use super::super::shell::{PageRow, RowAction, RowKind, ShellApp, Step};
use super::super::tests_support::{app_with_agents, screen};
use super::super::App;
use crate::events::{LinkedPlanStatus, LinkedPlanView, UiCommand, UiEvent};

/// 2025-06-15 15:06:40 UTC
const LINKED_AT: i64 = 1_750_000_000_000;

fn claude(email: &str, tail: &str) -> LinkedPlanView {
    LinkedPlanView {
        id: format!("link-{email}"),
        provider_id: "claude".into(),
        provider: "Claude".into(),
        email: Some(email.into()),
        tier: Some("Max 20x".into()),
        token_tail: Some(tail.into()),
        linked_at_ms: LINKED_AT,
        status: LinkedPlanStatus::Active,
    }
}

/// The session's model list with `linked` as the plans, a pinned model
/// routed through Gate, and the thinking level pinned to `high`.
fn session(linked: Vec<LinkedPlanView>) -> UiCommand {
    UiCommand::SetModels {
        options: Vec::new(),
        current: "claude/opus".into(),
        route: Some("claude-opus (claude plan)".into()),
        user: None,
        account: None,
        linked,
        plans: vec!["Claude Max 20x".into()],
        thinking: Some("high".into()),
    }
}

fn plans_page(app: &App) -> Vec<PageRow> {
    app.profile_rows(1)
}

/// The value of the first row labelled `label` after the heading
/// `heading` (as given, before capitals).
fn value_under(rows: &[PageRow], heading: &str, label: &str) -> String {
    rows.iter()
        .skip_while(|r| !(r.kind == RowKind::Heading && r.label == heading))
        .skip(1)
        .find(|r| r.label == label)
        .map_or_else(
            || panic!("no {label} under {heading}: {rows:#?}"),
            |r| r.value.clone(),
        )
}

#[test]
fn usage_is_scoped_to_the_selected_link_and_refresh_does_not_drop_readings() {
    use crate::events::{PlanUsageView, UsageWindowView};
    let (mut app, mut rx) = app_with_agents();
    let a = claude("first@example.com", "demo");
    let b = claude("second@example.com", "test");
    app.process_command(session(vec![a.clone(), b.clone()]));
    let now = super::super::subscription::now();
    let window = |name: &str, percent, applies, resets_at| UsageWindowView {
        window: name.into(),
        percent,
        applies,
        resets_at,
    };
    app.process_command(UiCommand::SetPlanUsage(vec![
        PlanUsageView {
            link_id: a.id,
            selected: false,
            seen_at: 1,
            windows: vec![window("7d", 80, true, None)],
        },
        PlanUsageView {
            link_id: b.id.clone(),
            selected: true,
            seen_at: 2,
            windows: vec![
                window("7d", 90, true, Some(now + 120)),
                window("5h", 32, true, Some(now + 3600)),
                window("1h_opus", 93, false, None),
                window("30m", 99, true, Some(1)),
            ],
        },
    ]));
    assert_eq!(app.plan_percent(), Some(32));
    assert!(!plans_page(&app).iter().any(|r| r.value.contains("99%")));
    for _ in 0..2 {
        app.run_row_action(RowAction::RefreshPlan(1), Step::Next);
    }
    assert!(matches!(rx.try_recv(), Ok(UiEvent::RefreshPlanUsage(id)) if id==b.id));
    assert!(rx.try_recv().is_err());
    app.process_command(UiCommand::PlanUsageChecked {
        link_id: b.id,
        ok: false,
    });
    assert_eq!(app.plan_percent(), Some(32));
    assert!(plans_page(&app)
        .iter()
        .any(|r| r.value.contains("Check failed")));
    app.process_command(session(vec![]));
    assert_eq!(app.plan_percent(), None);
}

#[test]
fn grok_usage_ring_tracks_the_selected_account_and_refreshes_it() {
    use crate::events::{PlanUsageView, UsageWindowView};
    let (mut app, mut rx) = app_with_agents();
    let grok = LinkedPlanView {
        provider_id: "grok".into(),
        provider: "Grok".into(),
        tier: Some("SuperGrok".into()),
        ..claude("grok@example.com", "demo")
    };
    app.process_command(session(vec![
        claude("other@example.com", "test"),
        grok.clone(),
    ]));
    app.process_command(UiCommand::SetPlanUsage(vec![PlanUsageView {
        link_id: grok.id.clone(),
        selected: true,
        seen_at: 1,
        windows: vec![UsageWindowView {
            window: "7d".into(),
            percent: 65,
            applies: true,
            resets_at: None,
        }],
    }]));
    assert_eq!(app.plan_percent(), Some(65));
    app.run_row_action(RowAction::RefreshPlan(1), Step::Next);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::RefreshPlanUsage(id)) if id == grok.id));
}

#[test]
fn a_linked_plan_shows_its_details_with_the_token_masked() {
    let (mut app, _rx) = app_with_agents();
    app.process_command(session(vec![claude("ada@x.com", "abcd")]));
    let rows = plans_page(&app);
    let shown = |label| value_under(&rows, "Claude Max 20x", label);
    assert_eq!(rows[0].label, "Claude Max 20x");
    assert_eq!(shown("Email"), "ada@x.com");
    assert_eq!(shown("Token"), "••••abcd");
    assert_eq!(shown("Linked"), "2025-06-15 15:06 UTC");
    assert_eq!(shown("Status"), "active");

    app.switch_shell_app(ShellApp::Profile);
    app.pick_shell_area(1);
    let drawn = screen(&mut app);
    for text in ["CLAUDE MAX 20X", "ada@x.com", "••••abcd", "2025-06-15"] {
        assert!(drawn.contains(text), "{text} missing:\n{drawn}");
    }
}

#[test]
fn the_token_never_shows_more_than_its_last_four_characters() {
    let (mut app, _rx) = app_with_agents();
    // Even a session that sent more than the tail shows only four.
    app.process_command(session(vec![claude("ada@x.com", "secret-wxyz")]));
    let token = value_under(&plans_page(&app), "Claude Max 20x", "Token");
    assert_eq!(token, "••••wxyz");
    assert!(!token.contains("secret"));
}

#[test]
fn a_plan_linked_before_its_details_were_kept_shows_unknown() {
    let (mut app, _rx) = app_with_agents();
    let old = LinkedPlanView {
        email: None,
        tier: None,
        token_tail: None,
        status: LinkedPlanStatus::NeedsSignIn {
            reason: "revoked".into(),
        },
        ..claude("", "")
    };
    app.process_command(session(vec![old]));
    let rows = plans_page(&app);
    for label in ["Email", "Token"] {
        assert_eq!(value_under(&rows, "Claude", label), "unknown", "{label}");
    }
    let status = rows.iter().find(|r| r.label == "Status").unwrap();
    assert_eq!(status.value, "sign in again: revoked");
    assert_eq!(
        status.action(),
        Some(RowAction::LinkPlan("claude")),
        "the status row starts the new sign-in"
    );
}

#[test]
fn removal_confirms_only_the_selected_link_and_cancels_on_account_changes() {
    let (mut app, mut rx) = app_with_agents();
    let a = claude("alex@example.com", "1234");
    let b = claude("studio@example.com", "5678");
    app.process_command(session(vec![a.clone(), b.clone()]));
    app.switch_shell_app(ShellApp::Profile);
    app.pick_shell_area(1);
    let actions = |app: &App| {
        app.shell_page_rows()
            .iter()
            .filter_map(PageRow::action)
            .collect::<Vec<_>>()
    };
    assert!(actions(&app).contains(&RowAction::RemovePlan(1)));
    app.run_row_action(RowAction::RemovePlan(1), Step::Next);
    assert!(actions(&app).contains(&RowAction::ConfirmRemovePlan(1)));
    app.run_row_action(RowAction::RemovePlan(1), Step::Next);
    assert!(!actions(&app).contains(&RowAction::ConfirmRemovePlan(1)));
    app.run_row_action(RowAction::RemovePlan(1), Step::Next);
    app.process_command(session(vec![b.clone(), a]));
    app.run_row_action(RowAction::ConfirmRemovePlan(1), Step::Next);
    assert!(rx.try_recv().is_err());
    app.run_row_action(RowAction::RemovePlan(0), Step::Next);
    app.run_row_action(RowAction::ConfirmRemovePlan(0), Step::Next);
    assert!(
        matches!(rx.try_recv(), Ok(UiEvent::Unlink(target)) if target == format!("claude {}", b.id))
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn grok_stays_in_plans_and_clears_the_code_on_navigation() {
    let (mut app, mut rx) = app_with_agents();
    app.handle_paste("draft before linking");
    app.switch_shell_app(ShellApp::Profile);
    app.pick_shell_area(1);
    app.run_row_action(RowAction::LinkPlan("grok"), Step::Next);
    assert!(app.on_plans_page());
    assert!(
        matches!(rx.try_recv(), Ok(UiEvent::LinkSubscription { provider, paste:false }) if provider=="grok")
    );
    app.process_command(UiCommand::PromptLinkCode {
        provider: "Grok".into(),
    });
    app.handle_paste("one-time-code");
    assert!(!screen(&mut app).contains("one-time-code"));
    app.pick_shell_area(0);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::LinkCode(code)) if code.is_empty()));
    app.pick_shell_area(1);
    assert!(!app.pending.grok.active());
    assert_eq!(app.input(), "draft before linking");
}

#[test]
fn a_second_plan_is_linked_from_profile_and_shows_at_once() {
    let (mut app, mut rx) = app_with_agents();
    app.process_command(session(vec![claude("ada@x.com", "abcd")]));
    app.switch_shell_app(ShellApp::Profile);
    let rows = plans_page(&app);
    assert_eq!(
        value_under(&rows, "Link a plan", "Claude"),
        "add another account"
    );
    assert_eq!(value_under(&rows, "Link a plan", "ChatGPT"), "sign in");
    let action = rows
        .iter()
        .find(|r| r.label == "Claude" && r.action().is_some())
        .and_then(PageRow::action)
        .expect("a link row for Claude");

    app.run_row_action(action, Step::Next);
    assert_eq!(app.shell_app(), ShellApp::Home, "linking runs in the chat");
    let Ok(UiEvent::LinkSubscription { provider, paste }) = rx.try_recv() else {
        panic!("no link asked for");
    };
    assert_eq!((provider.as_str(), paste), ("claude", false));

    // The session sends the plans again once the link is made.
    app.process_command(session(vec![
        claude("ada@x.com", "abcd"),
        claude("bo@x.com", "wxyz"),
    ]));
    let rows = plans_page(&app);
    assert_eq!(
        value_under(&rows, "Claude Max 20x · bo@x.com", "Token"),
        "••••wxyz"
    );
    assert_eq!(
        value_under(&rows, "Claude Max 20x · ada@x.com", "Token"),
        "••••abcd",
        "two plans of one name are told apart by their email"
    );
}

#[test]
fn settings_account_lists_the_same_plans_and_link_rows() {
    let (mut app, _rx) = app_with_agents();
    app.process_command(session(vec![claude("ada@x.com", "abcd")]));
    let account = app.settings_rows(4);
    assert_eq!(value_under(&account, "Claude Max 20x", "Token"), "••••abcd");
    assert_eq!(
        value_under(&account, "Link a plan", "OpenRouter"),
        "add a key"
    );
}

#[test]
fn with_no_plans_profile_says_so_and_offers_every_link() {
    let (app, _rx) = app_with_agents();
    let rows = plans_page(&app);
    assert_eq!(value_under(&rows, "Linked plans", "None"), "link one below");
    let links: Vec<_> = rows.iter().filter_map(PageRow::action).collect();
    for id in ["claude", "chatgpt", "grok", "openrouter"] {
        assert!(links.contains(&RowAction::LinkPlan(id)), "{id}");
    }
}

#[test]
fn the_model_defaults_moved_to_settings_models_unchanged() {
    let (mut app, _rx) = app_with_agents();
    app.process_command(session(vec![claude("ada@x.com", "abcd")]));
    let profile = plans_page(&app);
    for label in ["Model", "Thinking", "Route"] {
        assert!(
            !profile.iter().any(|r| r.label == label),
            "{label} left Profile"
        );
    }
    let models = app.settings_rows(1);
    assert_eq!(value_under(&models, "Model", "Model"), "claude/opus");
    assert_eq!(
        value_under(&models, "Model", "Route"),
        "claude-opus (claude plan)"
    );
    assert_eq!(value_under(&models, "Model", "Thinking"), "high");

    app.switch_shell_app(ShellApp::Profile);
    app.run_row_action(RowAction::OpenModelSettings, Step::Next);
    assert_eq!(app.shell_app(), ShellApp::Settings);
    assert_eq!(app.shell_screen().map(|s| s.area), Some(1));
}
