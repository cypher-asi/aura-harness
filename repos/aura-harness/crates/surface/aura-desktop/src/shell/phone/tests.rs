//! The phone view: when the window turns narrow and wide again, at
//! several display scales, and what it sends the session.

use super::super::keys::Press;
use super::super::tests::{stage, Stage};
use super::{narrow, BREAKPOINT};
use crate::geom::{Point, Size};
use crate::scene::Scene;
use aura_ui::events::{ChannelSummary, UiCommand, UiEvent};
use winit::event::MouseButton;
use winit::keyboard::NamedKey;

const COORDINATOR: &str = "c0ffee";

fn channels() -> UiCommand {
    UiCommand::SetChannels(vec![ChannelSummary {
        id: "ch1".to_string(),
        slug: "release".to_string(),
        title: "Release".to_string(),
        coordinator_id: COORDINATOR.to_string(),
        ..ChannelSummary::default()
    }])
}

fn ask(id: &str) -> UiCommand {
    UiCommand::ForAgent {
        agent_id: COORDINATOR.to_string(),
        command: Box::new(UiCommand::RequestApproval {
            id: id.to_string(),
            tool: "run_command".to_string(),
            description: "cargo test".to_string(),
            always: String::new(),
        }),
    }
}

/// A seeded window `logical` pixels across at `scale`.
fn window(logical: f32, scale: f32) -> Stage {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([channels()]);
    resize(&mut stage, logical, scale);
    stage
}

fn resize(stage: &mut Stage, logical: f32, scale: f32) {
    let size = Size::new(logical * scale, 800.0 * scale);
    stage.shell.resized(size, scale);
    stage.shell.frame(stage.now);
}

/// The labels of the phone view's controls, as last drawn.
fn labels(stage: &Stage) -> Vec<String> {
    let controls = stage.shell.phone.app.controls();
    controls.into_iter().map(|control| control.label).collect()
}

/// Click the middle of the phone view's control labelled `label`.
fn click(stage: &mut Stage, label: &str) {
    let controls = stage.shell.phone.app.controls();
    let control = controls
        .iter()
        .find(|control| control.label == label)
        .unwrap_or_else(|| panic!("no {label} in {:?}", labels(stage)));
    let scale = stage.shell.scale;
    let middle = control.rect.center();
    let at = Point::new(middle.x * scale, middle.y * scale);
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.shell.frame(stage.now);
}

#[test]
fn the_breakpoint_is_in_logical_pixels() {
    for (width, scale, expected) in [
        (BREAKPOINT - 10.0, 1.0, true),
        (BREAKPOINT, 1.0, false),
        (1300.0, 2.0, true),
        (1400.0, 2.0, false),
        (990.0, 1.5, true),
        (1020.0, 1.5, false),
        (BREAKPOINT, 0.0, false),
    ] {
        assert_eq!(narrow(width, scale), expected, "{width} px at {scale}x");
    }
}

#[test]
fn narrowing_the_window_shows_the_phone_view_and_widening_brings_the_desktop_back() {
    for scale in [1.0, 1.5, 2.0] {
        let mut stage = window(1200.0, scale);
        assert!(!stage.shell.phone.shown, "wide at {scale}x");
        resize(&mut stage, BREAKPOINT - 20.0, scale);
        assert!(stage.shell.phone.shown, "narrow at {scale}x");
        assert_eq!(labels(&stage), vec!["Release"], "at {scale}x");
        let scene: *const Scene = stage.shell.frame(stage.now);
        assert!(std::ptr::eq(scene, &stage.shell.phone.scene), "at {scale}x");
        assert!(
            !stage.shell.phone.layers.over.is_empty(),
            "glyphs at {scale}x"
        );
        assert!(
            !stage.shell.phone.bar.under.is_empty(),
            "tab bar at {scale}x"
        );
        resize(&mut stage, BREAKPOINT + 20.0, scale);
        assert!(!stage.shell.phone.shown, "wide again at {scale}x");
        let scene: *const Scene = stage.shell.frame(stage.now);
        assert!(
            std::ptr::eq(scene, stage.shell.painter.scene()),
            "at {scale}x"
        );
    }
}

#[test]
fn a_message_typed_in_the_phone_view_reaches_the_coordinator() {
    let mut stage = window(400.0, 2.0);
    stage.asked();
    click(&mut stage, "Release");
    assert_eq!(stage.shell.phone.app.shown_channel(), Some("ch1"));
    let front = &stage.shell.tabs.front().tui;
    assert_eq!(front.open_channel_id(), Some("ch1"));
    click(&mut stage, "Message");
    for key in ["h", "i"] {
        stage.shell.key_from_window(&Press::typing(key), stage.now);
    }
    stage
        .shell
        .key_from_window(&Press::of(NamedKey::Enter), stage.now);
    let sent = stage.asked();
    assert!(
        sent.iter()
            .any(|event| event.contains("OpenChannel(\"ch1\")")),
        "{sent:?}"
    );
    let message = UiEvent::UserMessage {
        agent_id: COORDINATOR.to_string(),
        text: "hi".to_string(),
        shown: false,
        attachments: Vec::new(),
    };
    assert!(sent.contains(&format!("{message:?}")), "{sent:?}");
}

#[test]
fn an_approval_answered_in_the_phone_view_closes_and_reaches_the_session() {
    let mut stage = window(400.0, 1.0);
    stage.shell.commands([ask("r1")]);
    click(&mut stage, "Release");
    stage.asked();
    click(&mut stage, "Allow");
    let sent = stage.asked();
    assert!(sent.contains(&format!("{:?}", UiEvent::Approve("r1".to_string()))));
    assert!(!labels(&stage).contains(&"Allow".to_string()));
}

#[test]
fn keys_and_presses_in_the_phone_view_leave_the_desktop_alone() {
    let mut stage = window(400.0, 1.0);
    let before = stage
        .shell
        .tabs
        .front()
        .tui
        .open_channel_id()
        .map(str::to_string);
    stage.shell.key_from_window(&Press::typing("x"), stage.now);
    stage.shell.button(MouseButton::Right, true, stage.now);
    assert_eq!(
        stage
            .shell
            .tabs
            .front()
            .tui
            .open_channel_id()
            .map(str::to_string),
        before
    );
    assert!(stage.asked().is_empty());
}

#[test]
fn the_view_is_laid_out_in_points_and_painted_in_pixels() {
    use zui::paint::{DisplayList, Item};
    use zui::style::{TextAlign, TextStyle};
    use zui::{Color, Rect};
    let style = TextStyle {
        size: 16.0,
        ..TextStyle::default()
    };
    let list = DisplayList {
        items: vec![
            Item::Rect {
                rect: Rect::new(10.0, 20.0, 30.0, 40.0),
                fill: None,
                border: None,
                radius: 3.0,
                shadow: None,
            },
            Item::Text {
                rect: Rect::new(1.0, 2.0, 3.0, 4.0),
                text: "hi".to_string(),
                style,
                align: TextAlign::Start,
                color: Color::rgb(0, 0, 0),
            },
        ],
    };
    let scaled = super::paint::scaled(&list, 2.0);
    let Item::Rect { rect, radius, .. } = &scaled.items[0] else {
        panic!("{scaled:?}");
    };
    assert_eq!((*rect, *radius), (Rect::new(20.0, 40.0, 60.0, 80.0), 6.0));
    let Item::Text { rect, style, .. } = &scaled.items[1] else {
        panic!("{scaled:?}");
    };
    assert_eq!((*rect, style.size), (Rect::new(2.0, 4.0, 6.0, 8.0), 32.0));
}
