use super::*;
use crate::app::context_menu::MenuItem;
use crate::app::HoverTarget;
use crate::events::UiCommand;
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

pub(super) fn app() -> (App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    let mut app = App::new();
    app.link.event_tx = Some(tx);
    app.active_agent_id = "aa".into();
    (app, rx)
}

pub(super) fn set_placement(app: &mut App, state: PlacementState) {
    app.process_command(UiCommand::SetPlacement {
        agent_id: "aa".into(),
        state,
    });
}

pub(super) fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

#[test]
fn labels_show_where_and_how() {
    assert_eq!(switch_label(&PlacementState::default(), false), "💻 local");
    let cloud = PlacementState {
        placement: PlacementView::Cloud,
        machine_state: Some("asleep".into()),
        ..PlacementState::default()
    };
    assert_eq!(switch_label(&cloud, false), "☁  cloud · asleep");
    let moving = PlacementState {
        moving: Some("moving to cloud".into()),
        ..PlacementState::default()
    };
    assert_eq!(switch_label(&moving, false), "◐ moving to cloud");
    let foreign = PlacementState {
        placement: PlacementView::Cloud,
        owner: Some("Alice".into()),
        ..PlacementState::default()
    };
    assert_eq!(switch_label(&foreign, false), "☁  Alice");
}

#[test]
fn another_users_cloud_agent_is_marked_and_not_moved() {
    let (mut app, mut rx) = app();
    set_placement(
        &mut app,
        PlacementState {
            placement: PlacementView::Cloud,
            owner: Some("Alice".into()),
            ..PlacementState::default()
        },
    );
    app.process_command(UiCommand::SetPlacement {
        agent_id: "bb".into(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            ..PlacementState::default()
        },
    });
    assert_eq!(app.cloud_owner("aa"), Some(Some("Alice")));
    assert_eq!(app.cloud_owner("bb"), Some(None));
    assert_eq!(app.cloud_owner("cc"), None);
    app.handle_command("/local");
    assert!(rx.try_recv().is_err(), "only Alice can bring it back");
    assert!(app
        .notifications
        .current()
        .is_some_and(|(text, _)| text.contains("Placed by Alice")));
}

#[test]
fn cloud_and_local_commands_ask_for_a_move() {
    let (mut app, mut rx) = app();
    app.handle_command("/cloud");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::SetPlacement { agent_id, placement: PlacementView::Cloud }) if agent_id == "aa"
    ));
    app.handle_command("/local");
    assert!(
        rx.try_recv().is_err(),
        "the move just asked for is under way"
    );
    set_placement(&mut app, PlacementState::default());
    app.handle_command("/local");
    assert!(rx.try_recv().is_err(), "already local: nothing to do");
    app.handle_command("/cloud setup");
    assert!(matches!(rx.try_recv(), Ok(UiEvent::CloudSetup)));
    app.handle_command("/cloud replace");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::HostAction { agent_id, action: HostAction::Replace }) if agent_id == "aa"
    ));
}

#[test]
fn account_machine_commands_need_no_agent_and_a_bare_destroy_sends_nothing() {
    use crate::host::CloudMachinesRequest;
    let (mut app, mut rx) = app();
    app.active_agent_id.clear();
    app.handle_command("/cloud machines");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::CloudMachines(CloudMachinesRequest::List))
    ));
    app.handle_command("/cloud destroy-machine aura-vm-x");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::CloudMachines(CloudMachinesRequest::Destroy { name })) if name == "aura-vm-x"
    ));
    assert!(
        app.notifications.current().is_some_and(|(text, kind)| {
            *kind == NotificationType::Success
                && text.starts_with("Asking aura-api to destroy cloud machine aura-vm-x")
        }),
        "says at once that it asked: {:?}",
        app.notifications.current()
    );
    app.handle_command("/cloud destroy-machine");
    assert!(rx.try_recv().is_err(), "no name: only a warning");
    app.handle_command("/cloud destroy");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::HostAction {
            action: HostAction::Destroy,
            ..
        })
    ));
}

#[test]
fn a_move_under_way_is_not_asked_for_again() {
    let (mut app, mut rx) = app();
    set_placement(
        &mut app,
        PlacementState {
            moving: Some("moving to cloud".into()),
            ..PlacementState::default()
        },
    );
    app.handle_command("/cloud");
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_closed_event_queue_reports_failure_on_the_input_frame() {
    let (mut app, rx) = app();
    drop(rx);
    app.request_placement(PlacementView::Cloud);
    assert_eq!(app.placement().moving, None);
    assert!(app
        .notifications
        .current()
        .is_some_and(|(_, kind)| *kind == NotificationType::Error));
}

#[test]
fn clicking_the_switch_shows_the_move_before_the_app_answers() {
    let (mut app, mut rx) = app();
    let row = Rect::new(0, 30, 100, 1);
    app.set_footer_area(row);
    let rect = switch_rect(row, &switch_label(&app.placement(), false)).expect("fits");
    let click = mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, 30);
    assert!(app.click_placement_switch(click));
    assert!(rx.try_recv().is_err(), "the click only opens the menu");
    app.pick_menu_item(MenuItem::RunCloud);
    assert!(app
        .notifications
        .current()
        .is_some_and(|(text, _)| text == "Cloud move queued"));
    assert_eq!(app.placement().placement, PlacementView::Local);
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::SetPlacement {
            placement: PlacementView::Cloud,
            ..
        })
    ));
    assert_eq!(switch_label(&app.placement(), false), "◐ moving to cloud");
    assert!(app.animating(), "the switch turns while it moves");

    // The app could not move it: the switch goes back.
    set_placement(&mut app, PlacementState::default());
    assert_eq!(switch_label(&app.placement(), false), "💻 local");
    assert_eq!(app.switch_sweep(), None, "nothing landed");
}

#[test]
fn the_switch_takes_clicks_and_the_pointer_a_column_either_side() {
    let (mut app, mut rx) = app();
    let row = Rect::new(0, 30, 100, 1);
    app.set_footer_area(row);
    let rect = switch_rect(row, &switch_label(&app.placement(), false)).expect("fits");
    let moved = |column| mouse(MouseEventKind::Moved, column, 30);
    for column in [rect.x - 1, rect.x, rect.right()] {
        app.handle_mouse(moved(column));
        assert_eq!(app.hover(), Some(HoverTarget::PlacementSwitch), "{column}");
        assert!(app.placement_switch_lit());
    }
    app.handle_mouse(moved(rect.x - 2));
    assert_ne!(app.hover(), Some(HoverTarget::PlacementSwitch));
    assert!(!app.placement_switch_lit());
    let press = |column| mouse(MouseEventKind::Down(MouseButton::Left), column, 30);
    assert!(!app.click_placement_switch(press(rect.x - 2)));
    assert!(app.context_menu().is_none());
    assert!(app.click_placement_switch(press(rect.right())));
    assert!(app.context_menu().is_some(), "the placement menu opens");
    assert!(
        rx.try_recv().is_err(),
        "nothing moves until an item is picked"
    );
}

#[test]
fn the_switch_is_not_lit_while_it_moves_or_for_another_users_agent() {
    let (mut app, _rx) = app();
    let row = Rect::new(0, 30, 100, 1);
    let hover = |app: &mut App| {
        app.set_footer_area(row);
        let label = switch_label(&app.placement(), false);
        let rect = switch_rect(row, &label).expect("fits");
        app.handle_mouse(mouse(MouseEventKind::Moved, rect.x, 30));
        assert_eq!(app.hover(), Some(HoverTarget::PlacementSwitch));
        app.placement_switch_lit()
    };
    assert!(hover(&mut app));
    let moving = PlacementState {
        moving: Some("moving to cloud".into()),
        ..PlacementState::default()
    };
    set_placement(&mut app, moving);
    assert!(!hover(&mut app));
    let foreign = PlacementState {
        placement: PlacementView::Cloud,
        owner: Some("Alice".into()),
        ..PlacementState::default()
    };
    set_placement(&mut app, foreign);
    assert!(!hover(&mut app));
}

#[test]
fn a_move_that_lands_sweeps_the_new_label_once() {
    let (mut app, _rx) = app();
    set_placement(
        &mut app,
        PlacementState {
            moving: Some("moving to cloud".into()),
            ..PlacementState::default()
        },
    );
    let cloud = PlacementState {
        placement: PlacementView::Cloud,
        ..PlacementState::default()
    };
    set_placement(&mut app, cloud.clone());
    assert_eq!(app.switch_sweep(), Some(0));
    let frames = crate::animation::shimmer_pass_frames("☁  cloud");
    for _ in 0..frames {
        assert!(app.animating(), "the sweep draws every frame");
        app.tick();
    }
    assert_eq!(app.switch_sweep(), None);
    assert!(!app.animating(), "then the switch rests");

    // An update that only repeats where the agent is sweeps nothing.
    set_placement(&mut app, cloud);
    assert_eq!(app.switch_sweep(), None);
}

/// Draw the app and return the cell where `text` starts.
fn drawn_at(app: &mut App, text: &str) -> (u16, u16) {
    let backend = ratatui::backend::TestBackend::new(120, 30);
    let mut terminal = ratatui::Terminal::new(backend).expect("terminal");
    terminal
        .draw(|frame| crate::render(frame, app, &crate::Theme::cyber()))
        .expect("draw");
    let buffer = terminal.backend().buffer();
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect();
    rows.iter()
        .zip(0..)
        .find_map(|(row, y)| {
            let at = row.find(text)?;
            Some((u16::try_from(row[..at].chars().count()).ok()?, y))
        })
        .unwrap_or_else(|| panic!("{text} is not drawn:\n{}", rows.join("\n")))
}

#[test]
fn a_click_on_a_host_button_works_it() {
    let (mut app, mut rx) = app();
    app.process_command(UiCommand::SetHost(Box::new(HostView {
        agent_id: "aa".into(),
        placement: PlacementView::Cloud,
        actions: vec![HostAction::Pull, HostAction::Sleep],
        ..HostView::default()
    })));
    app.show_side_tab(SidePanelTab::Host);
    let (column, row) = drawn_at(&mut app, " sleep ");
    app.handle_mouse(mouse(MouseEventKind::Moved, column + 2, row));
    assert_eq!(app.hover(), Some(HoverTarget::HostButton(1)));
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        column + 2,
        row,
    ));
    app.handle_mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        column + 2,
        row,
    ));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::HostAction {
            action: HostAction::Sleep,
            ..
        })
    ));
    let past = column + u16::try_from(" sleep ".len()).expect("short") + 1;
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), past, row));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), past, row));
    assert!(rx.try_recv().is_err(), "off the buttons nothing runs");
}

#[test]
fn another_agents_host_view_is_not_shown() {
    let (mut app, _rx) = app();
    app.process_command(UiCommand::SetHost(Box::new(HostView {
        agent_id: "bb".into(),
        ..HostView::default()
    })));
    assert!(app.host_view().is_none());
}

#[test]
fn a_click_on_a_preview_link_opens_it() {
    let (mut app, _rx) = app();
    let url = "https://web-aura-ab.boxd.sh/?aura_preview=0123abcd";
    app.process_command(UiCommand::SetHost(Box::new(HostView {
        agent_id: "aa".into(),
        links: vec![crate::host::HostLink {
            label: "web".into(),
            url: url.into(),
            port: 5173,
            by: None,
        }],
        ..HostView::default()
    })));
    app.handle_command("/links");
    assert_eq!(
        app.side.tab,
        SidePanelTab::Host,
        "/links opens the HOST tab"
    );
    let (column, row) = drawn_at(&mut app, "web-aura");
    app.handle_mouse(mouse(MouseEventKind::Moved, column + 2, row));
    assert_eq!(app.hover(), Some(HoverTarget::HostLink(0)));
    assert!(app.hovers_link(), "a hand over the link");
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        column + 2,
        row,
    ));
    app.handle_mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        column + 2,
        row,
    ));
    assert_eq!(app.opened_links(), [url.to_string()]);
}

#[test]
fn renew_hub_asks_to_renew_the_cloud_hubs_access() {
    let (mut app, mut rx) = app();
    app.handle_command("/cloud renew-hub");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::HostAction { agent_id, action: HostAction::RenewHubAccess }) if agent_id == "aa"
    ));
}
