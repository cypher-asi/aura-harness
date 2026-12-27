//! The placement menu the footer's switch opens.

use super::tests::{app, mouse, set_placement};
use super::*;
use crate::app::context_menu::{MenuItem, MenuTarget};
use crossterm::event::{MouseButton, MouseEventKind};

/// The footer row the tests draw the switch on.
const ROW: Rect = Rect {
    x: 0,
    y: 30,
    width: 100,
    height: 1,
};

/// A left press on the switch of the agent on screen.
fn click_switch(app: &mut App) -> bool {
    app.set_footer_area(ROW);
    let rect = switch_rect(ROW, &switch_label(&app.placement(), false)).expect("fits");
    app.click_placement_switch(mouse(MouseEventKind::Down(MouseButton::Left), rect.x, 30))
}

/// The open menu's target, items and highlighted item.
fn open_menu(app: &App) -> (MenuTarget, Vec<MenuItem>, MenuItem) {
    let menu = app.context_menu().expect("a menu is open");
    (
        menu.target.clone(),
        menu.items.clone(),
        menu.items[menu.selected],
    )
}

/// What each item of the open menu says beside its label.
fn details(app: &App) -> Vec<&'static str> {
    let menu = app.context_menu().expect("a menu is open");
    menu.items
        .iter()
        .map(|&item| app.menu_detail(menu, item))
        .collect()
}

#[test]
fn a_click_on_a_local_agents_switch_offers_the_cloud_first() {
    let (mut app, mut rx) = app();
    assert!(click_switch(&mut app));
    assert_eq!(
        open_menu(&app),
        (
            MenuTarget::Placement("aa".into()),
            vec![MenuItem::RunLocal, MenuItem::RunCloud],
            MenuItem::RunCloud,
        )
    );
    let menu = app.context_menu().expect("open");
    let labels: Vec<_> = menu
        .items
        .iter()
        .map(|&i| app.menu_label(menu, i))
        .collect();
    assert_eq!(labels, ["Run on this machine", "Run in the cloud"]);
    assert_eq!(details(&app), ["  current", ""]);
    assert!(rx.try_recv().is_err(), "nothing moves yet");
}

#[test]
fn picking_run_on_this_machine_brings_a_cloud_agent_back() {
    let (mut app, mut rx) = app();
    set_placement(
        &mut app,
        PlacementState {
            placement: PlacementView::Cloud,
            ..PlacementState::default()
        },
    );
    assert!(click_switch(&mut app));
    assert_eq!(open_menu(&app).2, MenuItem::RunLocal);
    assert_eq!(details(&app), ["", "  current"]);
    app.pick_menu_item(MenuItem::RunLocal);
    assert!(app.context_menu().is_none(), "picking closes the menu");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::SetPlacement { agent_id, placement: PlacementView::Local }) if agent_id == "aa"
    ));
    assert_eq!(switch_label(&app.placement(), false), "◐ bringing back");
}

#[test]
fn picking_where_the_agent_already_runs_moves_nothing() {
    let (mut app, mut rx) = app();
    assert!(click_switch(&mut app));
    app.pick_menu_item(MenuItem::RunLocal);
    assert!(rx.try_recv().is_err());
    assert!(app
        .notifications
        .current()
        .is_some_and(|(text, _)| text.contains("already runs on this machine")));
}

#[test]
fn cloud_again_retries_only_for_a_coordinator() {
    use crate::events::{ChannelSummary, UiCommand};

    let (mut app, mut rx) = app();
    let cloud = PlacementState {
        placement: PlacementView::Cloud,
        ..PlacementState::default()
    };
    set_placement(&mut app, cloud.clone());
    app.handle_command("/cloud");
    assert!(rx.try_recv().is_err(), "a cloud member has no hub to retry");
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".into(),
        slug: "aura".into(),
        coordinator_id: "aa".into(),
        ..ChannelSummary::default()
    }]));
    for from_menu in [true, false] {
        set_placement(&mut app, cloud.clone());
        if from_menu {
            assert!(click_switch(&mut app));
            app.pick_menu_item(MenuItem::RunCloud);
        } else {
            app.handle_command("/cloud");
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(UiEvent::SetPlacement { agent_id, placement: PlacementView::Cloud }) if agent_id == "aa"
        ));
        assert_eq!(
            app.placement().moving.as_deref(),
            Some("checking cloud hub")
        );
    }
}

#[test]
fn a_second_click_on_the_switch_closes_the_menu() {
    let (mut app, mut rx) = app();
    assert!(click_switch(&mut app));
    let rect = app.host.cloud.switch.expect("the switch is drawn");
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        rect.x + 1,
        30,
    ));
    assert!(app.context_menu().is_none());
    assert!(rx.try_recv().is_err(), "the closing click moves nothing");
}

#[test]
fn a_moving_or_another_users_switch_opens_no_menu() {
    for state in [
        PlacementState {
            moving: Some("moving to cloud".into()),
            ..PlacementState::default()
        },
        PlacementState {
            placement: PlacementView::Cloud,
            owner: Some("Alice".into()),
            ..PlacementState::default()
        },
    ] {
        let (mut app, mut rx) = app();
        set_placement(&mut app, state.clone());
        assert!(click_switch(&mut app), "{state:?}");
        assert!(app.context_menu().is_none(), "{state:?}");
        assert!(rx.try_recv().is_err(), "{state:?}");
        assert!(app.notifications.current().is_some(), "says why: {state:?}");
    }
}

#[test]
fn a_menu_left_open_for_another_agent_moves_nothing() {
    let (mut app, mut rx) = app();
    assert!(click_switch(&mut app));
    app.active_agent_id = "bb".into();
    app.pick_menu_item(MenuItem::RunCloud);
    assert!(rx.try_recv().is_err());
}
