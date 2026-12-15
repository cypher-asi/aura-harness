//! The context ring, drawn over the blank cells the terminal UI keeps for
//! it at the right end of the footer: the same arc the glyph atlas
//! sketches for an exact share, and the share beside it, lit while the
//! pointer is on it or its card.
//!
//! The card itself is the terminal UI's, the CONTEXT panel's own lines in
//! a popup in the grid, which the window paints with the other popups
//! (`paint::overlay`).

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

use crate::geom::{Point, Rectangle};
use crate::grid::{Metrics, Palette};
use crate::scene::Layers;
use crate::shapes;
use crate::text::{Align, Face, Label, Shaping, TextSystem};
use aura_ui_terminal::ContextIndicator;

/// Draw `indicator` over the grid whose top-left is `grid`: the ring and
/// the share on its cells, on the lit button while it is hovered.
pub(crate) fn paint(
    indicator: &ContextIndicator,
    text: &mut TextSystem,
    metrics: Metrics,
    grid: Point,
    palette: Palette,
    out: &mut Layers,
) {
    let cell = metrics.cell;
    let area = indicator.area;
    let at = Point::new(
        grid.x + f32::from(area.x) * cell.width,
        grid.y + f32::from(area.y) * cell.height,
    );
    if indicator.hovered {
        // Lit as the placement switch beside it and the icon buttons: a
        // column either side, their box's height and corners.
        let right = at.x + f32::from(area.width) * cell.width;
        let padded = (at.x - cell.width, right + cell.width);
        let lit = shapes::icon::text_button_box(&metrics, padded, at.y);
        shapes::icon::fill_button(&mut out.under, lit, palette.hover);
    }
    let mut columns = 0.0;
    if let Some(percent) = indicator.percent {
        let ring = Rectangle {
            x: at.x,
            y: at.y,
            width: cell.width,
            height: cell.height,
        };
        let symbol = aura_ui_terminal::ring_symbol(u64::from(percent), true);
        shapes::draw(
            &mut out.over,
            text.atlas_mut(),
            symbol,
            ring,
            indicator.color,
        );
        columns = 2.0;
    }
    let share = Label {
        text: &indicator.share,
        face: Face::mono(false),
        size: metrics.font_size,
        line_height: cell.height,
        shaping: Shaping::Advanced,
        align: Align::Left,
        middle: true,
        color: indicator.color,
        on_row: false,
    };
    let middle = Point::new(at.x + columns * cell.width, at.y + cell.height / 2.0);
    crate::zui_paint::cells::write(text, &mut out.over, (&share, middle), None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::rgba;
    use crate::scene::Fill;
    use ratatui::layout::Rect;

    fn indicator(hovered: bool) -> ContextIndicator {
        ContextIndicator {
            area: Rect::new(10, 4, 5, 1),
            percent: Some(25),
            color: [1, 244, 203, 255],
            share: "25%".to_string(),
            hovered,
        }
    }

    fn painted(hovered: bool) -> Layers {
        let mut layers = Layers::default();
        let mut text = TextSystem::new();
        paint(
            &indicator(hovered),
            &mut text,
            Metrics::new(14.0),
            Point::new(0.0, 0.0),
            Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber")),
            &mut layers,
        );
        layers
    }

    #[test]
    fn the_ring_is_drawn_over_its_cells_and_lit_while_hovered() {
        let plain = painted(false);
        assert!(
            plain.over.iter().any(|quad| quad.fill == Fill::Mask),
            "the ring is a drawn shape"
        );
        assert!(
            plain.under.iter().all(|quad| quad.w < 40),
            "no card: {:?}",
            plain.under
        );

        let hovered = painted(true);
        let lit = hovered.under.first().expect("the ring's fill comes first");
        let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
        let side = crate::shapes::icon::button_side(&Metrics::new(14.0));
        assert_eq!(lit.h as f32, side, "the icon buttons' height: {lit:?}");
        assert_eq!(lit.radius, aura_ui::design::ICON_BUTTON_RADIUS);
        assert_eq!(lit.color, rgba(palette.hover), "the hover fill");
        let metrics = Metrics::new(14.0);
        let cell = metrics.cell;
        // As a grid text button over the ring's five cells on row 4 and a
        // column either side.
        let want = crate::shapes::icon::text_button_box(
            &metrics,
            (9.0 * cell.width, 16.0 * cell.width),
            4.0 * cell.height,
        );
        assert_eq!(
            (lit.x as f32, lit.y as f32, lit.w as f32),
            (want.x, want.y, want.width),
            "a column either side"
        );
        assert!(lit.w as f32 > 7.0 * cell.width, "{lit:?}");
        assert!(
            hovered.under.iter().all(|quad| quad.w < 80),
            "the card is the terminal UI's popup, painted with the others: {:?}",
            hovered.under
        );
    }
}
