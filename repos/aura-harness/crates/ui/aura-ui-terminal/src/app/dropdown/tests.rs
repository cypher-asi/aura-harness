//! The approval button's dropdown: what it lists and marks, and what a
//! pick, Escape or a press outside does.

use super::*;
use crate::events::{UiCommand, UiEvent};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Where the tests put the approval button: the footer's first columns.
const BUTTON: Rect = Rect {
    x: 1,
    y: 29,
    width: 6,
    height: 1,
};

/// An app at approval `level`, its button drawn at [`BUTTON`].
fn app_at(level: ApprovalLevel) -> (App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    let mut app = App::new();
    app.link.event_tx = Some(tx);
    app.active_agent_id = "aa".into();
    app.process_command(UiCommand::SetApproval(level));
    app.set_approval_button_area(Some(BUTTON));
    (app, rx)
}

fn press(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

fn click_button(app: &mut App) {
    press(
        app,
        MouseEventKind::Down(MouseButton::Left),
        (BUTTON.x + 2, BUTTON.y),
    );
}

/// The open dropdown's rows, as `label detail`, and its highlighted row.
fn open_rows(app: &App) -> (Vec<String>, usize) {
    let menu = app.context_menu().expect("the dropdown is open");
    assert_eq!(menu.target, MenuTarget::Dropdown(DropdownKind::Approval));
    let dropdown = menu.dropdown.as_ref().expect("a dropdown");
    let rows = dropdown.rows().into_iter();
    let rows = rows.map(|row| format!("{}{}", row.label, row.detail));
    (rows.collect(), menu.selected)
}

/// The approval levels asked for so far.
fn asked(rx: &mut tokio::sync::mpsc::Receiver<UiEvent>) -> Vec<ApprovalLevel> {
    let mut levels = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let UiEvent::SetApproval { agent_id, level } = event {
            assert_eq!(agent_id, "aa");
            levels.push(level);
        }
    }
    levels
}

#[test]
fn a_click_lists_every_level_with_the_current_one_marked_and_lit() {
    let cases = [
        (
            ApprovalLevel::Yolo,
            0,
            ["YOLO  current", "xYOLO", "ASK", "STRICT"],
        ),
        (
            ApprovalLevel::Xyolo,
            1,
            ["YOLO", "xYOLO  current", "ASK", "STRICT"],
        ),
        (
            ApprovalLevel::Ask,
            2,
            ["YOLO", "xYOLO", "ASK  current", "STRICT"],
        ),
        (
            ApprovalLevel::Strict,
            3,
            ["YOLO", "xYOLO", "ASK", "STRICT  current"],
        ),
    ];
    for (level, selected, rows) in cases {
        let (mut app, mut rx) = app_at(level);
        click_button(&mut app);
        assert_eq!(open_rows(&app), (rows.map(String::from).to_vec(), selected));
        assert!(app.approval_button_lit(), "lit while its dropdown is open");
        let menu = app.context_menu().expect("open");
        assert_eq!(menu.anchor, Dropdown::anchor(BUTTON), "from the button");
        assert!(asked(&mut rx).is_empty(), "nothing is asked yet");
    }
}

#[test]
fn picking_another_level_asks_for_it_and_closes_the_menu() {
    let (mut app, mut rx) = app_at(ApprovalLevel::Yolo);
    click_button(&mut app);
    app.pick_menu_item(MenuItem::Choice(2));
    assert!(app.context_menu().is_none(), "a pick closes it");
    assert_eq!(asked(&mut rx), [ApprovalLevel::Ask]);

    // The label follows once the switch is recorded.
    app.process_command(UiCommand::SetApproval(ApprovalLevel::Ask));
    click_button(&mut app);
    assert_eq!(open_rows(&app).1, 2, "ASK is current now");
}

#[test]
fn picking_xyolo_asks_for_it_and_its_label_follows() {
    let (mut app, mut rx) = app_at(ApprovalLevel::Strict);
    click_button(&mut app);
    app.pick_menu_item(MenuItem::Choice(1));
    assert!(app.context_menu().is_none());
    assert_eq!(asked(&mut rx), [ApprovalLevel::Xyolo]);

    app.process_command(UiCommand::SetApproval(ApprovalLevel::Xyolo));
    assert_eq!(app.hud.approval, Some(ApprovalLevel::Xyolo));
    assert_eq!(approval_label(ApprovalLevel::Xyolo), "xYOLO");
    assert_eq!(ApprovalLevel::Xyolo.name(), "xyolo", "the saved name stays");
}

#[test]
fn the_keys_pick_too_and_enter_on_the_current_level_asks_nothing() {
    let (mut app, mut rx) = app_at(ApprovalLevel::Ask);
    click_button(&mut app);
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(app.context_menu().is_none(), "Enter closes it");
    assert!(asked(&mut rx).is_empty(), "ASK was already the level");

    click_button(&mut app);
    app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(asked(&mut rx), [ApprovalLevel::Strict]);
}

#[test]
fn escape_or_a_press_outside_closes_it_and_asks_nothing() {
    let (mut app, mut rx) = app_at(ApprovalLevel::Yolo);
    click_button(&mut app);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app.context_menu().is_none(), "Escape closes it");
    assert!(!app.approval_button_lit());

    click_button(&mut app);
    assert!(app.context_menu().is_some());
    press(&mut app, MouseEventKind::Down(MouseButton::Left), (60, 5));
    assert!(app.context_menu().is_none(), "a press outside closes it");
    assert!(asked(&mut rx).is_empty());
}

#[test]
fn the_button_lights_under_the_pointer_and_a_press_beside_it_opens_nothing() {
    let (mut app, _rx) = app_at(ApprovalLevel::Yolo);
    for column in [BUTTON.x, BUTTON.right() - 1] {
        press(&mut app, MouseEventKind::Moved, (column, BUTTON.y));
        assert_eq!(app.hover(), Some(HoverTarget::ApprovalButton), "{column}");
        assert!(app.approval_button_lit());
    }
    press(&mut app, MouseEventKind::Moved, (BUTTON.right(), BUTTON.y));
    assert_ne!(app.hover(), Some(HoverTarget::ApprovalButton));
    let beside = (BUTTON.right() + 1, BUTTON.y);
    press(&mut app, MouseEventKind::Down(MouseButton::Left), beside);
    assert!(app.context_menu().is_none());

    app.set_approval_button_area(None);
    click_button(&mut app);
    assert!(app.context_menu().is_none(), "no button drawn, no dropdown");
}
