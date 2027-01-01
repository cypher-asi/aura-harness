//! The app shell in the window: the dock and the shortcuts reach
//! Profile, Dev and Settings, whose screens show no chat.

use super::super::keys::Press;
use super::stage;
use aura_ui_terminal::ShellApp;
use winit::keyboard::{ModifiersState, NamedKey};

#[test]
fn alt_shift_s_opens_settings_without_the_chat() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.frame(stage.now);
    assert!(stage.shell.text().contains("No messages yet"));
    stage.shell.modifiers = ModifiersState::ALT | ModifiersState::SHIFT;
    stage
        .shell
        .key_pressed(&Press::chord("s", "S", "S"), stage.now);
    stage.shell.modifiers = ModifiersState::empty();
    assert_eq!(stage.shell.tabs.front().tui.shell_app(), ShellApp::Settings);
    stage.shell.frame(stage.now);
    let text = stage.shell.text();
    assert!(
        text.contains("Appearance") && text.contains("Keyboard"),
        "{text}"
    );
    assert!(
        !text.contains("No messages yet"),
        "no chat under Settings:\n{text}"
    );
    // Esc goes back to Home and its chat.
    stage
        .shell
        .key_pressed(&Press::of(NamedKey::Escape), stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(stage.shell.tabs.front().tui.shell_app(), ShellApp::Home);
    assert!(stage.shell.text().contains("No messages yet"));
}

#[test]
fn the_dock_sits_in_the_footer_lane_under_the_agents_panel() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.frame(stage.now);
    let tui = &stage.shell.tabs.front().tui;
    let cells = tui.dock_chrome();
    assert_eq!(cells.len(), ShellApp::COUNT);
    // Dev's icon is the one just left of Settings'.
    let (dev, settings) = (
        cells[ShellApp::Dev.index()],
        cells[ShellApp::Settings.index()],
    );
    assert_eq!((dev.app, settings.app), (ShellApp::Dev, ShellApp::Settings));
    assert!(dev.area.right() < settings.area.x);
    let agents = tui
        .pane_chrome()
        .iter()
        .find(|pane| pane.pane == aura_ui_terminal::Pane::Agents)
        .map(|pane| pane.area)
        .expect("the agents panel");
    // The agents panel runs down to the footer row, the last above the
    // window's bottom edge, and the dock's icons are on it.
    assert_eq!(agents.bottom(), stage.shell.rows - 1);
    assert!(cells.iter().all(|cell| cell.area.y == agents.bottom()));
    let text = stage.shell.text();
    let lane: String = text
        .lines()
        .nth(usize::from(agents.bottom()))
        .expect("the footer row")
        .chars()
        .skip(usize::from(agents.x))
        .take(usize::from(agents.width))
        .collect();
    for app in ShellApp::ALL {
        assert!(!lane.contains(app.label()), "{lane:?}");
    }
    assert!(!lane.contains(['┌', '└', '│', '─']), "{lane:?}");
}

/// A landed change, `landed_ms` after the epoch, as the release feed
/// keeps it.
fn landed(
    commit: &str,
    landed_ms: u64,
    kind: aura_core_types::release_feed::ReleaseKind,
) -> aura_core_types::release_feed::ReleaseRecord {
    aura_core_types::release_feed::ReleaseRecord {
        merge_commit: commit.into(),
        landed_ms,
        repo: "aura".into(),
        target: "main".into(),
        kind,
        title: format!("Shipped {commit}"),
        summary: "What it changed.".into(),
        area: "desktop".into(),
        pr: Some(7),
        branch: None,
        author: None,
        entry: None,
        classified: aura_core_types::release_feed::Classification::Fallback {
            reason: "backfill".into(),
        },
        reclassify: None,
    }
}

#[test]
fn alt_shift_d_opens_dev_and_its_features_show_the_feed_newest_first() {
    use aura_core_types::release_feed::{ReleaseFeedPage, ReleaseFeedQuery, ReleaseKind};
    let mut stage = stage();
    stage.seed(false);
    stage.shell.modifiers = ModifiersState::ALT | ModifiersState::SHIFT;
    stage
        .shell
        .key_pressed(&Press::chord("d", "D", "D"), stage.now);
    stage.shell.modifiers = ModifiersState::empty();
    assert_eq!(stage.shell.tabs.front().tui.shell_app(), ShellApp::Dev);
    stage.shell.frame(stage.now);
    let text = stage.shell.text();
    assert!(text.contains("Features"), "{text}");
    assert!(text.contains("Loading what shipped"), "{text}");
    stage.shell.commands([aura_ui::UiCommand::ReleaseFeed(
        aura_ui::events::ReleaseFeedUpdate::Page {
            query: ReleaseFeedQuery::newest(None),
            page: ReleaseFeedPage {
                records: vec![
                    landed("aaa1111", 1_000, ReleaseKind::Fix),
                    landed("bbb2222", 2_000, ReleaseKind::Feature),
                ],
                next: None,
            },
        },
    )]);
    stage.shell.frame(stage.now);
    let text = stage.shell.text();
    let (newer, older) = (text.find("Shipped bbb2222"), text.find("Shipped aaa1111"));
    assert!(newer.is_some() && older.is_some(), "{text}");
    assert!(newer < older, "newest first:\n{text}");
    assert!(
        text.contains("bug fix") && text.contains("feature"),
        "{text}"
    );
}

#[test]
fn profile_in_the_window_shows_the_zid_account_the_session_sent() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([aura_ui::UiCommand::SetModels {
        options: Vec::new(),
        current: String::new(),
        route: None,
        user: Some("Ada".into()),
        account: Some(aura_ui::events::ZidAccountView {
            email: "ada@example.com".into(),
            identity_id: "u-1815".into(),
            // 2025-06-15 15:06:40 UTC
            signed_in_at_ms: 1_750_000_000_000,
        }),
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    }]);
    stage.shell.modifiers = ModifiersState::ALT | ModifiersState::SHIFT;
    stage
        .shell
        .key_pressed(&Press::chord("p", "P", "P"), stage.now);
    stage.shell.modifiers = ModifiersState::empty();
    assert_eq!(stage.shell.tabs.front().tui.shell_app(), ShellApp::Profile);
    stage.shell.frame(stage.now);
    let text = stage.shell.text();
    for shown in ["ada@example.com", "u-1815", "2025-06-15 15:06 UTC"] {
        assert!(text.contains(shown), "{shown} missing:\n{text}");
    }
}

#[test]
fn profile_plans_in_the_window_show_each_plan_with_its_token_masked() {
    let mut stage = stage();
    stage.seed(false);
    let plan = aura_ui::events::LinkedPlanView {
        id: "link-1".into(),
        provider_id: "claude".into(),
        provider: "Claude".into(),
        email: Some("ada@x.com".into()),
        tier: Some("Max 20x".into()),
        token_tail: Some("abcd".into()),
        linked_at_ms: 1_750_000_000_000,
        status: aura_ui::events::LinkedPlanStatus::Active,
    };
    stage.shell.commands([aura_ui::UiCommand::SetModels {
        options: Vec::new(),
        current: String::new(),
        route: None,
        user: Some("Ada".into()),
        account: None,
        linked: vec![plan],
        plans: vec!["Claude Max 20x".into()],
        thinking: None,
    }]);
    stage.shell.modifiers = ModifiersState::ALT | ModifiersState::SHIFT;
    stage
        .shell
        .key_pressed(&Press::chord("p", "P", "P"), stage.now);
    stage.shell.modifiers = ModifiersState::empty();
    // Plans is the area after Overview.
    stage
        .shell
        .key_pressed(&Press::of(NamedKey::ArrowDown), stage.now);
    stage.shell.frame(stage.now);
    let text = stage.shell.text();
    for shown in ["CLAUDE MAX 20X", "ada@x.com", "••••abcd", "LINK A PLAN"] {
        assert!(text.contains(shown), "{shown} missing:\n{text}");
    }
}

#[test]
fn grok_code_field_is_visible_and_masked_until_the_link_finishes() {
    for seeded in [false, true] {
        let mut stage = stage();
        if seeded {
            stage.seed(false);
        }
        stage.shell.commands([aura_ui::UiCommand::PromptLinkCode {
            provider: "Grok".into(),
        }]);
        stage.shell.frame(stage.now);
        let text = stage.shell.shown_text();
        assert_eq!(stage.shell.tabs.front().tui.shell_app(), ShellApp::Profile);
        assert!(
            text.contains("Grok code") && text.contains("Paste Grok code here"),
            "{text}"
        );
        for c in ["d", "e", "m", "o"] {
            stage.shell.key_pressed(&Press::chord(c, c, c), stage.now);
        }
        stage.shell.frame(stage.now);
        let text = stage.shell.shown_text();
        assert!(text.contains("••••") && !text.contains("demo"), "{text}");
        stage.shell.commands([
            aura_ui::UiCommand::GrokLinkResult(Ok(())),
            aura_ui::UiCommand::EndLink,
        ]);
        stage.shell.frame(stage.now);
        let text = stage.shell.shown_text();
        assert!(
            !text.contains("Grok code") && text.contains("No further code needed"),
            "{text}"
        );
        stage.shell.tabs.front_mut().tui.handle_paste("late-secret");
        assert!(stage.shell.tabs.front().tui.input().is_empty());
    }
}

/// Profile › Billing in the window, the session's first read asked.
fn on_billing() -> super::Stage {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.modifiers = ModifiersState::ALT | ModifiersState::SHIFT;
    stage
        .shell
        .key_pressed(&Press::chord("p", "P", "P"), stage.now);
    stage.shell.modifiers = ModifiersState::empty();
    // Billing is the area after Overview and Plans; reaching it asks.
    for _ in 0..2 {
        stage
            .shell
            .key_pressed(&Press::of(NamedKey::ArrowDown), stage.now);
    }
    stage.shell.frame(stage.now);
    stage
}

/// A free account's billing with `balance_cents`, as the session sends it.
fn free_billing(balance_cents: i64) -> aura_ui::UiCommand {
    use aura_ui::events::{
        BillingSnapshot, BillingUpdate, CreditsView, PaymentsView, SubscriptionView,
    };
    let snapshot = BillingSnapshot {
        credits: CreditsView {
            balance_cents,
            ..CreditsView::default()
        },
        subscription: SubscriptionView {
            plan: "mortal".into(),
            monthly_credits: 2500,
            ..SubscriptionView::default()
        },
        usage: None,
        transactions: Vec::new(),
        transactions_more: false,
        payments: PaymentsView::Listed {
            payments: Vec::new(),
            more: false,
        },
    };
    aura_ui::UiCommand::Billing(BillingUpdate::Loaded(Box::new(snapshot)))
}

#[test]
fn profile_billing_in_the_window_shows_the_balance_the_session_sent() {
    let mut stage = on_billing();
    assert!(stage.shell.text().contains("Loading your billing"));
    stage.shell.commands([free_billing(123_456)]);
    stage.shell.frame(stage.now);
    let text = stage.shell.text();
    for shown in [
        "CREDITS",
        "123,456 credits",
        "$1,234.56",
        "No payments yet.",
    ] {
        assert!(text.contains(shown), "{shown} missing:\n{text}");
    }
}

#[test]
fn subscribing_in_the_window_asks_the_session_and_says_so() {
    let mut stage = on_billing();
    stage.shell.commands([free_billing(0)]);
    stage.shell.frame(stage.now);
    assert!(stage.shell.text().contains("$200 a month"));
    stage.asked();
    // Into the page, which picks Pro's Subscribe, and press it.
    for _ in 0..2 {
        stage
            .shell
            .key_pressed(&Press::of(NamedKey::Enter), stage.now);
    }
    let asked = stage.asked();
    assert!(
        asked
            .iter()
            .any(|event| event.contains("Act(Subscribe(Pro))")),
        "{asked:?}"
    );
    stage.shell.frame(stage.now);
    let text = stage.shell.text();
    assert!(
        text.contains("Opening Stripe Checkout for Pro…"),
        "pending line missing:\n{text}"
    );
}
