use super::*;
use std::time::Instant;

fn edge(by: i32, ahead: f32) -> BodyEdge {
    BodyEdge {
        motion: FoldMotion::starting(Instant::now()),
        by,
        ahead,
    }
}

#[test]
fn the_travel_is_how_far_the_last_block_both_frames_show_moved() {
    let shown = [(1, 10.0), (2, 60.0), (3, 110.0)];
    let placed = [(2, 20.0), (3, 70.0), (4, 120.0)];
    let mut travel = None;
    let edge = edge(30, 1.0);
    assert_eq!(travel_of(&mut travel, &shown, edge, (&placed, true)), 40.0);
    assert_eq!(travel, Some((edge.motion, 40.0)), "kept for the fold");
    let later = [(3, 0.0)];
    assert_eq!(
        travel_of(&mut travel, &shown, edge, (&later, true)),
        40.0,
        "measured once a fold"
    );
}

#[test]
fn with_no_block_in_common_only_a_following_chat_goes_with_the_border() {
    let (shown, placed) = ([(1, 10.0)], [(2, 20.0)]);
    let half = edge(30, 0.5);
    assert_eq!(travel_of(&mut None, &shown, half, (&placed, true)), 60.0);
    assert_eq!(travel_of(&mut None, &shown, half, (&placed, false)), 0.0);
}

#[test]
fn a_fold_turned_back_part_way_starts_the_chat_where_it_was_painted() {
    // Painted 12 px back from its place, with a quarter of the way still
    // ahead: the whole way is four times that, and on this first frame
    // the chat is drawn exactly where it was.
    let (shown, placed) = ([(5, 32.0)], [(5, 20.0)]);
    let quarter = edge(-9, 0.25);
    let moved = travel_of(&mut None, &shown, quarter, (&placed, true));
    assert!((moved - 48.0).abs() < 1e-4, "{moved}");
    assert!((moved * quarter.ahead - 12.0).abs() < 1e-4);
    let done = edge(0, 0.0);
    let moved = travel_of(&mut None, &shown, done, (&placed, true));
    assert!((moved - 12.0).abs() < 1e-4, "none ahead: as measured");
}

fn rims(strips: Vec<[i32; 4]>, first_below: usize) -> Rims {
    Rims {
        top: 0.0,
        bottom: 0.0,
        strips,
        first_below,
    }
}

/// A floor under everything: no margin is kept.
const NO_FLOOR: i32 = i32::MAX / 2;

#[test]
fn nothing_under_the_floor_is_open_however_the_edge_moves() {
    let cells = [[0, 10, 100, 90]];
    let rims = rims(vec![[0, 5, 100, 10], [0, 90, 100, 95]], 1);
    let open = open_area(cells.into_iter(), &rims, [0, 10, 100, 90], (0, 80));
    assert_eq!(open, [[0, 10, 100, 80], [0, 5, 100, 10]]);
    let open = open_area(cells.into_iter(), &rims, [0, 10, 100, 90], (20, 80));
    assert_eq!(open, [[0, 10, 100, 90], [0, 5, 100, 10], [0, 90, 100, 100]]);
}

#[test]
fn a_still_edge_opens_the_cells_and_the_rims_as_they_are() {
    let cells = [[0, 10, 100, 90]];
    let rims = rims(vec![[0, 5, 100, 10], [0, 90, 100, 95]], 1);
    let open = open_area(cells.into_iter(), &rims, [0, 10, 100, 90], (0, NO_FLOOR));
    assert_eq!(open, [[0, 10, 100, 90], [0, 5, 100, 10], [0, 90, 100, 95]]);
}

#[test]
fn a_higher_edge_cuts_the_cells_and_takes_the_bottom_rim_up() {
    let cells = [[0, 10, 100, 90]];
    let rims = rims(vec![[0, 5, 100, 10], [0, 90, 100, 95]], 1);
    let open = open_area(cells.into_iter(), &rims, [0, 10, 100, 90], (-30, NO_FLOOR));
    assert_eq!(open, [[0, 10, 100, 60], [0, 5, 100, 10], [0, 60, 100, 65]]);
}

#[test]
fn a_lower_edge_opens_the_body_down_to_it() {
    let cells = [[0, 10, 50, 90], [60, 10, 100, 90]];
    let rims = rims(vec![[0, 90, 100, 95]], 0);
    let open = open_area(cells.into_iter(), &rims, [0, 10, 100, 90], (20, NO_FLOOR));
    assert_eq!(
        open,
        [
            [0, 10, 50, 90],
            [60, 10, 100, 90],
            [0, 90, 100, 110],
            [0, 110, 100, 115]
        ]
    );
}
