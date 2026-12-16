//! What the front end (host) draws or decides itself: the panels' title
//! bars and lists, the GRAPH canvas, the context ring at the right end of
//! the footer, the icons, the dividers between panels, the host's
//! workspaces and where each agent runs.

use super::{context_menu, host_tab, App, PaneChrome, PaneSplits};
use crate::icon::Icon;
use crate::view::PaneView;
use crate::Theme;

/// What the front end draws or decides itself.
#[derive(Debug, Default)]
pub(crate) struct HostChrome {
    /// Whether the front end draws the panels' title bars itself
    pub(crate) chrome: bool,
    /// Whether the front end draws the side panels' lists itself
    pub(crate) panels: bool,
    /// Whether the front end draws the GRAPH tab's canvas itself
    pub(crate) canvas: bool,
    /// Whether the front end draws the context ring and its card itself
    pub(crate) rings: bool,
    /// Whether the front end draws the chat's conversation itself, and
    /// what it was handed
    pub(crate) chat: super::host_chat::HostChat,
    /// Whether the front end draws the icons itself, from the private-use
    /// characters of [`Icon::hosted`]
    pub(crate) icons: bool,
    /// What each panel's title bar showed in the last frame, for a front
    /// end that draws them
    pub(crate) pane_chrome: Vec<PaneChrome>,
    /// The lists the panels showed in the last frame, for a front end
    /// that draws them
    pub(crate) pane_views: Vec<PaneView>,
    /// Where the front end put the dividers between panels
    pub(crate) pane_splits: PaneSplits,
    /// The host's workspaces, which the menu offers to move a project to
    pub(crate) workspaces: context_menu::Workspaces,
    /// Where each agent runs, and the HOST tab
    pub(crate) cloud: host_tab::CloudUi,
    /// Fractional rows of a wheel gesture not yet committed, one slot per
    /// [`super::Pane`] in declaration order.
    pub(crate) wheel: [f32; 4],
    /// The theme of the frame just drawn, so a copy can read a hosted
    /// panel from its view once its cells have been left blank.
    pub(crate) theme: Option<Theme>,
    /// The grid cell the front end paints the pointer over, where that is
    /// not the cell its mouse events name (see `menu_at_pointer`)
    pub(crate) pointer_cell: Option<ratatui::layout::Position>,
}

impl App {
    /// Leave the icons to the front end: where the UI draws an [`Icon`],
    /// its cells hold [`Icon::hosted`], a private-use character the front
    /// end draws the icon's outline for, instead of the plain Unicode
    /// [`Icon::fallback`] a terminal shows. The columns taken are the
    /// same either way.
    pub fn set_host_icons(&mut self, on: bool) {
        self.host.icons = on;
    }

    /// Whether the UI writes the icons' private-use characters: the front
    /// end draws them itself ([`Self::set_host_icons`]), or the user said
    /// the terminal's font draws them (the appearance's `icon_font`).
    #[must_use]
    pub const fn host_icons(&self) -> bool {
        self.host.icons || self.appearance().icon_font
    }

    /// Whether the front end draws the icons itself, whatever the font.
    #[must_use]
    pub(crate) const fn front_end_draws_icons(&self) -> bool {
        self.host.icons
    }

    /// What the UI writes for `icon`: see [`Self::host_icons`].
    #[must_use]
    pub const fn icon(&self, icon: Icon) -> &'static str {
        icon.glyph(self.host_icons())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn an_icon_takes_the_same_columns_hosted_or_not() {
        for icon in Icon::ALL {
            let (hosted, fallback) = (icon.hosted(), icon.fallback());
            assert_eq!(hosted.width(), fallback.width(), "{icon:?}");
        }
    }

    #[test]
    fn the_app_writes_fallbacks_until_the_front_end_hosts_icons() {
        let mut app = App::new();
        assert_eq!(app.icon(Icon::Folder), "\u{1f5c0}");
        app.set_host_icons(true);
        assert!(app.host_icons());
        assert_eq!(app.icon(Icon::Folder), Icon::Folder.hosted());
    }

    #[test]
    fn a_terminal_with_the_icon_font_writes_the_icons_characters() {
        let mut app = App::new();
        assert!(!app.host_icons(), "off by default");
        app.set_icon_font(true);
        assert!(app.host_icons());
        assert_eq!(app.icon(Icon::FoldOpen), Icon::FoldOpen.hosted());
        let kept = app.take_appearance_change().expect("kept for the next run");
        assert!(kept.icon_font);
        app.set_icon_font(false);
        assert_eq!(app.icon(Icon::FoldOpen), "▾");
    }
}
