//! A popup card's border row painted by the grid's brush: its corner
//! cells take no square background, only their own fill cut to the
//! curve, while the cells between them are filled edge to edge.

use super::*;
use crate::text::TextSystem;
use aura_ui::popup::PopupEdge;

/// Whether a solid quad in `color` covers pixel `(x, y)`.
fn solid_at(quads: &[Quad], color: [u8; 4], (x, y): (i32, i32)) -> bool {
    quads.iter().any(|q| {
        let (w, h) = (i32::try_from(q.w).unwrap(), i32::try_from(q.h).unwrap());
        q.fill == Fill::Solid
            && q.color == color
            && (q.x..q.x + w).contains(&x)
            && (q.y..q.y + h).contains(&y)
    })
}

#[test]
fn a_popups_corner_cells_paint_no_square_background() {
    let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
    let metrics = Metrics::new(14.0);
    let card = TermColor::Rgb(40, 50, 60);
    let edges = [PopupEdge::TopLeft, PopupEdge::Top, PopupEdge::TopRight];
    let cells: Vec<ratatui::buffer::Cell> = edges
        .iter()
        .map(|edge| {
            let mut cell = ratatui::buffer::Cell::default();
            cell.set_symbol(edge.hosted());
            cell.set_style(Style::default().fg(TermColor::Gray).bg(card));
            cell
        })
        .collect();
    let mut text = TextSystem::new();
    let mut out = Layers::default();
    let mut buffer = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 3, 1));
    buffer.content = cells;
    crate::paint::paint_cells(&mut text, (metrics, palette), 0.0, &mut buffer, &mut out);

    let fill = crate::geom::rgba(crate::grid::color(card, palette.bg));
    #[allow(clippy::cast_possible_truncation)]
    let (w, h) = (
        metrics.cell.width.round() as i32,
        metrics.cell.height.round() as i32,
    );
    assert!(
        !solid_at(&out.under, fill, (0, 0)),
        "no square fill at the corner"
    );
    assert!(
        !solid_at(&out.under, fill, (3 * w - 1, 0)),
        "nor at the other"
    );
    assert!(
        solid_at(&out.under, fill, (w + w / 2, h / 2)),
        "the top's cell filled"
    );
    let stamped = out
        .under
        .iter()
        .filter(|q| q.fill == Fill::Mask && q.color == fill)
        .count();
    assert_eq!(stamped, 2, "each corner stamps its own fill");
}
