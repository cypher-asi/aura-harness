use super::*;
use crate::app::context_menu::MenuItem;
use crate::app::Pane;
use crate::events::{ProcessKind, ProcessStatus, UiCommand};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use tokio::sync::mpsc;

fn process(id: &str, status: ProcessStatus, killable: bool) -> ProcessSummary {
    ProcessSummary {
        id: id.into(),
        kind: ProcessKind::Command,
        label: format!("job {id}"),
        status,
        owner_agent_id: "owner".into(),
        owner_name: "Agent".into(),
        jump_agent_id: "root".into(),
        killable,
        ..ProcessSummary::default()
    }
}

fn app() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel(8);
    let mut app = App::new().with_event_sender(tx);
    app.process_command(UiCommand::SetProcesses(vec![
        process("a", ProcessStatus::Running, true),
        process("b", ProcessStatus::Running, false),
        process("c", ProcessStatus::Exited, true),
    ]));
    app.show_side_tab(SidePanelTab::Processes);
    app.areas.sandbox = Some(Rect::new(80, 10, 30, 12));
    app.set_process_rows_area(Rect::new(81, 13, 28, 8), 0);
    (app, rx)
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::from(code)
}

/// The screen row of process row `index`.
fn row_of(index: u16) -> u16 {
    13 + index
}

/// Open the menu of process row `index` and pick `item` from it.
fn pick(app: &mut App, index: u16, item: MenuItem) {
    assert!(app.open_row_menu(Pane::Side, 82, row_of(index)));
    app.pick_menu_item(item);
}

#[test]
fn keys_leave_the_side_panel_to_the_pointer() {
    let (mut app, mut rx) = app();
    app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
    assert_eq!(app.side_tab(), SidePanelTab::Processes);
    for code in [KeyCode::End, KeyCode::Char('k'), KeyCode::Char('o')] {
        app.handle_key(key(code));
    }
    assert_eq!(app.selected_process(), 0);
    assert!(app.pending.kill.is_none());
    assert!(rx.try_recv().is_err(), "no agent is opened");
    assert_eq!(app.input(), "ko");
}

#[test]
fn selection_follows_the_process_across_updates() {
    let (mut app, _rx) = app();
    app.panel_press_at(Pane::Side, 82, row_of(1));
    assert_eq!(app.selected_process_data().unwrap().id, "b");
    assert!(matches!(app.detail_view(), Some(DetailView::Process(p)) if p.id == "b"));

    let mut finished = process("b", ProcessStatus::Killed, false);
    finished.exit_code = Some(137);
    app.process_command(UiCommand::SetProcesses(vec![
        process("new", ProcessStatus::Running, true),
        process("a", ProcessStatus::Running, true),
        finished,
    ]));
    assert_eq!(app.selected_process(), 2);
    let Some(DetailView::Process(open)) = app.detail_view() else {
        panic!("process view closed");
    };
    assert_eq!(open.status, ProcessStatus::Killed);
    assert_eq!(open.exit_code, Some(137));
}

#[test]
fn kill_asks_first_and_only_live_killable_processes_offer_it() {
    let (mut app, mut rx) = app();
    pick(&mut app, 0, MenuItem::Kill);
    assert_eq!(app.pending.kill.as_deref(), Some("a"));
    app.handle_key(key(KeyCode::Char('y')));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::KillProcess(id)) if id == "a"));

    pick(&mut app, 0, MenuItem::Kill);
    app.handle_key(key(KeyCode::Char('n')));
    assert!(rx.try_recv().is_err());
    assert!(app.input().is_empty());

    for index in [1, 2] {
        assert!(app.open_row_menu(Pane::Side, 82, row_of(index)));
        let items = app.context_menu().map(|menu| menu.items.clone());
        assert_eq!(items, Some(vec![MenuItem::OpenAgent]), "row {index}");
    }
}

#[test]
fn open_agent_opens_the_agent_at_the_root_of_the_process() {
    let (mut app, mut rx) = app();
    pick(&mut app, 0, MenuItem::OpenAgent);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(id)) if id == "root"));
}

#[test]
fn clicking_tabs_and_rows() {
    let (mut app, _rx) = app();
    app.set_side_tabs_area(Rect::new(81, 11, 28, 1));
    let click = |column, row| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::empty(),
    };

    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        ..click(82, 14)
    });
    assert_eq!(app.hover(), Some(HoverTarget::ProcessRow(1)));
    app.handle_mouse(click(82, 14));
    // A row clicks when the button comes up.
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        ..click(82, 14)
    });
    assert_eq!(app.selected_process(), 1);
    assert!(
        matches!(app.detail_view(), Some(DetailView::Process(p)) if p.id == "b"),
        "one click opens the process"
    );

    app.close_detail();
    app.handle_mouse(click(82, 11));
    assert_eq!(app.side_tab(), SidePanelTab::Files);

    app.areas.side_icon_tab = Some(Rect::new(104, 11, 4, 1));
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        ..click(105, 11)
    });
    assert_eq!(app.hover(), Some(HoverTarget::SideTab(SidePanelTab::Host)));
    app.handle_mouse(click(105, 11));
    assert_eq!(app.side_tab(), SidePanelTab::Host, "HOST's icon is its tab");
}

#[test]
fn trace_rows_hover_and_open_on_one_click() {
    use crate::events::{TraceNode, TraceNodeStatus};
    let mut app = App::new();
    app.trace_feed.push(
        "",
        "r",
        &[TraceNode {
            id: "s1".into(),
            kind: "iteration".into(),
            label: "step".into(),
            status: TraceNodeStatus::Ok,
            ..TraceNode::default()
        }],
    );
    app.close_detail();
    app.show_side_tab(SidePanelTab::Trace);
    app.areas.sandbox = Some(Rect::new(80, 10, 30, 12));
    app.set_trace_rows_area(Rect::new(81, 13, 28, 8), 0);
    assert_eq!(
        app.hovered_side_panel(82, 13),
        Some(HoverTarget::TraceRow(0))
    );
    app.panel_press_at(Pane::Side, 82, 13);
    assert!(matches!(app.detail_view(), Some(DetailView::File(_))));
}
