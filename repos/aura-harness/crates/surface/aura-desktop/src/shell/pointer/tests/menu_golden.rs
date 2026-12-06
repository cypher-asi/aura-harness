//! The right-click menu's card as the window paints it, pinned in pixel
//! goldens (`crate::golden`): a channel's menu at rest, the pointer on
//! its "Move to group" row with the submenu open beside it, and the
//! chat's text menu, whose Copy does nothing with nothing selected. Recorded before
//! batch 8 of the zui migration (`repos/zui/docs/design.md` §7) moved
//! `paint/menu_card.rs` onto zui; each golden holds the cards and a few
//! pixels round them, so the clock and the other panes stay out.

use super::popups::{chatting, item_point, plain_point};
use super::support::{cell_of, cell_point};
use super::todo_rows_open_agent::channel_with_todos;
use super::*;
use crate::golden::check_crop;

/// Pixels kept round the cards.
const MARGIN: f32 = 6.0;

/// The window's pixels round every menu card painted, against golden
/// `name`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn check_cards(stage: &mut Stage, name: &str) {
    stage.shell.dirty = true;
    let pixels = stage.pixels();
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    let cards = (stage.shell.painter.overlay()).menu_cards(origin, cell, area.height);
    assert!(!cards.is_empty(), "{name}: a menu is painted");
    let [left, top, right, bottom] = cards.iter().fold(
        [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
        |[l, t, r, b], (_, [left, top, right, bottom])| {
            [
                l.min(*left),
                t.min(top + bar),
                r.max(*right),
                b.max(bottom + bar),
            ]
        },
    );
    let edge = |at: f32| (at.max(0.0)) as u32;
    let part = [
        edge(left - MARGIN),
        edge(top - MARGIN),
        edge(right + MARGIN),
        edge(bottom + MARGIN),
    ];
    let page = (
        stage.shell.window.width as u32,
        stage.shell.window.height as u32,
    );
    check_crop(name, page, &pixels, part);
}

fn right_click(stage: &mut Stage, at: Point) {
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
}

#[test]
fn a_channels_menu_and_its_submenu_look_as_ever() {
    let mut stage = channel_with_todos();
    let cell = cell_of(&stage, "zode").expect("the channel is listed");
    let at = cell_point(&stage, cell.x, cell.y);
    right_click(&mut stage, at);
    check_cards(&mut stage, "menu-rest");

    let row = cell_of(&stage, "Move to group").expect("the menu is drawn");
    let at = item_point(&stage, row.x + 1, row.y);
    stage.shell.pointer_moved(at);
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.overlay().areas().count(), 2, "the submenu opened");
    check_cards(&mut stage, "menu-submenu");
}

#[test]
fn the_text_menus_row_that_does_nothing_looks_as_ever() {
    let mut stage = chatting();
    let tui = &stage.shell.tabs.front().tui;
    let body = tui.chat_view().expect("the window draws the chat").body;
    let at = plain_point(&stage, body.x + 6, body.y + body.height / 3);
    right_click(&mut stage, at);
    check_cards(&mut stage, "menu-disabled");
}
