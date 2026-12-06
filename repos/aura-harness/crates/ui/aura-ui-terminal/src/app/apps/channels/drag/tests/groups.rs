//! Dragging across groups in CHANNELS: a group with its channels among
//! the groups, and a channel into, between and out of groups, folded or
//! not; Esc, the search, the highlight, and the layout after a restart.

use super::{channel, channels_app, ids, left};
use crate::app::list_search::SearchList;
use crate::app::{App, ChannelRow, LastSelection};
use crate::events::UiCommand;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// CHANNELS listing `ids`, rows from screen row 4, ten shown, with
/// `groups` made in order, each holding its channels in order.
fn grouped(ids: &[&str], groups: &[(&str, &[&str])]) -> App {
    let mut app = channels_app(ids, 10);
    for (name, members) in groups {
        let id = app.add_channel_group().expect("room for a group");
        assert!(app.rename_channel_group(&id, name));
        for member in *members {
            assert!(app.move_channel_to_group(member, Some(&id)));
        }
    }
    app
}

/// `a` and `b` ungrouped, `c` and `d` in ONE, `e` and `f` in TWO: rows
/// `a` 4, `b` 5, ONE 6, `c` 7, `d` 8, TWO 9, `e` 10, `f` 11.
fn two_groups() -> App {
    let one: &[&str] = &["c", "d"];
    let two: &[&str] = &["e", "f"];
    grouped(
        &["a", "b", "c", "d", "e", "f"],
        &[("one", one), ("two", two)],
    )
}

/// What each row is, as `#a` and `[one]`.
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

fn group_names(app: &App) -> Vec<&str> {
    let groups = app.channel_groups().iter();
    groups.map(|group| group.name.as_str()).collect()
}

fn group_id(app: &App, name: &str) -> String {
    let group = app.channel_groups().iter().find(|g| g.name == name);
    group.map(|g| g.id.clone()).expect("the group")
}

/// The group channel `id` is in, by name.
fn group_of(app: &App, id: &str) -> Option<String> {
    let groups = app.channel_groups().iter();
    let group = groups
        .into_iter()
        .find(|g| g.channels.iter().any(|c| c == id));
    group.map(|g| g.name.clone())
}

/// Move the held pointer from screen row `from` to `to` a row at a time,
/// as a hand does.
fn hold(app: &mut App, from: u16, to: u16) {
    let rows: Vec<u16> = if to >= from {
        (from + 1..=to).collect()
    } else {
        (to..from).rev().collect()
    };
    for row in rows {
        left(app, MouseEventKind::Drag, row);
    }
}

/// Press on screen row `from`, drag to `to` and let go there.
fn drag(app: &mut App, from: u16, to: u16) {
    left(app, MouseEventKind::Down, from);
    hold(app, from, to);
    left(app, MouseEventKind::Up, to);
}

#[test]
fn a_group_moves_down_and_up_with_its_channels() {
    let mut app = two_groups();
    left(&mut app, MouseEventKind::Down, 6);
    hold(&mut app, 6, 9);
    let hit = app.channel_drag_hit().expect("a drag to draw");
    assert_eq!(hit.dragged, 5..8, "ONE's heading and its channels");
    left(&mut app, MouseEventKind::Up, 9);
    assert_eq!(
        shown(&app),
        ["#a", "#b", "[two]", "#e", "#f", "[one]", "#c", "#d"]
    );
    assert_eq!(group_names(&app), ["two", "one"]);
    assert_eq!(group_of(&app, "c").as_deref(), Some("one"), "its channels");

    // Back up, past the ungrouped channels: groups come after them.
    drag(&mut app, 9, 4);
    assert_eq!(
        shown(&app),
        ["#a", "#b", "[one]", "#c", "#d", "[two]", "#e", "#f"]
    );
    assert_eq!(group_names(&app), ["one", "two"]);
    let saved = app.last_selection().channel_groups;
    assert_eq!(
        saved.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
        ["one", "two"]
    );
}

#[test]
fn a_click_on_a_heading_folds_it_and_a_folded_group_moves_as_one_row() {
    let mut app = two_groups();
    drag(&mut app, 6, 6);
    assert_eq!(shown(&app), ["#a", "#b", "[one]", "[two]", "#e", "#f"]);
    // Over TWO's heading and `e` ONE would land above the pointer: it
    // moves only once the pointer is on TWO's last row.
    left(&mut app, MouseEventKind::Down, 6);
    hold(&mut app, 6, 8);
    assert_eq!(group_names(&app), ["one", "two"], "not yet");
    hold(&mut app, 8, 9);
    assert_eq!(app.channel_drag_hit().map(|hit| hit.dragged), Some(5..6));
    left(&mut app, MouseEventKind::Up, 9);
    assert_eq!(shown(&app), ["#a", "#b", "[two]", "#e", "#f", "[one]"]);
    let one = group_id(&app, "one");
    assert_eq!(app.channel_group(&one).map(|g| g.folded), Some(true));
}

#[test]
fn a_channel_moves_into_a_group_over_its_heading_and_onto_its_channels() {
    let mut app = two_groups();
    left(&mut app, MouseEventKind::Down, 4);
    hold(&mut app, 4, 6);
    assert_eq!(
        shown(&app)[..4],
        ["#b", "[one]", "#a", "#c"],
        "first in ONE, over its heading from above"
    );
    hold(&mut app, 6, 7);
    left(&mut app, MouseEventKind::Up, 7);
    assert_eq!(
        shown(&app),
        ["#b", "[one]", "#c", "#a", "#d", "[two]", "#e", "#f"]
    );
    assert_eq!(group_of(&app, "a").as_deref(), Some("one"));
    assert_eq!(app.channel_order(), ["b", "c", "a", "d", "e", "f"]);
}

#[test]
fn a_channel_moves_between_groups_and_within_one() {
    let mut app = two_groups();
    drag(&mut app, 7, 10);
    assert_eq!(
        shown(&app),
        ["#a", "#b", "[one]", "#d", "[two]", "#e", "#c", "#f"]
    );
    assert_eq!(group_of(&app, "c").as_deref(), Some("two"));
    // Within TWO: `f` up over `c` and `e`.
    drag(&mut app, 11, 9);
    assert_eq!(
        shown(&app),
        ["#a", "#b", "[one]", "#d", "[two]", "#f", "#e", "#c"]
    );
    // Back into ONE over TWO's heading from below: last in ONE.
    drag(&mut app, 11, 8);
    assert_eq!(
        shown(&app),
        ["#a", "#b", "[one]", "#d", "#c", "[two]", "#f", "#e"]
    );
    assert_eq!(group_of(&app, "c").as_deref(), Some("one"));
}

#[test]
fn a_channel_leaves_a_group_onto_an_ungrouped_channel() {
    let mut app = two_groups();
    drag(&mut app, 8, 5);
    assert_eq!(
        shown(&app),
        ["#a", "#d", "#b", "[one]", "#c", "[two]", "#e", "#f"]
    );
    assert_eq!(group_of(&app, "d"), None);
    assert_eq!(app.channel_groups()[0].channels, ["c"]);
}

#[test]
fn with_no_ungrouped_channel_one_leaves_the_first_group_over_its_heading() {
    let one: &[&str] = &["a", "b"];
    let two: &[&str] = &["c"];
    let three: &[&str] = &[];
    let mut app = grouped(
        &["a", "b", "c"],
        &[("one", one), ("two", two), ("three", three)],
    );
    assert_eq!(shown(&app), ["[one]", "#a", "#b", "[two]", "#c", "[three]"]);
    drag(&mut app, 5, 4);
    assert_eq!(group_of(&app, "a"), None, "out over ONE's heading");
    // `c` into the empty THREE, then back up over its heading into TWO.
    drag(&mut app, 8, 9);
    assert_eq!(shown(&app), ["#a", "[one]", "#b", "[two]", "[three]", "#c"]);
    assert_eq!(group_of(&app, "c").as_deref(), Some("three"));
    drag(&mut app, 9, 8);
    assert_eq!(shown(&app), ["#a", "[one]", "#b", "[two]", "#c", "[three]"]);
    assert_eq!(group_of(&app, "c").as_deref(), Some("two"));
}

#[test]
fn a_folded_group_opens_for_a_channel_dropped_on_it_and_is_passed_from_below() {
    let mut app = two_groups();
    let one = group_id(&app, "one");
    app.toggle_channel_group(&one);
    assert_eq!(shown(&app), ["#a", "#b", "[one]", "[two]", "#e", "#f"]);
    drag(&mut app, 5, 6);
    assert_eq!(app.channel_group(&one).map(|g| g.folded), Some(false));
    assert_eq!(group_of(&app, "b").as_deref(), Some("one"));
    assert_eq!(shown(&app)[..3], ["#a", "[one]", "#b"]);

    app.toggle_channel_group(&one);
    assert_eq!(shown(&app), ["#a", "[one]", "[two]", "#e", "#f"]);
    // `e` up over TWO's heading would go into the folded ONE, out of
    // sight: it stays; on over ONE's heading it leaves for the top.
    left(&mut app, MouseEventKind::Down, 7);
    hold(&mut app, 7, 6);
    assert_eq!(group_of(&app, "e").as_deref(), Some("two"), "stays");
    hold(&mut app, 6, 5);
    left(&mut app, MouseEventKind::Up, 5);
    assert_eq!(group_of(&app, "e"), None);
    assert_eq!(shown(&app), ["#a", "#e", "[one]", "[two]", "#f"]);
}

#[test]
fn esc_puts_back_the_order_and_the_groups() {
    let mut app = two_groups();
    let (rows, groups, order) = (
        shown(&app),
        app.channel_groups().to_vec(),
        app.channel_order().to_vec(),
    );
    left(&mut app, MouseEventKind::Down, 4);
    hold(&mut app, 4, 10);
    assert_eq!(group_of(&app, "a").as_deref(), Some("two"));
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::empty()));
    assert_eq!(shown(&app), rows);
    assert_eq!(app.channel_groups(), groups.as_slice());
    left(&mut app, MouseEventKind::Up, 10);
    assert_eq!(app.channel_order(), order.as_slice(), "nothing saved");

    left(&mut app, MouseEventKind::Down, 6);
    hold(&mut app, 6, 11);
    assert_eq!(group_names(&app), ["two", "one"]);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::empty()));
    left(&mut app, MouseEventKind::Up, 11);
    assert_eq!(shown(&app), rows);
}

#[test]
fn the_highlight_and_the_open_channel_stay_on_their_channel() {
    let mut app = two_groups();
    let open = app.open_channel().map(|c| c.id.clone());
    app.select_channel_row(6);
    drag(&mut app, 6, 9);
    assert_eq!(group_names(&app), ["two", "one"]);
    assert_eq!(app.selected_channel(), 3, "`e`, under TWO now first");
    assert_eq!(app.open_channel().map(|c| c.id.clone()), open);
    // A channel dragged into a group: still lit, the open one unmoved.
    drag(&mut app, 7, 8);
    assert_eq!(app.selected_channel(), 4, "`e`, after `f`");
    assert_eq!(app.open_channel().map(|c| c.id.clone()), open);
    let row = |app: &App, id: &str| {
        let rows = shown(app);
        rows.iter().position(|row| *row == format!("#{id}"))
    };
    let open = open.expect("a channel opens with the tab");
    assert_eq!(app.open_channel_row(), row(&app, &open));
}

#[test]
fn nothing_moves_while_the_search_filters() {
    let one: &[&str] = &["xc"];
    let mut app = grouped(&["xa", "xb", "xc"], &[("one", one)]);
    app.set_list_search(SearchList::Channels, "x");
    assert_eq!(shown(&app), ["#xa", "#xb", "[one]", "#xc"]);
    drag(&mut app, 4, 7);
    drag(&mut app, 6, 4);
    assert_eq!(shown(&app), ["#xa", "#xb", "[one]", "#xc"]);
    assert_eq!(ids(&app), ["xa", "xb", "xc"]);
}

#[test]
fn every_step_of_a_drag_tells_the_front_end_to_draw() {
    let mut app = two_groups();
    let step = |app: &mut App, row: u16| {
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: 5,
            row,
            modifiers: KeyModifiers::empty(),
        })
    };
    left(&mut app, MouseEventKind::Down, 6);
    assert!(step(&mut app, 7), "the drag starts");
    assert!(step(&mut app, 9), "ONE moves under TWO");
    assert!(!step(&mut app, 9), "a still pointer changes nothing");
    left(&mut app, MouseEventKind::Up, 9);
    left(&mut app, MouseEventKind::Down, 4);
    step(&mut app, 5);
    assert!(step(&mut app, 6), "a channel into TWO");
}

#[test]
fn the_groups_and_the_order_look_the_same_after_a_restart() {
    let mut app = two_groups();
    drag(&mut app, 6, 9);
    drag(&mut app, 4, 7);
    let rows = ["#b", "[two]", "#e", "#a", "#f", "[one]", "#c", "#d"];
    assert_eq!(shown(&app), rows);

    let dir = tempfile::tempdir().expect("temp dir");
    let path = LastSelection::file_in(dir.path());
    app.last_selection()
        .save(&path)
        .expect("temp dir is writable");

    // The next run: the session lists them its own way, with one more.
    let mut next = App::new();
    next.restore_selection(LastSelection::load(&path));
    let listed = ["f", "e", "d", "c", "new", "b", "a"].map(channel).to_vec();
    next.process_command(UiCommand::SetChannels(listed));
    assert_eq!(
        shown(&next),
        ["#b", "#new", "[two]", "#e", "#a", "#f", "[one]", "#c", "#d"]
    );
    assert_eq!(group_names(&next), ["two", "one"]);
}
