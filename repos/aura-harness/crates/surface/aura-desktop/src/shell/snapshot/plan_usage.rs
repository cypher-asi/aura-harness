//! Exercise the usage ring, popup and Plans page with fictional subscriptions.

use super::support::snapshot;
use crate::geom::Size;
use crate::shell::keys::Press;
use crate::shell::tests::stage;
use aura_ui::events::{LinkedPlanStatus, LinkedPlanView, UiCommand, UiEvent};
use winit::keyboard::NamedKey;

fn sample_plans() -> (LinkedPlanView, LinkedPlanView) {
    let chatgpt = LinkedPlanView {
        id: "link-one".into(),
        provider_id: "chatgpt".into(),
        provider: "ChatGPT".into(),
        email: Some("alex@example.com".into()),
        tier: Some("Plus".into()),
        token_tail: Some("4rQ7".into()),
        linked_at_ms: 1_750_000_000_000,
        status: LinkedPlanStatus::Active,
    };
    let claude = LinkedPlanView {
        id: "link-two".into(),
        provider_id: "claude".into(),
        provider: "Claude".into(),
        email: Some("studio@example.com".into()),
        tier: Some("Max 20x".into()),
        token_tail: Some("9dBk".into()),
        linked_at_ms: 1_750_003_600_000,
        status: LinkedPlanStatus::Active,
    };
    (chatgpt, claude)
}

fn readings(current: &str) -> UiCommand {
    use aura_ui::events::{PlanUsageView, UsageWindowView};
    let now = aura_core_types::time::now_ms() / 1000;
    let window = |name: &str, percent, minutes: u64| UsageWindowView {
        window: name.into(),
        percent,
        resets_at: Some(now + minutes * 60 + 30),
        applies: true,
    };
    UiCommand::SetPlanUsage(vec![
        PlanUsageView {
            link_id: "link-one".into(),
            selected: current == "link-one",
            seen_at: now - 120,
            windows: vec![window("5h", 65, 134), window("7d", 40, 5040)],
        },
        PlanUsageView {
            link_id: "link-two".into(),
            selected: current == "link-two",
            seen_at: now - 480,
            windows: vec![window("7d", 78, 3360)],
        },
    ])
}

fn usage_models(id: &str, label: &str, provider: &str) -> UiCommand {
    let (chatgpt, claude) = sample_plans();
    let model = aura_ui::events::ModelOptionView {
        id: id.into(),
        label: label.into(),
        local: false,
        installed: true,
        group: provider.into(),
        provider: Some(provider.into()),
        available: true,
        context_window: Some(200_000),
    };
    UiCommand::SetModels {
        current: model.id.clone(),
        options: vec![model],
        route: None,
        user: None,
        account: None,
        linked: vec![chatgpt, claude],
        plans: vec!["ChatGPT Plus".into(), "Claude Max 20x".into()],
        thinking: None,
    }
}

fn usage_stage() -> crate::shell::tests::Stage {
    use aura_ui::events::{CallStats, MessageData, MessageRole};
    let mut h = stage();
    h.shell.resized(Size::new(1480.0, 850.0), 1.0);
    h.seed(false);
    let ask = MessageData::new(MessageRole::User, "How do I check my subscription usage?");
    let answer = MessageData::new(MessageRole::Assistant,
        "Hover over the usage ring below the chat to see your linked plans and their reset times. Click the ring to open Profile → Plans.");
    h.shell.commands([
        usage_models("chatgpt/gpt-5", "GPT-5", "chatgpt"),
        readings("link-one"),
        UiCommand::ShowMessage(ask),
        UiCommand::ShowMessage(answer),
        UiCommand::CallStats(CallStats {
            input_tokens: 44_000,
            context_limit: Some(200_000),
            ..CallStats::default()
        }),
    ]);
    h.shell.frame(h.now);
    h
}

fn check_switch(
    h: &mut crate::shell::tests::Stage,
    point: &impl Fn(u16, u16) -> crate::geom::Point,
) {
    assert!(h.shell.text().contains("65%"));
    h.shell.commands([
        usage_models("claude/claude-sonnet-4-6", "Sonnet 4.6", "claude"),
        readings("link-two"),
    ]);
    h.shell.frame(h.now);
    assert!(h.shell.text().contains("78%"));
    let other = h.shell.tabs.front().tui.plan_ring_area().unwrap();
    h.shell.pointer_moved(point(other.x, other.y));
    h.shell.frame(h.now);
    snapshot("usage_claude", h);
    let popup = h.shell.text();
    assert_eq!(popup.matches("5-hour").count(), 1);
    assert!(popup.find("Claude Max").unwrap() < popup.find("ChatGPT Plus").unwrap());
    h.shell.pointer_moved(point(0, 0));
    h.shell.commands([
        usage_models("chatgpt/gpt-5", "GPT-5", "chatgpt"),
        readings("link-one"),
    ]);
    h.shell.frame(h.now);
}

fn check_buttons(
    h: &mut crate::shell::tests::Stage,
    point: &impl Fn(u16, u16) -> crate::geom::Point,
    x: u16,
    y: u16,
) {
    use winit::event::MouseButton;
    let click = |h: &mut crate::shell::tests::Stage| {
        h.shell.button(MouseButton::Left, true, h.now);
        h.shell.button(MouseButton::Left, false, h.now);
        h.shell.frame(h.now);
    };
    h.shell.pointer_moved(point(x + 26, y + 7));
    h.shell.frame(h.now);
    click(h);
    assert!(!std::iter::from_fn(|| h.events.try_recv().ok())
        .any(|event| matches!(event, UiEvent::RefreshPlanUsage(_))));
    h.shell.pointer_moved(point(x + 5, y + 7));
    h.shell.frame(h.now);
    click(h);
    assert!(std::iter::from_fn(|| h.events.try_recv().ok())
        .any(|event| matches!(event, UiEvent::RefreshPlanUsage(id) if id=="link-one")));
    h.shell.commands([UiCommand::PlanUsageChecked {
        link_id: "link-one".into(),
        ok: true,
    }]);
    let ring = h.shell.tabs.front().tui.plan_ring_area().unwrap();
    h.shell.pointer_moved(point(ring.x, ring.y));
    click(h);
}

#[test]
fn plan_usage_in_the_window() {
    use crate::geom::Point;
    let mut h = usage_stage();
    let ring = h
        .shell
        .tabs
        .front()
        .tui
        .plan_ring_area()
        .expect("plan ring");
    let cell = h.shell.metrics.cell;
    let origin = h.shell.metrics.origin(h.shell.grid_area(), h.shell.cols);
    let top = origin.y + crate::tab_bar::height(&h.shell.metrics);
    let point = |col: u16, row: u16| {
        Point::new(
            origin.x + (f32::from(col) + 0.5) * cell.width,
            top + (f32::from(row) + 0.5) * cell.height,
        )
    };
    check_switch(&mut h, &point);
    h.shell.pointer_moved(point(ring.x, ring.y));
    h.shell.frame(h.now);
    snapshot("usage_hover", &mut h);
    let popup = h.shell.text();
    assert!(popup.find("ChatGPT Plus").unwrap() < popup.find("Claude Max").unwrap());
    let card = h
        .shell
        .tabs
        .front()
        .tui
        .overlay()
        .areas()
        .next()
        .expect("usage popup");
    assert_eq!(card.bottom(), ring.y);
    assert!(h.shell.text().contains("78%"));
    check_buttons(&mut h, &point, card.x, card.y);
    h.shell.resized(Size::new(1000.0, 976.0), 1.0);
    snapshot("usage_plans", &mut h);
    assert_eq!(h.shell.text().matches("Refresh usage").count(), 2);
    // Enter the page from the list, then activate the first plan's refresh.
    h.shell.key_pressed(&Press::of(NamedKey::Enter), h.now);
    h.shell.key_pressed(&Press::of(NamedKey::Enter), h.now);
    assert!(std::iter::from_fn(|| h.events.try_recv().ok())
        .any(|event| matches!(event, UiEvent::RefreshPlanUsage(id) if id=="link-one")));
}
