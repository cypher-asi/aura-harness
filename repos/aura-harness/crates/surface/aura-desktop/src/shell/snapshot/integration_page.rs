//! INTEGRATIONS in the window: a click on an integration's row shows its
//! page in the main panel, painted from the grid as every zui form is,
//! its key masked; a value typed there and Save send one Save with only
//! what changed; and the list beside it still paints from its view.

use super::fixtures::seed;
use super::panel_docs::point_of;
use super::panels::same_both_ways;
use crate::shell::keys::Press;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{
    IntegrationAction, IntegrationFieldKind, IntegrationFieldView, IntegrationState,
    IntegrationView, UiCommand, UiEvent,
};
use aura_ui_terminal::{AgentsTab, PaneTab};
use winit::event::MouseButton;
use winit::keyboard::NamedKey;

const INTEGRATIONS: PaneTab = PaneTab::Agents(AgentsTab::Integrations);

/// Runpod, connected with a stored key and one setting.
fn runpod() -> IntegrationView {
    IntegrationView {
        id: "runpod".into(),
        name: "Runpod".into(),
        description: "GPU pods for agents".into(),
        state: IntegrationState::Connected,
        takes_key: Some("API key".into()),
        stored: true,
        config: vec![IntegrationFieldView {
            key: "max_gpu_count".into(),
            label: "Most GPUs in one pod".into(),
            value: Some("1".into()),
            kind: IntegrationFieldKind::Number {
                min: Some(0.0),
                max: Some(8.0),
                integer: true,
            },
        }],
        ..IntegrationView::default()
    }
}

/// Press and let go of the left button over `text` on screen.
fn click_on(h: &mut Stage, text: &str) {
    h.shell.pointer_moved(point_of(h, text));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.frame(h.now);
}

/// The integration action the session got last, if any.
fn sent(h: &mut Stage) -> Option<IntegrationAction> {
    let mut last = None;
    while let Ok(event) = h.events.try_recv() {
        if let UiEvent::Integration { action, .. } = event {
            last = Some(action);
        }
    }
    last
}

#[test]
fn a_clicked_integration_is_edited_and_saved_in_the_main_panel() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::SetIntegrations(vec![
        IntegrationView {
            id: "github".into(),
            name: "GitHub".into(),
            ..IntegrationView::default()
        },
        runpod(),
    ])]);
    h.shell.tabs.front_mut().tui.select_pane_tab(INTEGRATIONS);
    h.shell.frame(h.now);
    sent(&mut h);

    click_on(&mut h, "Runpod");
    let tui = &h.shell.tabs.front().tui;
    assert_eq!(tui.integration_page_id(), Some("runpod"));
    let shown = h.shell.text();
    // The title is the window chrome's, drawn off the grid.
    for text in ["GPU pods for agents", "Most GPUs in one pod", "Save"] {
        assert!(shown.contains(text), "{text:?} in\n{shown}");
    }
    same_both_ways("integration-page", &mut h);

    click_on(&mut h, "API key");
    h.type_text("rp_secret");
    h.shell.frame(h.now);
    let shown = h.shell.text();
    assert!(!shown.contains("rp_secret"), "the key is masked:\n{shown}");
    assert!(shown.contains("•••••••••"), "{shown}");

    h.shell.key_pressed(&Press::of(NamedKey::Tab), h.now);
    h.shell.frame(h.now);
    click_on(&mut h, "Save");
    let Some(IntegrationAction::Save { changes }) = sent(&mut h) else {
        panic!("no Save sent");
    };
    assert!(changes.config.is_empty(), "the settings were left alone");
    assert!(changes.credentials.is_some(), "the key typed goes with it");
    assert!(h.shell.text().contains("Saving…"));
    same_both_ways("integration-page-saving", &mut h);
}
