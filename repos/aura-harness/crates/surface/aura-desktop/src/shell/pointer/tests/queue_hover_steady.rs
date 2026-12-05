//! A hovered row of the queued-messages panel takes the hover fill, and
//! a message its actions at the right end, and nothing else: not one
//! glyph left of where the actions go moves, at any display scale
//! ([`super::hover_glyphs`]). Every kind of entry, a message too long for
//! its row among them, the header and `Show less`.

use super::hover_glyphs::{assert_steady, at_scale, Off, Row, SCALES};
use super::support::{cell_of, click_at, more_label};
use super::*;
use aura_ui::events::QueuedItemView;

/// A message far longer than its row: the row cuts it with `…`.
const LONG: &str = "Long message that runs on well past the width of its row in the \
                    queue panel, so the row has to cut it short with an ellipsis";

/// Columns the actions take at a row's right end, and a column clear of
/// them (`renderer::queue_panel::actions::ACTIONS_WIDTH`, plus one).
const ACTIONS: u16 = 20;

/// A chat with a short message, a long one, a notice and a command
/// queued, and `more` messages after them.
fn queued(more: usize) -> Stage {
    let entry = |id: u64, text: &str, editable: bool| QueuedItemView {
        id,
        text: text.into(),
        editable,
        urgent: false,
    };
    let mut queue = vec![
        entry(1, "Short message", true),
        entry(2, LONG, true),
        entry(3, "Harness notice:\nThe build broke on main", false),
        entry(4, "! cargo test", false),
    ];
    for i in 0..more {
        queue.push(entry(10 + i as u64, &format!("Extra {i}"), true));
    }
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetQueue(queue)]);
    stage.draw();
    stage
}

/// Columns from where `needle` starts to the first one its row's
/// actions take.
fn clear_of_actions(stage: &Stage, needle: &str) -> u16 {
    let at = cell_of(stage, needle).unwrap_or_else(|| panic!("{needle} drawn"));
    let row = stage.shell.shown_row(at.y);
    let border = (usize::from(at.x)..row.len())
        .find(|&x| row[x].symbol() == "│")
        .expect("the right border");
    u16::try_from(border).expect("on screen") - at.x - ACTIONS
}

/// An entry's two rows, its pointer coming from the chat above the
/// panel: on its text, past it, on its detail and on its icon.
fn entry<'a>(stage: &Stage, needle: &'a str) -> Row<'a> {
    Row {
        needle,
        rows: 2,
        cols: clear_of_actions(stage, needle),
        off: Off::Above("QUEUE"),
        on: &[(2, 0), (12, 0), (1, 1), (-2, 0)],
    }
}

#[test]
fn hovering_any_queued_entry_moves_no_glyph_left_of_its_actions() {
    let mut stage = queued(0);
    for scale in SCALES {
        at_scale(&mut stage, scale);
        let what = format!("at {scale}x");
        for needle in [
            "Short message",
            "Long message",
            "The build broke",
            "! cargo test",
        ] {
            let row = entry(&stage, needle);
            assert_steady(&mut stage, row, &what);
        }
        let header = Row {
            needle: "QUEUE",
            rows: 1,
            cols: 30,
            off: Off::Above("QUEUE"),
            on: &[(1, 0), (12, 0)],
        };
        assert_steady(&mut stage, header, &what);
    }
}

#[test]
fn hovering_show_less_moves_no_glyph() {
    let mut stage = queued(4);
    let more = more_label(&stage).expect("+N more");
    let at = cell_of(&stage, &more).expect("drawn");
    click_at(&mut stage, at);
    stage.pass(Duration::from_secs(2));
    stage.draw();
    for scale in SCALES {
        at_scale(&mut stage, scale);
        let less = Row {
            needle: "Show less",
            rows: 1,
            cols: 12,
            off: Off::Cells(0, -1),
            on: &[(1, 0), (12, 0)],
        };
        assert_steady(&mut stage, less, &format!("at {scale}x"));
    }
}
