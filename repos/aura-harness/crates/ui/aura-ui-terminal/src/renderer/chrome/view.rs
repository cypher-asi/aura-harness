//! The panel chrome as zui nodes: a panel's frame, the rule between two
//! parts of one panel, the joints where a part meets the one above it,
//! and the scrollbar on a panel's right border.

use super::scene::Scene;
use crate::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use zui::{Node, State};

/// What a panel's frame is: the border round its body, or round a part
/// stacked under the Chat body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Under its header bar; `hosted` when the front end draws the bar,
    /// whose sides the body's top border joins
    Body { hosted: bool },
    /// Under another part, whose bottom border is the line above it
    Stacked,
}

/// A panel's frame: drawn round `area`, its rows inside
/// ([`PanelBox::inner`]). With the panel's borders off its lines are
/// blank and the body keeps its size; a body's bottom line stays while
/// sections sit under it (`Theme::body_bottom_rule`), as a stacked
/// part's does, the rule between the parts.
#[derive(Debug, Clone)]
pub(in crate::renderer) struct PanelBox<'a> {
    kind: Kind,
    borders: bool,
    bottom_rule: bool,
    /// Words on the bottom line, from its left end
    footer: Option<Line<'a>>,
}

/// The border of a panel's body, below its header bar. A `hosted` bar is
/// open at the bottom, so the body's top border joins its sides.
pub(in crate::renderer) fn body_block<'a>(hosted: bool, theme: &Theme) -> PanelBox<'a> {
    PanelBox {
        kind: Kind::Body { hosted },
        borders: theme.panel_borders,
        bottom_rule: theme.body_bottom_rule,
        footer: None,
    }
}

/// The border of a part stacked under the Chat body, the line above it
/// being the border of the part above: its sides and bottom.
pub(in crate::renderer) fn stacked_block<'a>(theme: &Theme) -> PanelBox<'a> {
    PanelBox {
        kind: Kind::Stacked,
        borders: theme.panel_borders,
        bottom_rule: true,
        footer: None,
    }
}

impl<'a> PanelBox<'a> {
    /// `self` with `footer` on its bottom line.
    #[must_use]
    pub(in crate::renderer) fn title_bottom(self, footer: impl Into<Line<'a>>) -> Self {
        Self {
            footer: Some(footer.into()),
            ..self
        }
    }

    /// Where the rows go inside the frame round `area`.
    pub(in crate::renderer) const fn inner(&self, area: Rect) -> Rect {
        let top = match self.kind {
            Kind::Body { .. } => 1,
            Kind::Stacked => 0,
        };
        Rect {
            x: area.x.saturating_add(1),
            y: area.y.saturating_add(top),
            width: area.width.saturating_sub(2),
            height: area.height.saturating_sub(1 + top),
        }
    }

    /// Draw the frame round `area`.
    pub(in crate::renderer) fn draw(&self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let mut scene = Scene::new(with_row_above(area), theme);
        self.place(&mut scene, area);
        scene.draw(buf);
    }

    /// Place the frame's nodes round `area` in `scene`.
    pub(in crate::renderer) fn place(&self, scene: &mut Scene, area: Rect) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        let bottom = Rect {
            y: area.bottom() - 1,
            height: 1,
            ..area
        };
        if self.borders {
            let class = match self.kind {
                Kind::Body { .. } => "frame",
                Kind::Stacked => "frame-open-top",
            };
            scene.place(area, Node::column().class(class));
            // The hosted bar's sides run down into the top corners.
            if self.kind == (Kind::Body { hosted: true }) && area.y > 0 {
                for x in [area.x, area.right() - 1] {
                    let side = Rect::new(x, area.y - 1, 1, 2);
                    scene.place(side, Node::column().class("divider"));
                }
            }
        } else if self.bottom_rule && area.width > 2 {
            let inside = Rect {
                x: area.x + 1,
                width: area.width - 2,
                ..bottom
            };
            scene.place(inside, Node::column().class("rule"));
        }
        if let Some(footer) = &self.footer {
            let width = u16::try_from(footer.width()).unwrap_or(u16::MAX);
            let room = area.width.saturating_sub(2);
            let at = Rect {
                x: area.x + 1,
                width: width.min(room),
                ..bottom
            };
            scene.lines(at, std::slice::from_ref(footer));
        }
    }
}

/// `area` and the row above it, when it has one.
const fn with_row_above(area: Rect) -> Rect {
    if area.y == 0 {
        return area;
    }
    Rect {
        y: area.y - 1,
        height: area.height.saturating_add(1),
        ..area
    }
}

/// Turn the bottom corners of the border above `area` into joints, so
/// that border reads as a line across one panel: the sides of the part
/// below run up into each.
pub(in crate::renderer) fn join_above(buf: &mut Buffer, area: Rect, theme: &Theme) {
    let Some(y) = area.y.checked_sub(1).filter(|_| theme.panel_borders) else {
        return;
    };
    let rows = Rect {
        y,
        height: area.height.min(1) + 1,
        ..area
    };
    let mut scene = Scene::new(rows, theme);
    for x in [area.x, area.right().saturating_sub(1)] {
        let side = Rect {
            x,
            width: 1,
            ..rows
        };
        scene.place(side, Node::column().class("divider"));
    }
    scene.draw(buf);
}

/// Draw a rule across `inner`, the inside of the panel bordered by
/// `panel`, on its row `y`, in the border's colour: the divider between
/// two parts of one panel's body. With the panel's borders on its ends
/// join the side borders; off, the rule stays and the sides stay blank.
pub(in crate::renderer) fn draw_divider(
    buf: &mut Buffer,
    (panel, inner): (Rect, Rect),
    y: u16,
    theme: &Theme,
) {
    let across = if theme.panel_borders && panel.width >= 2 {
        Rect::new(panel.x, y, panel.width, 1)
    } else {
        Rect::new(inner.x, y, inner.width, 1)
    };
    let mut scene = Scene::new(across, theme);
    scene.place(across, Node::column().class("rule"));
    scene.draw(buf);
}

/// Where a scrollbar's thumb is on a track `track` rows long: its first
/// row and how many rows it takes, for a list of `total` rows, `visible`
/// of them on screen from `first` on. A terminal's scrollbar: the thumb
/// as long as the share of the rows that shows, reaching the bottom when
/// the last row is on screen, rounded to the nearest row and never
/// shorter than one.
pub(in crate::renderer) fn thumb(
    track: u16,
    (total, visible, first): (usize, usize, usize),
) -> (u16, u16) {
    let track = f64::from(track);
    let to_f64 = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    let positions = total.saturating_sub(visible) + 1;
    let viewport = to_f64(visible);
    let max_position = to_f64(positions.saturating_sub(1));
    let start = to_f64(first).clamp(0.0, max_position);
    let whole = max_position + viewport;
    let from = (start * track / whole).round().clamp(0.0, track - 1.0);
    let to = ((start + viewport) * track / whole)
        .round()
        .clamp(0.0, track);
    // In 0..=track after the clamps, which fits a u16.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (from, to) = (from as u16, to as u16);
    (from, to.saturating_sub(from).max(1))
}

/// Draw the scrollbar on `column`: the track, the border's line, when
/// the panels' borders are on, and the thumb `(start, length)` rows from
/// its top.
pub(in crate::renderer) fn draw_scrollbar(
    buf: &mut Buffer,
    column: Rect,
    (start, length): (u16, u16),
    theme: &Theme,
) {
    let mut scene = Scene::new(column, theme);
    if theme.panel_borders {
        scene.place(column, Node::column().class("scroll-track"));
    }
    let length = length.min(column.height.saturating_sub(start));
    let thumb = Rect::new(column.x, column.y + start, 1, length);
    scene.place(
        thumb,
        Node::column()
            .class("scroll-thumb")
            .state(State::Hover, false),
    );
    scene.draw(buf);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_shares_the_track_as_the_rows_on_screen_share_the_list() {
        assert_eq!(thumb(10, (20, 10, 0)), (0, 5));
        assert_eq!(thumb(10, (20, 10, 10)), (5, 5), "at the bottom at the end");
        assert_eq!(
            thumb(10, (1000, 10, 500)),
            (5, 1),
            "never shorter than a row"
        );
    }
}
