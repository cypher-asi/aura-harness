//! Dragging in CHANNELS by the pixel: a channel into a group and a group
//! below another, each step drawn as it goes and the result saved with
//! the window's selection.

use super::taller_rows::{first_band, low_on};
use super::*;
use aura_ui::events::ChannelSummary;
use aura_ui_terminal::AgentsTab;

/// CHANNELS on screen listing `ids`, with `groups` made in order, each
/// holding its channels, drawn.
fn channels(stage: &mut Stage, ids: &[&str], groups: &[(&str, &[&str])]) {
    let listed = ids
        .iter()
        .map(|id| ChannelSummary {
            id: (*id).to_string(),
            slug: (*id).to_string(),
            coordinator_id: format!("co-{id}"),
            ..ChannelSummary::default()
        })
        .collect();
    stage.shell.commands([UiCommand::SetChannels(listed)]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    for (name, members) in groups {
        let id = tui.add_channel_group().expect("room for a group");
        assert!(tui.rename_channel_group(&id, name));
        for member in *members {
            assert!(tui.move_channel_to_group(member, Some(&id)));
        }
    }
    stage.draw();
}

/// Press on row `from` of the list's band, move a row at a time to `to`,
/// each step drawn, and let go there. The step that starts the drag and
/// the last, which moves what is dragged there, each ask for a frame.
fn drag_rows(stage: &mut Stage, from: u16, to: u16) {
    let band = first_band(stage);
    stage.shell.pointer_moved(low_on(stage, &band, from));
    stage.shell.button(MouseButton::Left, true, stage.now);
    let mut asked = Vec::new();
    for k in from + 1..=to {
        stage.shell.dirty = false;
        stage.shell.pointer_moved(low_on(stage, &band, k));
        asked.push(stage.shell.dirty());
        stage.draw();
    }
    assert_eq!(asked.first(), Some(&true), "the drag starts: {asked:?}");
    assert_eq!(asked.last(), Some(&true), "it moves: {asked:?}");
    assert!(stage.shell.tabs.front().tui.list_dragging());
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
}

#[test]
fn a_channel_dragged_by_pixels_drops_into_a_group_and_is_saved() {
    let mut stage = stage();
    let one: &[&str] = &["c", "d"];
    channels(&mut stage, &["a", "b", "c", "d"], &[("one", one)]);
    // The band's row 0 is the search row: `a` 1, `b` 2, ONE 3, `c` 4.
    drag_rows(&mut stage, 1, 4);
    let saved = stage.shell.tabs.last_selection();
    assert_eq!(saved.channel_groups[0].channels, ["c", "d", "a"]);
    assert_eq!(saved.channel_order, ["b", "c", "a", "d"], "after `c`");
}

#[test]
fn a_group_dragged_by_its_heading_goes_below_the_next_and_is_saved() {
    let mut stage = stage();
    let one: &[&str] = &["b", "c"];
    let two: &[&str] = &["d", "e"];
    channels(
        &mut stage,
        &["a", "b", "c", "d", "e"],
        &[("one", one), ("two", two)],
    );
    // `a` 1, ONE 2, `b` 3, `c` 4, TWO 5.
    drag_rows(&mut stage, 2, 5);
    let saved = stage.shell.tabs.last_selection();
    let names: Vec<&str> = saved
        .channel_groups
        .iter()
        .map(|g| g.name.as_str())
        .collect();
    assert_eq!(names, ["two", "one"]);
    assert!(
        saved.channel_groups.iter().all(|group| !group.folded),
        "a drag folds nothing"
    );
    assert_eq!(
        saved.channel_groups[1].channels,
        ["b", "c"],
        "they go along"
    );
}
