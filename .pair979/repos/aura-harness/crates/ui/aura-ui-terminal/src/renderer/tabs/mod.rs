//! A panel's tabs: the one component every tabbed panel bar draws its
//! tabs with, nested in the panel's header (`header::PanelHeader`).
//!
//! It lays the tabs out ([`TabLayout`]), lights the shown one and the one
//! under the pointer ([`tab_style`]), and draws the accent border around
//! the shown tab, swiping from tab to tab ([`crate::animation::TabsAccent`]).
//!
//! ```text
//! ┌──────────┬──────────┬──────────┐
//! │   CHAT   │ TERMINAL │ PLANNER  │
//! └──────────┴──────────┴──────────┘
//!            ^^^^^^^^^^^^            at rest on TERMINAL, divider to divider
//!      ^^^^^^^^^^^^                  swiping right: CHAT drains, TERMINAL fills
//! ```
//!
//! The carets mark the columns whose frame takes the accent, top and
//! bottom; a divider on the labels' row takes it while its column does.
//! The theme's tab style ([`crate::TabStyle`]) can draw less: under
//! `Bottom` the tabs lose the dividers between them and the accent lights
//! only the line under the shown one; under `Borderless` no line takes
//! it, and the shown tab's label is in the accent.

mod view;

use crate::animation::AccentSpan;
use crate::app::tab_bar::TabLayout;
#[cfg(doc)]
use crate::app::{AgentsTab, SidePanelTab};
use ratatui::layout::Rect;
pub(super) use view::{draw_tabs, place_accent, place_outline, place_tabs};
#[cfg(test)]
use {crate::Theme, ratatui::style::Style};

/// A tab cell's look, as a front end that draws its own tabs takes it:
/// the selected tab in `text` with no fill, its accent border drawn
/// around the cell; a tab under the pointer shaded. The `tab` rules of
/// the chrome's style give the cells the same.
#[cfg(test)]
pub(in crate::renderer) fn tab_style(active: bool, hovered: bool, theme: &Theme) -> Style {
    let colors = &theme.colors;
    if active {
        Style::default().fg(colors.text)
    } else if hovered {
        Style::default().bg(colors.surface_hover).fg(colors.muted)
    } else {
        Style::default().fg(colors.muted)
    }
}

/// A tab a bar draws as its icon, after its other tabs: lit as they are
/// when shown or under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct IconTab<T> {
    pub tab: T,
    /// Two columns: HOST's computer and a blank (see
    /// [`SidePanelTab::icon`]), or the agents panel's archive box, plug
    /// or wrench (see [`AgentsTab::icon`])
    pub icon: &'static str,
    /// Where it is drawn, from `header::bar_end`; `None` on a bar too
    /// narrow for it
    pub cell: Option<Rect>,
}

/// A panel bar's tabs: the labelled ones laid out from its left, then
/// any drawn as icons at its right end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Tabs<T> {
    pub layout: TabLayout<T>,
    pub active: Option<T>,
    pub hovered: Option<T>,
    /// A tab drawn as its icon, left of any scope button
    pub icon_tab: Option<IconTab<T>>,
    /// More tabs drawn as their icons, left of `icon_tab`, from left to
    /// right
    pub lead_icons: Vec<IconTab<T>>,
}

impl<T: Copy + PartialEq> Tabs<T> {
    /// Labelled tabs alone, laid out by `layout`.
    pub(super) const fn new(layout: TabLayout<T>, active: Option<T>, hovered: Option<T>) -> Self {
        Self {
            layout,
            active,
            hovered,
            icon_tab: None,
            lead_icons: Vec::new(),
        }
    }

    /// Every tab drawn as its icon, from left to right.
    pub(super) fn icons(&self) -> impl Iterator<Item = IconTab<T>> + '_ {
        self.lead_icons.iter().copied().chain(self.icon_tab)
    }

    /// Every tab, left to right: the labelled ones, then the icons. The
    /// accent is placed by a tab's index here.
    pub(super) fn order(&self) -> Vec<T> {
        self.layout
            .cells
            .iter()
            .map(|cell| cell.tab)
            .chain(self.icons().map(|icon| icon.tab))
            .collect()
    }

    /// The accent at rest on the shown tab.
    pub(super) fn resting_accent(&self) -> Option<AccentSpan> {
        let active = self.active?;
        self.order()
            .iter()
            .position(|&tab| tab == active)
            .map(AccentSpan::on)
    }
}

impl Tabs<()> {
    /// A bar with no tabs, `width` columns wide: its info cell spans it.
    pub(super) fn untabbed(width: u16) -> Self {
        Self::new(TabLayout::untabbed(width), None, None)
    }
}

#[cfg(test)]
mod tests;
