//! What the front end (host) draws or decides itself: the panels' title
//! bars and lists, the GRAPH canvas, the context ring at the right end of
//! the footer, the dividers between panels, the host's workspaces and
//! where each agent runs.

use super::{context_menu, host_tab, PaneChrome, PaneSplits};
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
}
