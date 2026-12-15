//! A node dragged on the window's canvas: drawn where the editor holds
//! it, by fractions of a cell, its edge ending there too, and the line it
//! snapped to drawn in the accent.

use super::*;

/// Grab the agent at cell (43, 3) of the open workflow, three cells in
/// from its corner, to the pixel, and move the pointer to `to`, in
/// fractions of a canvas cell.
fn hold_and_move(app: &mut App, to: (f32, f32)) {
    mouse(app, MouseEventKind::Down(MouseButton::Left), (43, 3));
    let area = app.hosted_workflow().expect("hosted").area;
    let screen = |(x, y): (f32, f32)| (f32::from(area.x) + x, f32::from(area.y) + y);
    assert!(app.drag_workflow_node(screen((43.5, 3.5))));
    assert!(app.drag_workflow_node(screen(to)));
}

#[test]
fn a_held_card_and_its_edge_are_drawn_between_cells() {
    let mut app = app();
    // Half a cell right of where it was grabbed.
    hold_and_move(&mut app, (44.0, 3.5));
    let (out, metrics, area) = quads(&app, 1.0);
    let cell = metrics.cell.width;
    let column = |x: f32| (f32::from(area.x) + x) * cell;
    let card = color_of(&out.under, colors().card_fill)
        .iter()
        .map(|q| q.x)
        .filter(|&x| x > column(20.0) as i32)
        .min()
        .expect("the held card");
    assert!(
        (card as f32 - column(40.5)).abs() <= 1.0,
        "the card at {card}, not {}",
        column(40.5)
    );
    // The edge into it ends in the cell before its border, half a cell on.
    let line = crate::shapes::icon::line_width(&metrics);
    let wire_end = solid(&color_of(&out.under, colors().muted))
        .iter()
        .map(|q| i64::from(q.x) + i64::from(q.w))
        .max()
        .expect("the edge");
    let expected = column(39.5 + 0.5).round() - (line / 2.0).floor() + line;
    assert!(
        (wire_end as f32 - expected).abs() <= 1.0,
        "the edge ends at {wire_end}, not {expected}"
    );
}

#[test]
fn a_snapped_card_draws_its_guide_in_the_accent() {
    let mut app = app();
    // Its centre a column short of the ignition's: it snaps under it.
    hold_and_move(&mut app, (6.5, 11.5));
    let editor = app.hosted_workflow().expect("hosted").editor;
    assert_eq!(editor.guides().len(), 1, "{:?}", editor.guides());
    let (out, metrics, area) = quads(&app, 1.0);
    let cell = metrics.cell;
    let x = ((f32::from(area.x) + 14.0) * cell.width).round();
    let height = 13.0 * cell.height;
    let guide = solid(&color_of(&out.under, colors().primary))
        .into_iter()
        .find(|q| (q.x as f32 - x).abs() <= 1.0 && (q.h as f32 - height).abs() <= 2.0);
    assert!(
        guide.is_some(),
        "no guide at {x}, {height} tall: {:?}",
        out.under
    );
}
