//! A webhook ignition's secret: shown once on the ignition's settings with
//! its warning and copy button, regenerated on request, and asked for when
//! a stored graph gains a webhook.

use super::sync_tests::{opened, requests, workflow};
use super::*;
use crate::canvas::Selected;
use crate::events::{UiCommand, WorkflowDetail, WorkflowRequest, WorkflowUpdate};
use aura_core_workflows as core;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// `workflow(version)` with its ignition a webhook.
fn webhooked(version: u32) -> core::Workflow {
    let mut workflow = workflow(version);
    workflow.graph.nodes[0].kind = core::NodeKind::Ignition(core::Ignition::Webhook {
        hook_id: "hook-1".to_string(),
    });
    workflow
}

fn detail_of(workflow: core::Workflow) -> UiCommand {
    UiCommand::WorkflowUpdate(WorkflowUpdate::SetWorkflow(Box::new(WorkflowDetail {
        workflow,
        problems: Vec::new(),
        definitions: Vec::new(),
    })))
}

fn secret(text: &str) -> UiCommand {
    UiCommand::WorkflowUpdate(WorkflowUpdate::WebhookSecret {
        id: core::WorkflowId::new("wf-1").unwrap(),
        url: "http://127.0.0.1:7810/hooks/hook-1".to_string(),
        secret: text.to_string(),
    })
}

fn screen(app: &mut App) -> String {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(240, 40)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &crate::Theme::cyber()))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    // The right-hand panel alone: the canvas's wide glyphs are not in it.
    let panel = app.areas.sandbox.expect("the panel is drawn");
    (panel.top()..panel.bottom())
        .map(|y| {
            (panel.left()..panel.right())
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn key(app: &mut App, c: char) {
    app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
}

#[test]
fn a_new_secret_shows_once_on_the_ignition_with_its_warning() {
    let (mut app, mut rx) = opened();
    app.process_command(detail_of(webhooked(5)));
    requests(&mut rx);
    app.process_command(secret("whsec_one"));
    let open = app.open_workflow_state().unwrap();
    assert_eq!(open.panel, WorkflowPanel::Settings);
    assert_eq!(
        open.editor.selected(),
        Some(Selected::Node(0)),
        "the ignition"
    );
    let shown = screen(&mut app);
    assert!(shown.contains("whsec_one"), "{shown}");
    assert!(shown.contains("hooks/hook-1"), "{shown}");
    assert!(shown.contains("Shown once"), "{shown}");
    assert!(shown.contains("[ copy secret ]"), "{shown}");

    // The copy button copies it.
    let link = app
        .open_workflow_state()
        .unwrap()
        .links
        .iter()
        .find(|(_, l)| *l == PanelLink::CopySecret);
    let (at, _) = link.cloned().expect("the copy button's cells");
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: at.x,
        row: at.y,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.select.copy_pending_text.as_deref(), Some("whsec_one"));

    // Closed and opened again, it isn't there to show.
    app.close_workflow_graph();
    app.open_workflow("wf-1");
    app.process_command(detail_of(webhooked(5)));
    let ignition = Some(Selected::Node(0));
    app.open_workflow_mut().unwrap().editor.select(ignition);
    app.open_workflow_mut().unwrap().panel = WorkflowPanel::Settings;
    let shown = screen(&mut app);
    assert!(!shown.contains("whsec_one"), "never again: {shown}");
    assert!(shown.contains("shown once, when it was made"), "{shown}");
    assert!(shown.contains("[ regenerate secret ]"), "{shown}");
}

#[test]
fn regenerating_asks_for_a_new_secret_and_shows_it() {
    let (mut app, mut rx) = opened();
    app.process_command(detail_of(webhooked(5)));
    app.process_command(secret("whsec_one"));
    requests(&mut rx);
    app.focus = crate::app::PanelFocus::Sandbox;
    key(&mut app, 'g');
    let asked = requests(&mut rx);
    assert!(
        matches!(&asked[..], [WorkflowRequest::RotateWebhookSecret { id }] if id.as_str() == "wf-1"),
        "{asked:?}"
    );
    app.process_command(secret("whsec_two"));
    let shown = screen(&mut app);
    assert!(
        shown.contains("whsec_two") && !shown.contains("whsec_one"),
        "{shown}"
    );
    key(&mut app, 'c');
    assert_eq!(app.select.copy_pending_text.as_deref(), Some("whsec_two"));
}

#[test]
fn a_webhook_new_to_the_stored_graph_gets_its_secret_made() {
    let (mut app, mut rx) = opened();
    requests(&mut rx);
    // Saved elsewhere with a webhook in place of the manual start.
    app.process_command(detail_of(webhooked(5)));
    let asked = requests(&mut rx);
    assert!(
        matches!(&asked[..], [WorkflowRequest::RotateWebhookSecret { .. }]),
        "{asked:?}"
    );
    // Already a webhook: nothing more is asked.
    app.process_command(detail_of(webhooked(6)));
    assert!(requests(&mut rx).is_empty());
}

#[test]
fn an_agent_node_has_no_secret_to_show() {
    let (mut app, _rx) = opened();
    app.process_command(secret("whsec_one"));
    app.open_workflow_mut()
        .unwrap()
        .editor
        .select(Some(Selected::Node(1)));
    let shown = screen(&mut app);
    assert!(!shown.contains("whsec_one"), "{shown}");
    assert!(!shown.contains("regenerate"), "{shown}");
}
