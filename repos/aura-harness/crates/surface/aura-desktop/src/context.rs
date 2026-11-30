//! The context ring and the card above it, drawn over the blank cells the
//! terminal UI keeps for them at the bottom right of the chat text.
//!
//! The ring is the same arc the glyph atlas sketches for an exact share.
//! The card is a panel, not a box of terminal characters: how full the
//! window is, a stacked bar and a row per part.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

use crate::geom::{rgba, Point, Rectangle};
use crate::grid::{Metrics, Palette};
use crate::scene::{Fill, Layers, Quad};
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
    let origin = |column: u16, row: u16| {
        Point::new(
            grid.x + f32::from(column) * cell.width,
            grid.y + f32::from(row) * cell.height,
        )
    };
    let area = indicator.area;
    let at = origin(area.x, area.y);
    if indicator.hovered {
        let wash = rgba(palette.bg.mix(palette.fg, 0.14));
        out.under.extend(Quad::solid(
            at.x,
            at.y,
            at.x + f32::from(area.width) * cell.width,
            at.y + cell.height,
            wash,
        ));
        card(indicator, text, metrics, grid, palette, out);
    }
    if let Some(percent) = indicator.percent {
        let ring = Rectangle {
            x: at.x,
            y: at.y,
            width: cell.width,
            height: cell.height,
        };
        let mut drawn = Vec::new();
        shapes::draw(
            &mut drawn,
            text.atlas_mut(),
            aura_ui_terminal::ring_symbol(u64::from(percent), true),
            ring,
            indicator.color,
        );
        out.over.extend(drawn);
    }
    let columns = if indicator.percent.is_some() {
        2.0
    } else {
        0.0
    };
    write(
        text,
        &mut out.over,
        &indicator.share,
        Face::mono(false),
        metrics.font_size,
        cell.height,
        Align::Left,
        Point::new(at.x + columns * cell.width, at.y + cell.height / 2.0),
        true,
        indicator.color,
    );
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
    let line = size * 1.35;
    let pad = size * 0.7;
    // Title, summary, the bar and the footer, plus one row per part.
    let rows = indicator.parts.iter().filter(|part| part.row).count() + 4;
    let right = grid.x + f32::from(indicator.area.right()) * cell.width;
    let width = (cell.width * 36.0).min(right - grid.x);
    let height = pad * 2.0 + line * rows as f32;
    let x = (right - width).max(grid.x);
    let y = (grid.y + f32::from(indicator.area.y) * cell.height - height - cell.height * 0.25)
        .max(grid.y);
    let fill = rgba(palette.bg.mix(palette.fg, 0.08));
    let border = rgba(palette.faint);
    out.under
        .extend(Quad::solid(x, y, x + width, y + height, border));
    out.under.extend(Quad::solid(
        x + 1.0,
        y + 1.0,
        x + width - 1.0,
        y + height - 1.0,
        fill,
    ));

    let left = x + pad;
    let edge = x + width - pad;
    let mut top = y + pad;
    let fg = rgba(palette.fg);
    let muted = rgba(palette.muted);
    write(
        text,
        &mut out.over,
        "CONTEXT",
        sans(true),
        size,
        line,
        Align::Left,
        Point::new(left, top),
        false,
        muted,
    );
    top += line;
    write(
        text,
        &mut out.over,
        &indicator.summary_left,
        sans(false),
        size,
        line,
        Align::Left,
        Point::new(left, top),
        false,
        indicator.color,
    );
    write(
        text,
        &mut out.over,
        &indicator.summary_right,
        sans(false),
        size,
        line,
        Align::Right,
        Point::new(edge, top),
        false,
        muted,
    );
    top += line;
    bar(
        indicator,
        left,
        edge,
        top + size * 0.35,
        size * 0.28,
        &mut out.under,
    );
    top += line * 0.8;
    for part in indicator.parts.iter().filter(|part| part.row) {
        part_row(
            text,
            part,
            left,
            edge,
            top,
            size,
            line,
            fg,
            muted,
            &mut out.over,
        );
        top += line;
    }
    write(
        text,
        &mut out.over,
        "click for details",
        sans(false),
        size * 0.85,
        line,
        Align::Right,
        Point::new(edge, y + height - pad - size),
        false,
        rgba(palette.faint),
    );
}

fn sans(bold: bool) -> Face {
    Face {
        family: Family::Sans,
        bold,
        italic: false,
    }
}

/// The stacked bar from `left` to `edge`, each part's share of the total.
fn bar(
    indicator: &ContextIndicator,
    left: f32,
    edge: f32,
    y: f32,
    height: f32,
    out: &mut Vec<Quad>,
) {
    let total: u64 = indicator.parts.iter().map(|part| part.weight).sum();
    if total == 0 || edge <= left {
        return;
    }
    let width = edge - left;
    let mut drawn = 0.0;
    let mut sum = 0u64;
    for part in &indicator.parts {
        sum += part.weight;
        let to = width * (sum as f32 / total as f32);
        out.extend(Quad::solid(
            left + drawn,
            y,
            left + to,
            y + height,
            part.color,
        ));
        drawn = to;
    }
}

fn part_row(
    text: &mut TextSystem,
    part: &ContextShare,
    left: f32,
    edge: f32,
    y: f32,
    size: f32,
    line: f32,
    fg: [u8; 4],
    muted: [u8; 4],
    out: &mut Vec<Quad>,
) {
    let mark = (size * 0.45).max(4.0);
    let mid = y + (line - mark) / 2.0;
    out.extend(Quad::solid(left, mid, left + mark, mid + mark, part.color));
    write(
        text,
        out,
        part.label,
        sans(false),
        size,
        line,
        Align::Left,
        Point::new(left + mark + size * 0.4, y),
        false,
        fg,
    );
    write(
        text,
        out,
        &part.tokens,
        sans(false),
        size,
        line,
        Align::Right,
        Point::new(edge, y),
        false,
        muted,
    );
}

#[allow(clippy::too_many_arguments)]
fn write(
    text: &mut TextSystem,
    out: &mut Vec<Quad>,
    label: &str,
    face: Face,
    size: f32,
    line: f32,
    align: Align,
    at: Point,
    middle: bool,
    color: [u8; 4],
) {
    text.write(
        out,
        &Label {
            text: label,
            face,
            size,
            line_height: line,
            shaping: Shaping::Advanced,
            align,
            middle,
            color,
            on_row: false,
        },
        at,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_ui_terminal::ContextShare;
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
        assert!(
            hovered
                .under
                .iter()
                .any(|quad| quad.fill == Fill::Solid && quad.w > 80),
            "the card is a panel, not cells"
        );
    }
}
