use super::*;
use ratatui::buffer::CellDiffOption;

fn drawn(area: Rect, pan: (f32, f32), hosted: bool) -> Viewport {
    let mut viewport = Viewport::at(pan, 1.0);
    viewport.set_view(Some(CanvasView { area, pan }), hosted);
    viewport
}

#[test]
fn zoom_keeps_the_anchor_where_it_is_on_screen() {
    let mut viewport = drawn(Rect::new(0, 0, 40, 10), (0.0, 0.0), true);
    assert!(viewport.zoom_at(2.0, Some((20.0, 6.0))));
    assert_eq!(viewport.zoom(), 2.0);
    assert_eq!(viewport.pan(), (10.0, 3.0));
    assert_eq!(viewport.view().map(|view| view.pan), Some((10.0, 3.0)));

    // Around the middle, and no further than the bounds.
    assert!(viewport.zoom_at(0.01, None));
    assert_eq!(viewport.zoom(), MIN_ZOOM);
    assert!(viewport.zoom_at(100.0, None));
    assert_eq!(viewport.zoom(), MAX_ZOOM);
    assert!(!viewport.zoom_at(2.0, None), "already at the most");
    assert!(!viewport.zoom_at(f32::NAN, None));
}

#[test]
fn a_pan_that_is_not_finite_is_refused() {
    let mut viewport = drawn(Rect::new(0, 0, 40, 10), (1.0, 2.0), false);
    assert!(!viewport.pan_by(f32::INFINITY, 0.0));
    assert!(!viewport.pan_by(0.0, f32::NAN));
    viewport.set_pan((f32::NAN, 0.0));
    assert_eq!(viewport.pan(), (1.0, 2.0));
    assert!(viewport.pan_by(-3.5, 0.25));
    assert_eq!(viewport.pan(), (-2.5, 2.25));
    assert_eq!(viewport.view().map(|view| view.pan), Some((-2.5, 2.25)));
}

#[test]
fn a_screen_cell_maps_to_the_canvas_point_in_its_middle() {
    let viewport = drawn(Rect::new(10, 5, 20, 8), (3.75, -2.0), false);
    assert_eq!(viewport.canvas_at(10, 5), Some((3.5, -1.5)));
    assert_eq!(viewport.canvas_at(14, 7), Some((7.5, 0.5)));
    assert_eq!(viewport.canvas_at(9, 5), None);
    assert_eq!(viewport.canvas_at(30, 5), None);
    assert_eq!(viewport.canvas_at(10, 13), None);
    assert_eq!(Viewport::default().canvas_at(0, 0), None, "never drawn");
}

#[test]
fn center_on_keeps_the_view_on_the_canvas() {
    let mut viewport = drawn(Rect::new(0, 0, 20, 10), (0.0, 0.0), true);
    assert!(viewport.center_on((50.0, 20.0), (100.0, 40.0)));
    assert_eq!(viewport.pan(), (40.0, 15.0));
    assert!(viewport.center_on((95.0, 39.0), (100.0, 40.0)));
    assert_eq!(viewport.pan(), (80.0, 30.0), "clamped to the canvas");
    assert!(!Viewport::default().center_on((1.0, 1.0), (100.0, 40.0)));
}

#[test]
fn a_drag_pans_by_the_cells_the_pointer_went() {
    let mut viewport = Viewport::default();
    assert_eq!(viewport.drag_to(4, 4), None, "no drag under way");
    viewport.start_drag(10, 10);
    assert_eq!(viewport.drag_to(7, 12), Some((3.0, -2.0)));
    assert_eq!(viewport.drag_to(7, 13), Some((0.0, -1.0)));
    assert!(viewport.end_drag());
    assert!(!viewport.end_drag());
}

#[test]
fn hosted_needs_a_view_and_kept_forgets_where_it_was_drawn() {
    let mut viewport = Viewport::default();
    viewport.set_view(None, true);
    assert!(!viewport.is_hosted());
    assert_eq!(viewport.hosted_area(), None);

    let area = Rect::new(2, 1, 6, 3);
    let viewport = drawn(area, (1.5, 0.0), true);
    assert_eq!(viewport.hosted_area(), Some(area));
    let kept = viewport.kept();
    assert_eq!((kept.pan(), kept.zoom()), ((1.5, 0.0), 1.0));
    assert_eq!(kept.view(), None);
    assert!(!kept.is_hosted());
}

#[test]
fn the_marks_left_uncovered_become_the_clip() {
    let area = Rect::new(0, 0, 6, 4);
    let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 5));
    let mut viewport = drawn(area, (0.0, 0.0), true);
    Viewport::mark_hosted(&mut buffer, area);
    // A menu drawn over the middle of the second and third rows.
    for y in 1..3 {
        for x in 2..4 {
            buffer[(x, y)].set_symbol("m");
        }
    }
    viewport.take_marks(&mut buffer);
    assert_eq!(
        viewport.clip(),
        [
            Rect::new(0, 0, 6, 1),
            Rect::new(0, 1, 2, 2),
            Rect::new(4, 1, 2, 2),
            Rect::new(0, 3, 6, 1),
        ]
    );
    assert!(
        (0..4).all(|y| (0..6).all(|x| buffer[(x, y)].diff_option != CellDiffOption::Skip)),
        "the marks come off"
    );

    // A view the front end doesn't draw has no clip.
    let mut viewport = drawn(area, (0.0, 0.0), false);
    Viewport::mark_hosted(&mut buffer, area);
    viewport.take_marks(&mut buffer);
    assert!(viewport.clip().is_empty());
}

#[test]
fn a_wheel_notch_pans_rows_down_and_columns_sideways() {
    use MouseEventKind::{Moved, ScrollDown, ScrollLeft, ScrollRight, ScrollUp};
    let cases = [
        (ScrollUp, false, Some((0.0, -3.0))),
        (ScrollDown, false, Some((0.0, 3.0))),
        (ScrollUp, true, Some((-WHEEL_COLUMNS, 0.0))),
        (ScrollDown, true, Some((WHEEL_COLUMNS, 0.0))),
        (ScrollLeft, false, Some((-WHEEL_COLUMNS, 0.0))),
        (ScrollRight, true, Some((WHEEL_COLUMNS, 0.0))),
        (Moved, false, None),
    ];
    for (kind, sideways, want) in cases {
        assert_eq!(wheel_pan(kind, sideways, 3.0), want, "{kind:?} {sideways}");
    }
}

#[test]
fn cell_runs_merge_rows_of_the_same_run() {
    let area = Rect::new(1, 1, 4, 3);
    // Everything but column 2 of the middle row.
    let runs = cell_runs(area, |x, y| !(x == 2 && y == 2));
    assert_eq!(
        runs,
        [
            Rect::new(1, 1, 4, 1),
            Rect::new(1, 2, 1, 1),
            Rect::new(3, 2, 2, 1),
            Rect::new(1, 3, 4, 1),
        ]
    );
    assert!(cell_runs(area, |_, _| false).is_empty());
    assert_eq!(cell_runs(area, |_, _| true), [area]);
}
