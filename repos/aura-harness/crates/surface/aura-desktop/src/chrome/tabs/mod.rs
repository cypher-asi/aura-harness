//! A panel bar's tabs in the window: the one component every tabbed
//! title bar draws its tabs with, nested in the bar's layout
//! (`BarLayout::tabs`).
//!
//! It lays out the tab boxes, labelled ones packed from the left and a
//! square icon box at the right end (HOST's computer), says which the
//! pointer is over,
//! and draws them: each outlined faintly, the shown one's label in the
//! content gray, and the accent border where the terminal UI's swipe
//! has it ([`AccentSpan`]), stroke by stroke to the pixel.

mod draw;

use super::layout::Row;
use crate::geom::{Point, Rectangle, Size};
use aura_ui_terminal::animation::AccentSpan;
use aura_ui_terminal::{PaneChrome, PaneTab};

/// A labelled tab's box.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Labelled {
    pub rect: Rectangle,
    pub text: String,
    pub tab: PaneTab,
}

/// The tabs of one bar, as drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct TabStrip {
    /// The labelled tabs that fit, from the left
    pub labels: Vec<Labelled>,
    /// The box of the tab drawn as its icon at the right end
    pub icon: Option<(Rectangle, PaneTab)>,
    pub active: Option<PaneTab>,
    /// Where the accent border is, in tab-index space over `order`
    pub accent: Option<AccentSpan>,
    /// Every tab of the bar, drawn or not, left to right
    order: Vec<PaneTab>,
}

/// The square box of `tab`, drawn as its icon, at the right end of `row`,
/// when there is room.
fn icon_box(row: &mut Row, tab: PaneTab) -> Option<(Rectangle, PaneTab)> {
    (row.end - row.start >= 4.0 * row.height).then(|| {
        let rect = Rectangle::new(
            Point::new(row.end - row.height, row.top),
            Size::new(row.height, row.height),
        );
        row.end = rect.x - row.gap;
        (rect, tab)
    })
}

/// `pane`'s labels for its tabs, short or long.
fn labels(pane: &PaneChrome, short: bool) -> Vec<(String, PaneTab)> {
    pane.tabs
        .iter()
        .map(|&tab| {
            let label = if short {
                tab.short_label()
            } else {
                tab.label()
            };
            (label.to_string(), tab)
        })
        .collect()
}

impl TabStrip {
    /// Place `pane`'s icon tab, if it has one, at the right end of `row`
    /// against what is already there; left out without room.
    pub(super) fn place_icon(row: &mut Row, pane: &PaneChrome) -> Self {
        let icon = pane.icon_tab.and_then(|tab| icon_box(row, tab));
        Self {
            labels: Vec::new(),
            icon,
            active: pane.active,
            accent: pane.accent_span(),
            order: pane.tab_order().collect(),
        }
    }

    /// Pack `pane`'s labelled tabs from `x` along `row`: short labels when
    /// the long ones don't fit, and boxes that still don't fit left out.
    /// Returns where the next box would start.
    pub(super) fn place_labels(&mut self, row: &Row, pane: &PaneChrome, x: f32) -> f32 {
        let fits = |items: &[(String, PaneTab)]| {
            items
                .iter()
                .map(|(text, _)| row.width(text) + row.gap)
                .sum::<f32>()
                - row.gap
                <= row.end - x
        };
        let long = labels(pane, false);
        let items = if fits(&long) {
            long
        } else {
            labels(pane, true)
        };
        let mut x = x;
        for (text, tab) in items {
            let w = row.width(&text);
            if x + w > row.end {
                break;
            }
            self.labels.push(Labelled {
                rect: Rectangle::new(Point::new(x, row.top), Size::new(w, row.height)),
                text,
                tab,
            });
            x += w + row.gap;
        }
        x
    }

    /// Every drawn tab's box, labelled ones first.
    pub(super) fn boxes(&self) -> impl Iterator<Item = (Rectangle, PaneTab)> + '_ {
        self.labels
            .iter()
            .map(|label| (label.rect, label.tab))
            .chain(self.icon)
    }

    /// The tab whose box is under `at`.
    pub(super) fn hit(&self, at: Point) -> Option<PaneTab> {
        self.boxes()
            .find(|(rect, _)| rect.contains(at))
            .map(|(_, tab)| tab)
    }

    /// The box of `tab`, if it is drawn.
    #[cfg(test)]
    pub(super) fn rect(&self, tab: PaneTab) -> Option<Rectangle> {
        self.boxes()
            .find(|&(_, boxed)| boxed == tab)
            .map(|(rect, _)| rect)
    }

    /// `tab`'s place in the accent's tab-index space.
    fn index(&self, tab: PaneTab) -> Option<usize> {
        self.order.iter().position(|&ordered| ordered == tab)
    }
}

#[cfg(test)]
mod tests;
