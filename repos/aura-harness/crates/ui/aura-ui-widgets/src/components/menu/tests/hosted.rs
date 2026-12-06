//! Where a menu goes when the front end paints it by the pixel, as a
//! card taller than its cells.

use super::*;
use layout::card_rows;

#[test]
fn a_card_covers_its_rows_at_the_hosted_pitch_and_the_blank_around_them() {
    // 1 + 1.5 a row, rounded up.
    assert_eq!(card_rows(1), 3);
    assert_eq!(card_rows(2), 4);
    assert_eq!(card_rows(4), 7);
}

#[test]
fn a_hosted_menu_with_room_opens_below_and_right_of_the_cell_as_any_menu() {
    let items = rows(&["Open", "Archive", "Remove project", "Move to workspace"]);
    let anchor = Position::new(10, 5);
    let hosted = place_hosted_menu(anchor, screen(), &items);
    assert_eq!(hosted, place_menu(anchor, screen(), &items));
    assert_eq!((hosted.x, hosted.y), (10, 6));
}

#[test]
fn a_hosted_card_without_room_below_ends_on_the_top_of_the_cell() {
    let items = rows(&["Open", "Archive", "Remove project", "Move to workspace"]);
    // Six rows of cells fit under row 17 of 24; the card's seven do not.
    let anchor = Position::new(10, 17);
    assert_eq!(place_menu(anchor, screen(), &items).y, 18, "cells fit");
    let hosted = place_hosted_menu(anchor, screen(), &items);
    assert_eq!(hosted.height, 6, "drawn in as many cells");
    assert_eq!(hosted.y + card_rows(4), 17, "the card ends over the cell");
}

#[test]
fn a_one_item_hosted_card_above_the_cell_ends_on_it() {
    let items = rows(&["New group"]);
    let hosted = place_hosted_menu(Position::new(4, 23), screen(), &items);
    assert_eq!(hosted.y + card_rows(1), 23, "{hosted:?}");
}

#[test]
fn a_hosted_menu_at_the_right_edge_moves_left_to_stay_on_screen() {
    let items = rows(&["Open", "Delete"]);
    let hosted = place_hosted_menu(Position::new(79, 3), screen(), &items);
    assert_eq!(hosted.right(), 80, "{hosted:?}");
    assert_eq!(hosted.y, 4, "still below the cell");
}

#[test]
fn a_hosted_menu_on_a_screen_too_short_for_its_card_stays_on_it() {
    let items = rows(&["Open", "Archive", "Remove project", "Move to workspace"]);
    let screen = Rect::new(0, 0, 40, 6);
    let hosted = place_hosted_menu(Position::new(2, 3), screen, &items);
    assert_eq!(hosted, Rect::new(2, 0, hosted.width, 6));
}
