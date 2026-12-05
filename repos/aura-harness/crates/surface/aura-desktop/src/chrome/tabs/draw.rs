//! The tabs as quads: the labelled tabs' boxes and labels and the accent
//! border swiping between them, and the icon tabs as borderless icon
//! buttons.

use super::TabStrip;
use crate::chrome::quads::{icon_box, Pen};
use crate::geom::{rgba, Color, Point, Rectangle};
use crate::scene::{fill, Layers, Quad};
use crate::shapes::icon::{boxed_size, icon_in};
use crate::text::{Label, TextSystem};
use crate::zui_paint::glyphs::outline;
use aura_ui_terminal::{Icon, PaneTab, TabStyle};

impl TabStrip {
    /// The tabs' quads, `hover` the tab under the pointer.
    pub(in crate::chrome) fn quads(
        &self,
        pen: &Pen,
        hover: Option<PaneTab>,
        text: &mut TextSystem,
        out: &mut Layers,
    ) {
        for label in &self.labels {
            let rect = lowered(label.rect, pen);
            let ink = self.tab_box(&mut out.under, rect, (label.tab, hover), pen);
            let shown = Label {
                text: &label.text,
                color: rgba(ink),
                ..pen.plain
            };
            text.write(
                &mut out.over,
                &shown,
                Point::new(rect.center_x(), rect.center_y()),
            );
        }
        for (rect, tab) in self.icons() {
            let rect = lowered(rect, pen);
            // An icon tab is an icon button: no border, the accent swipe
            // only lights the labelled tabs' borders.
            let lit = (self.active == Some(tab), hover == Some(tab));
            let ink = icon_box(&mut out.under, rect, lit, &pen.palette);
            // The agents panel's ARCHIVE box, INTEGRATIONS plug and BENCH
            // tools, or HOST's computer, the side panel's.
            let icon = match tab {
                PaneTab::Agents(agents) => agents.icon(),
                PaneTab::Side(side) => side.icon(),
                _ => None,
            }
            .unwrap_or(Icon::Computer);
            let size = boxed_size(rect, pen.line);
            let atlas = text.atlas_mut();
            icon_in(&mut out.under, atlas, icon, rect, size, rgba(ink));
        }
    }

    /// `tab`'s box at `rect`: shaded under the pointer unless shown,
    /// lined faintly, then lit in the accent over the share of it the
    /// accent covers, as the tab style says ([`TabStyle`]): the whole
    /// outline, its bottom stroke alone, or no lines. Gives the ink of
    /// what is drawn in it: for the shown tab, at once, the content gray,
    /// or the accent when there are no lines to mark it; muted for the
    /// others.
    pub(super) fn tab_box(
        &self,
        out: &mut Vec<Quad>,
        rect: Rectangle,
        (tab, hover): (PaneTab, Option<PaneTab>),
        pen: &Pen,
    ) -> Color {
        let palette = &pen.palette;
        let shown = self.active == Some(tab);
        if hover == Some(tab) && !shown {
            fill(out, rect.x, rect.y, rect.width, rect.height, palette.hover);
        }
        let lit = self
            .index(tab)
            .zip(self.accent)
            .and_then(|(index, accent)| accent.cover(index));
        let accent = (palette.accent, pen.line);
        match palette.tab_style {
            TabStyle::Full => {
                outline(out, rect, palette.faint, pen.line);
                if let Some(share) = lit {
                    accent_strokes(out, rect, share, accent);
                }
            }
            TabStyle::Bottom => {
                bottom_stroke(out, rect, (0.0, 1.0), (palette.faint, pen.line));
                if let Some(share) = lit {
                    bottom_stroke(out, rect, share, accent);
                }
            }
            TabStyle::Borderless => {}
        }
        match (shown, palette.tab_style) {
            (true, TabStyle::Borderless) => palette.accent,
            (true, _) => palette.text,
            (false, _) => palette.muted,
        }
    }
}

/// `rect` moved down to where the grid starts in the window.
fn lowered(mut rect: Rectangle, pen: &Pen) -> Rectangle {
    rect.y += pen.top;
    rect
}

/// The accent over the share `(from, to)` of the box at `rect`, measured
/// from its left edge: its top and bottom strokes over that share, to the
/// pixel, and each side whose stroke the share reaches.
pub(super) fn accent_strokes(
    out: &mut Vec<Quad>,
    rect: Rectangle,
    (from, to): (f32, f32),
    (color, line): (Color, f32),
) {
    let Some((left, right)) = share_edges(rect, (from, to)) else {
        return;
    };
    fill(out, left, rect.y, right - left, line, color);
    bottom_stroke(out, rect, (from, to), (color, line));
    if left < rect.x + line {
        fill(out, rect.x, rect.y, line, rect.height, color);
    }
    if right > rect.x + rect.width - line {
        fill(
            out,
            rect.x + rect.width - line,
            rect.y,
            line,
            rect.height,
            color,
        );
    }
}

/// The box's bottom stroke over the share `(from, to)` of it, measured
/// from its left edge, to the pixel.
fn bottom_stroke(
    out: &mut Vec<Quad>,
    rect: Rectangle,
    share: (f32, f32),
    (color, line): (Color, f32),
) {
    if let Some((left, right)) = share_edges(rect, share) {
        let y = rect.y + rect.height - line;
        fill(out, left, y, right - left, line, color);
    }
}

/// The left and right pixel edges of the share `(from, to)` of the box
/// at `rect`, when it covers any pixel.
fn share_edges(rect: Rectangle, (from, to): (f32, f32)) -> Option<(f32, f32)> {
    let left = (rect.x + from * rect.width).round();
    let right = (rect.x + to * rect.width).round();
    (right > left).then_some((left, right))
}
