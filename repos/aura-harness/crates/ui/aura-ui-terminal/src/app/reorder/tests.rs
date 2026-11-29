use super::*;

#[test]
fn a_press_is_a_drag_only_once_the_pointer_leaves_its_row() {
    let mut press = ReorderPress::new("c1", 5, Vec::new());
    assert!(!press.step(5), "still on its row: a click");
    assert!(!press.moved);
    assert!(press.step(6), "the next row: a drag");
    assert!(press.step(5), "and it stays one back on its row");
    assert_eq!(press.pointer, 5);
    press.swapped(Some(true));
    press.swapped(None);
    assert_eq!(press.swapped_down, Some(true), "no move keeps the last way");
}

#[test]
fn the_edge_step_scrolls_a_row_per_row_past_the_edge_up_to_three() {
    let view = Rect::new(0, 10, 20, 5);
    let most = EDGE_SCROLL_MOST;
    assert_eq!(edge_step(view, 10, most), 0);
    assert_eq!(edge_step(view, 14, most), 0, "the last row is inside");
    assert_eq!(edge_step(view, 9, most), -1);
    assert_eq!(edge_step(view, 15, most), 1);
    assert_eq!(edge_step(view, 17, most), 3);
    assert_eq!(edge_step(view, 40, most), 3);
    assert_eq!(edge_step(view, 0, most), -3);
    // A text selection's larger cap: the same rule, further.
    assert_eq!(edge_step(view, 40, 8), 8);
    assert_eq!(edge_step(view, 5, 8), -5);
    assert_eq!(edge_step(view, 0, 8), -8);
}

#[test]
fn the_drop_edge_is_past_the_target_then_between_the_rows_passed() {
    let dragged = 2..4;
    assert_eq!(drop_edge(None, &dragged, Some(&(5..7))), Some(7), "below");
    assert_eq!(drop_edge(None, &dragged, Some(&(0..2))), Some(0), "above");
    assert_eq!(drop_edge(Some(true), &dragged, Some(&dragged)), Some(2));
    assert_eq!(drop_edge(Some(false), &dragged, Some(&dragged)), Some(4));
    assert_eq!(
        drop_edge(None, &dragged, Some(&dragged)),
        None,
        "not moved yet"
    );
    assert_eq!(drop_edge(Some(true), &dragged, None), None);
}

#[test]
fn ordering_by_a_saved_order_puts_the_unknown_last_as_they_came() {
    let mut items = vec!["n2", "c", "n1", "a", "b"];
    let order: Vec<String> = ["a", "gone", "b", "c"].map(String::from).to_vec();
    order_by(&mut items, &order, |item| item);
    assert_eq!(items, ["a", "b", "c", "n2", "n1"]);
    let mut none: Vec<&str> = vec!["x", "y"];
    order_by(&mut none, &[], |item| item);
    assert_eq!(none, ["x", "y"], "no order keeps the list as it came");
}
