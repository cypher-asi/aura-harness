//! The context ring and the card above it, drawn over the blank cells the
//! terminal UI keeps for them at the right end of the footer.
//!
//! The ring is the same arc the glyph atlas sketches for an exact share.
//! The card is a panel, not a box of terminal characters: how full the
//! window is, a stacked bar and a row per part.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

use crate::geom::{rgba, Point, Rectangle};
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use crate::shapes;
use crate::text::{Align, Face, Family, Label, Shaping, TextSystem};
use aura_ui_terminal::{ContextIndicator, ContextShare};

/// Draw `indicator` over the grid whose top-left is `grid`. The ring and
/// the share land on its cells; the card, while the pointer is on the
/// ring, floats above them.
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
        card(indicator, text, metrics, grid, palette, out);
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
    text.write(&mut out.over, &share, middle);
}

/// The card above the ring: its right edge on the ring's, its bottom a
/// few pixels above the ring's row.
fn card(
    indicator: &ContextIndicator,
    text: &mut TextSystem,
    metrics: Metrics,
    grid: Point,
    palette: Palette,
    out: &mut Layers,
) {
    let cell = metrics.cell;
    let size = metrics.font_size * 0.92;
    let (line, pad) = (size * 1.35, size * 0.7);
    // Title, summary, the bar and the footer, plus one row per part.
    let rows = indicator.parts.iter().filter(|part| part.row).count() + 4;
    let right = grid.x + f32::from(indicator.area.right()) * cell.width;
    let width = (cell.width * 36.0).min(right - grid.x);
    let height = pad * 2.0 + line * rows as f32;
    let x = (right - width).max(grid.x);
    let ring_top = grid.y + f32::from(indicator.area.y) * cell.height;
    let y = (ring_top - height - cell.height * 0.25).max(grid.y);
    let border = rgba(palette.faint);
    out.under
        .extend(Quad::solid(x, y, x + width, y + height, border));
    let fill = rgba(palette.bg.mix(palette.fg, 0.08));
    let (inner_right, inner_bottom) = (x + width - 1.0, y + height - 1.0);
    out.under.extend(Quad::solid(
        x + 1.0,
        y + 1.0,
        inner_right,
        inner_bottom,
        fill,
    ));
    let column = Column {
        left: x + pad,
        edge: x + width - pad,
        size,
        line,
    };
    contents(
        indicator,
        text,
        column,
        (y + pad, y + height - pad),
        palette,
        out,
    );
}

/// The card's text column: from `left` to `edge`, lines `line` tall in
/// the sans face at `size`.
#[derive(Clone, Copy)]
struct Column {
    left: f32,
    edge: f32,
    size: f32,
    line: f32,
}

impl Column {
    /// A line of `text` in `color`, from the left.
    fn label(self, text: &str, color: [u8; 4]) -> Label<'_> {
        Label {
            text,
            face: SANS,
            size: self.size,
            line_height: self.line,
            shaping: Shaping::Advanced,
            align: Align::Left,
            middle: false,
            color,
            on_row: false,
        }
    }
}

/// The title, the summary, the bar and a row per part from `top` down,
/// and the footer resting on `bottom`.
fn contents(
    indicator: &ContextIndicator,
    text: &mut TextSystem,
    column: Column,
    (top, bottom): (f32, f32),
    palette: Palette,
    out: &mut Layers,
) {
    let (fg, muted) = (rgba(palette.fg), rgba(palette.muted));
    let mut y = top;
    let title = column.label("CONTEXT", muted);
    text.write(&mut out.over, &title, Point::new(column.left, y));
    y += column.line;
    let full = column.label(&indicator.summary_left, indicator.color);
    text.write(&mut out.over, &full, Point::new(column.left, y));
    let tokens = Label {
        align: Align::Right,
        ..column.label(&indicator.summary_right, muted)
    };
    text.write(&mut out.over, &tokens, Point::new(column.edge, y));
    y += column.line;
    bar(indicator, column, y + column.size * 0.35, &mut out.under);
    y += column.line * 0.8;
    for part in indicator.parts.iter().filter(|part| part.row) {
        part_row(text, part, column, y, (fg, muted), &mut out.over);
        y += column.line;
    }
    let footer = Label {
        size: column.size * 0.85,
        align: Align::Right,
        ..column.label("click for details", rgba(palette.faint))
    };
    let at = Point::new(column.edge, bottom - column.size);
    text.write(&mut out.over, &footer, at);
}

const SANS: Face = Face {
    family: Family::Sans,
    bold: false,
    italic: false,
};

/// The stacked bar across `column` at `y`, each part's share of the
/// total.
fn bar(indicator: &ContextIndicator, column: Column, y: f32, out: &mut Vec<Quad>) {
    let total: u64 = indicator.parts.iter().map(|part| part.weight).sum();
    let width = column.edge - column.left;
    if total == 0 || width <= 0.0 {
        return;
    }
    let height = column.size * 0.28;
    let mut from = column.left;
    let mut sum = 0u64;
    for part in &indicator.parts {
        sum += part.weight;
        let to = column.left + width * (sum as f32 / total as f32);
        out.extend(Quad::solid(from, y, to, y + height, part.color));
        from = to;
    }
}

/// A part's square, its name and its tokens on the line from `y`.
fn part_row(
    text: &mut TextSystem,
    part: &ContextShare,
    column: Column,
    y: f32,
    (fg, muted): ([u8; 4], [u8; 4]),
    out: &mut Vec<Quad>,
) {
    let mark = (column.size * 0.45).max(4.0);
    let (left, mid) = (column.left, y + (column.line - mark) / 2.0);
    out.extend(Quad::solid(left, mid, left + mark, mid + mark, part.color));
    let name = column.label(part.label, fg);
    let after = left + mark + column.size * 0.4;
    text.write(out, &name, Point::new(after, y));
    let tokens = Label {
        align: Align::Right,
        ..column.label(&part.tokens, muted)
    };
    text.write(out, &tokens, Point::new(column.edge, y));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Fill;
    use ratatui::layout::Rect;

    fn indicator(hovered: bool) -> ContextIndicator {
        ContextIndicator {
            area: Rect::new(10, 4, 5, 1),
            percent: Some(25),
            color: [1, 244, 203, 255],
            share: "25%".to_string(),
            summary_left: "25% full".to_string(),
            summary_right: "50.0k / 200k tokens".to_string(),
            parts: vec![ContextShare {
                label: "Messages",
                tokens: "37.5k".to_string(),
                weight: 37_500,
                color: [1, 244, 203, 255],
                row: true,
            }],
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
    fn the_ring_is_drawn_over_its_cells_and_the_card_only_while_hovered() {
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
            hovered
                .under
                .iter()
                .any(|quad| quad.fill == Fill::Solid && quad.w > 80),
            "the card is a panel, not cells"
        );
    }
}
