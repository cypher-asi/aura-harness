//! The link under the pointer in the native chat, underlined.
//!
//! As in the terminal's chat, the pointer over a link underlines every
//! line of it, so a link that wraps reads as one: in the link's own
//! color (the secondary gray for an agent code, muted for a web page), as thick
//! and as low in its line as the grid's underlines. Any block holding a
//! link gets it; nothing is drawn at rest.

use super::hits::{Spot, SpotKind};
use crate::scene::Quad;
use crate::zui_paint;

/// Underline link `link` of the block whose `spots` are painted with
/// its top at `top`, `thickness` pixels thick, into `out`.
pub fn underline_link(
    spots: &[Spot],
    (top, link): (f32, usize),
    thickness: f32,
    out: &mut Vec<Quad>,
) {
    for spot in spots {
        let SpotKind::Text { layout, .. } = &spot.kind else {
            continue;
        };
        let (x, y) = (spot.text_left(), top + spot.rect[1]);
        for run in layout.link_runs(link) {
            let Some(line) = layout.lines.get(run.line) else {
                continue;
            };
            let bottom = y + line.top + line.height - thickness;
            out.extend(zui_paint::rgba_quad(
                [x + run.left, bottom - thickness, x + run.right, bottom],
                run.color,
                0,
            ));
        }
    }
}

#[cfg(test)]
mod tests;
