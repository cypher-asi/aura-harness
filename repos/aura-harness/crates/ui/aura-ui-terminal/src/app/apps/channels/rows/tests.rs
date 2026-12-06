//! CHANNELS laid out in groups: the rows, the pointer on them, folding,
//! and drags across sections (more in `drag::tests::groups`).

use super::ChannelRow;
use crate::app::{AgentsTab, App, HoverTarget, PaneTab};
use crate::events::{ChannelSummary, UiCommand};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

fn channel(id: &str) -> ChannelSummary {
    ChannelSummary {
        id: id.to_string(),
        slug: id.to_string(),
        coordinator_id: format!("co-{id}"),
        ..ChannelSummary::default()
    }
}

/// CHANNELS listing `a` to `d`, `b` and `d` in a group `work`, its rows
/// from screen row 4: `a` 4, `c` 5, WORK 6, `b` 7, `d` 8.
fn grouped_app() -> (App, String) {
    let mut app = App::new();
    let channels = ["a", "b", "c", "d"].map(channel).to_vec();
    app.process_command(UiCommand::SetChannels(channels));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    app.set_panel_areas(crate::app::PanelAreas {
        swarm: Some(Rect::new(0, 3, 20, 13)),
        chat: Some(Rect::new(20, 3, 60, 13)),
        ..crate::app::PanelAreas::default()
    });
    app.set_channel_rows_area(Rect::new(1, 4, 18, 10));
    app.set_new_channel_area(Rect::new(1, 14, 18, 1));
    let id = app.add_channel_group().expect("room for a group");
    assert!(app.rename_channel_group(&id, "work"));
    assert!(app.move_channel_to_group("b", Some(&id)));
    assert!(app.move_channel_to_group("d", Some(&id)));
    (app, id)
}

fn left(app: &mut App, kind: fn(MouseButton) -> MouseEventKind, row: u16) {
    app.handle_mouse(MouseEvent {
        kind: kind(MouseButton::Left),
        column: 5,
        row,
        modifiers: KeyModifiers::empty(),
    });
}

fn click(app: &mut App, row: u16) {
    left(app, MouseEventKind::Down, row);
    left(app, MouseEventKind::Up, row);
}

fn ids(app: &App) -> Vec<&str> {
    app.channels().iter().map(|c| c.id.as_str()).collect()
}

/// What each row is, as `#a` and `[work]`.
fn shown(app: &App) -> Vec<String> {
    app.channel_rows()
        .iter()
        .map(|row| match row {
            ChannelRow::Channel(index) => format!("#{}", app.channels()[*index].id),
            ChannelRow::Group(id) => format!("[{}]", app.channel_group(id).unwrap().name),
            ChannelRow::Setup(at) => format!("({})", app.channel_setups()[*at].slug),
        })
        .collect()
}

#[test]
fn without_groups_the_rows_are_the_channels() {
    let mut app = App::new();
    let channels = ["a", "b"].map(channel).to_vec();
    app.process_command(UiCommand::SetChannels(channels));
    assert_eq!(
        app.channel_rows(),
        [ChannelRow::Channel(0), ChannelRow::Channel(1)]
    );
}

#[test]
fn ungrouped_channels_come_first_then_each_group_with_no_gap_after_a_section() {
    let (mut app, _) = grouped_app();
    assert_eq!(shown(&app), ["#a", "#c", "[work]", "#b", "#d"]);
    let other = app.add_channel_group().expect("room");
    assert_eq!(
        shown(&app),
        ["#a", "#c", "[work]", "#b", "#d", "[New group]"],
        "the next heading right under the last channel"
    );
    assert!(app.move_channel_to_group("a", Some(&other)));
    assert!(app.move_channel_to_group("c", Some(&other)));
    assert_eq!(
        shown(&app),
        ["[work]", "#b", "#d", "[New group]", "#a", "#c"]
    );
}

#[test]
fn a_channel_moved_into_a_group_goes_last_in_it() {
    let (mut app, id) = grouped_app();
    assert!(app.move_channel_to_group("a", Some(&id)));
    assert_eq!(shown(&app), ["#c", "[work]", "#b", "#d", "#a"]);
    assert!(app.move_channel_to_group("a", None));
    assert_eq!(shown(&app), ["#c", "#a", "[work]", "#b", "#d"]);
}

#[test]
fn a_click_on_a_heading_folds_and_opens_its_group() {
    let (mut app, id) = grouped_app();
    click(&mut app, 6);
    assert_eq!(shown(&app), ["#a", "#c", "[work]"]);
    assert_eq!(app.channel_group(&id).map(|g| g.folded), Some(true));
    click(&mut app, 6);
    assert_eq!(shown(&app), ["#a", "#c", "[work]", "#b", "#d"]);
}

#[test]
fn the_pointer_finds_rows_and_past_them_does_nothing() {
    let (mut app, _) = grouped_app();
    assert_eq!(app.channel_row_at(5, 6), Some(2));
    assert_eq!(app.channel_row_at(5, 14), Some(5), "+ New channel");
    assert_eq!(app.channel_row_at(5, 10), None, "past the rows");
    assert_eq!(
        app.hovered_agents_panel(5, 6),
        Some(HoverTarget::ChannelRow(2))
    );
    let open = app.open_channel().map(|c| c.id.clone());
    click(&mut app, 10);
    assert_eq!(app.open_channel().map(|c| c.id.clone()), open);
    assert_eq!(shown(&app).len(), 5, "nothing folded");
    click(&mut app, 7);
    assert_eq!(app.open_channel().map(|c| c.id.as_str()), Some("b"));
    assert_eq!(app.open_channel_row(), Some(3));
}

#[test]
fn a_drag_crosses_sections_and_a_heading_is_a_handle() {
    let (mut app, id) = grouped_app();
    left(&mut app, MouseEventKind::Down, 7);
    left(&mut app, MouseEventKind::Drag, 8);
    assert_eq!(ids(&app), ["a", "c", "d", "b"], "within the group");
    left(&mut app, MouseEventKind::Drag, 4);
    left(&mut app, MouseEventKind::Up, 4);
    assert_eq!(shown(&app), ["#b", "#a", "#c", "[work]", "#d"], "out of it");
    assert_eq!(app.channel_groups()[0].channels, ["d"]);
    // WORK's heading, on row 7 now, dragged over the ungrouped rows: it
    // is the only group, so nothing moves and it does not fold either.
    left(&mut app, MouseEventKind::Down, 7);
    left(&mut app, MouseEventKind::Drag, 4);
    left(&mut app, MouseEventKind::Up, 4);
    assert_eq!(shown(&app), ["#b", "#a", "#c", "[work]", "#d"]);
    assert_eq!(app.channel_group(&id).map(|g| g.folded), Some(false));
}

#[test]
fn the_highlight_stays_on_its_channel_as_the_rows_move() {
    let (mut app, id) = grouped_app();
    click(&mut app, 8);
    assert_eq!(app.selected_channel(), 4);
    app.toggle_channel_group(&id);
    assert_eq!(app.selected_channel(), 2, "on the folded heading");
    app.toggle_channel_group(&id);
    assert!(app.remove_channel_group(&id));
    assert_eq!(shown(&app), ["#a", "#c", "#b", "#d"], "ungrouped, in place");
}

#[test]
fn a_group_counts_its_listed_channels_folded_or_not() {
    let (mut app, id) = grouped_app();
    assert_eq!(app.channel_group_count(&id), 2);
    app.toggle_channel_group(&id);
    assert_eq!(app.channel_group_count(&id), 2, "folded, it still counts");
    // `d` archived: no longer listed, so no longer counted.
    let listed = ["a", "b", "c"].map(channel).to_vec();
    app.process_command(UiCommand::SetChannels(listed));
    assert_eq!(app.channel_group_count(&id), 1);
    assert_eq!(app.channel_group_count("nope"), 0);
}
