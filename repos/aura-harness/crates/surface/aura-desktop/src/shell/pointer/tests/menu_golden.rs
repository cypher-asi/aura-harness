//! The right-click menu's card as the window paints it, pinned in pixel
//! goldens (`crate::golden`): a channel's menu at rest, the pointer on
//! its "Move to group" row with the submenu open beside it, and the
//! chat's text menu on a message, Reply over a Copy that does nothing
//! with nothing selected (re-recorded when Reply joined it). Recorded before
//! batch 8 of the zui migration (`repos/zui/docs/design.md` §7) moved
//! `paint/menu_card.rs` onto zui; each golden holds only the cards'
//! own pixels, so nothing under them or elsewhere in the window is part
//! of it.

use super::popups::{chatting, item_point, plain_point};
use super::support::{cell_of, cell_point, row_of};
use super::todo_rows_open_agent::channel_with_todos;
use super::*;
use crate::golden::check_crop;

/// Pixels from each corner of a card, across and down, left out of the
/// golden: a rounded corner shows what is under the card there.
const CORNER: u32 = 4;

/// The window's pixels of every menu card painted, against golden
/// `name`: cut to the cards, every pixel off them and in their rounded
/// corners blanked, so what is under them (the chat, the lists) is no
/// part of it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn check_cards(stage: &mut Stage, name: &str) {
    stage.shell.dirty = true;
    let mut pixels = stage.pixels();
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    let cards: Vec<[u32; 4]> = (stage.shell.painter.overlay())
        .menu_cards(origin, cell, area.height)
        .iter()
        .map(|(_, [left, top, right, bottom])| {
            [*left, top + bar, *right, bottom + bar].map(|at| at.max(0.0).round() as u32)
        })
        .collect();
    assert!(!cards.is_empty(), "{name}: a menu is painted");
    let width = stage.shell.window.width as u32;
    let height = stage.shell.window.height as u32;
    for (index, pixel) in pixels.chunks_mut(4).enumerate() {
        let (x, y) = (index as u32 % width, index as u32 / width);
        if !cards.iter().any(|card| on_card(*card, (x, y))) {
            pixel.copy_from_slice(&[0, 0, 0, 0]);
        }
    }
    let part = cards
        .iter()
        .fold([u32::MAX, u32::MAX, 0, 0], |[l, t, r, b], card| {
            [
                l.min(card[0]),
                t.min(card[1]),
                r.max(card[2]),
                b.max(card[3]),
            ]
        });
    check_crop(name, (width, height), &pixels, part);
}

/// Whether `(x, y)` is on `card`, and not in one of its corners.
fn on_card([left, top, right, bottom]: [u32; 4], (x, y): (u32, u32)) -> bool {
    let inside = (left..right).contains(&x) && (top..bottom).contains(&y);
    let near_side = x < left + CORNER || x + CORNER >= right;
    let near_end = y < top + CORNER || y + CORNER >= bottom;
    inside && !(near_side && near_end)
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
    let menu = stage.shell.text();
    let (reply, copy) = (row_of(&stage, " Reply "), row_of(&stage, " Copy "));
    assert_eq!(copy, reply + 1, "Reply over the greyed Copy:\n{menu}");
    check_cards(&mut stage, "menu-disabled");
}
