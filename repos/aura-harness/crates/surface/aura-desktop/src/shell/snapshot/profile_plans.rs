//! Exercise the desktop plans page through the same keys as the live window.

use super::support::snapshot;
use crate::geom::Size;
use crate::shell::keys::Press;
use crate::shell::tests::stage;
use aura_ui::events::{LinkedPlanStatus, LinkedPlanView, UiCommand, UiEvent};
use winit::keyboard::{ModifiersState, NamedKey};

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

#[test]
fn remove_one_plan_in_the_window() {
    let mut h = stage();
    h.shell.resized(Size::new(1024.0, 840.0), 1.0);
    h.seed(false);
    let (chatgpt, claude) = sample_plans();
    let models = |linked| UiCommand::SetModels {
        options: vec![],
        current: "gate".into(),
        route: None,
        user: None,
        account: None,
        linked,
        plans: vec![],
        thinking: None,
    };
    h.shell.commands([models(vec![chatgpt, claude.clone()])]);
    h.shell.modifiers = ModifiersState::ALT | ModifiersState::SHIFT;
    h.shell.key_pressed(&Press::chord("p", "P", "P"), h.now);
    h.shell.modifiers = ModifiersState::empty();
    h.shell.key_pressed(&Press::of(NamedKey::ArrowDown), h.now);
    h.shell.key_pressed(&Press::of(NamedKey::Enter), h.now);
    snapshot("plans", &mut h);
    assert_eq!(h.shell.text().matches("Remove credential").count(), 2);
    for key in [NamedKey::ArrowDown, NamedKey::Enter, NamedKey::ArrowDown] {
        h.shell.key_pressed(&Press::of(key), h.now);
    }
    snapshot("plans_confirm", &mut h);
    assert!(h.shell.text().contains("Confirm removal"));
    h.shell.key_pressed(&Press::of(NamedKey::Enter), h.now);
    let mut removed = Vec::new();
    while let Ok(event) = h.events.try_recv() {
        if let UiEvent::Unlink(target) = event {
            removed.push(target);
        }
    }
    assert_eq!(removed, ["chatgpt link-one"]);
    h.shell.commands([models(vec![claude])]);
    snapshot("plans_removed", &mut h);
    assert!(!h.shell.text().contains("alex@example.com"));
    assert!(h.shell.text().contains("studio@example.com"));
}
