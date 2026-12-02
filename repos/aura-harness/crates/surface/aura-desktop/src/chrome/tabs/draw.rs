//! The tabs as quads: their boxes and labels or icons, and the accent
//! border swiping between them.

use super::TabStrip;
use crate::chrome::glyphs::{archive_box, computer, plug, wrench};
use crate::chrome::quads::Pen;
use crate::geom::{rgba, Color, Point, Rectangle};
use crate::scene::{fill, Layers, Quad};
use crate::tab_bar::quads::outline;
use crate::text::{Label, TextSystem};
use aura_ui_terminal::{AgentsTab, PaneTab};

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
            let ink = self.tab_box(&mut out.under, rect, (tab, hover), pen);
            // As wide as the window boxes' glyphs: their arm each way.
            let arm = (pen.unit * 0.55).round();
            let glyph = match tab {
                PaneTab::Agents(AgentsTab::Bench) => wrench,
                PaneTab::Agents(AgentsTab::Integrations) => plug,
                PaneTab::Agents(AgentsTab::Archive) => archive_box,
                // HOST's computer, the side panel's icon tab.
                _ => computer,
            };
            glyph(&mut out.under, rect, (arm, pen.line), ink);
        }
    }

    /// `tab`'s box at `rect`: shaded under the pointer unless shown,
    /// outlined faintly, then lit in the accent over the share of it the
    /// accent covers. Gives the ink of what is drawn in it: the content
    /// gray for the shown tab, at once, and muted for the others.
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
        outline(out, rect, palette.faint, pen.line);
        let lit = self
            .index(tab)
            .zip(self.accent)
            .and_then(|(index, accent)| accent.cover(index));
        if let Some(share) = lit {
            accent_strokes(out, rect, share, (palette.accent, pen.line));
        }
        if shown {
            palette.text
        } else {
            palette.muted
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
    let left = (rect.x + from * rect.width).round();
    let right = (rect.x + to * rect.width).round();
    if right <= left {
        return;
    }
    fill(out, left, rect.y, right - left, line, color);
    fill(
        out,
        left,
        rect.y + rect.height - line,
        right - left,
        line,
        color,
    );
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
