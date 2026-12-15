//! Panels for a front end that draws their title bars itself: what each
//! bar shows, and the calls its tabs and dividers make; and the lists it
//! draws itself.
//!
//! The grid keeps a framed, empty row where each title goes (see
//! [`App::set_host_chrome`]); the front end draws the title, the tabs and
//! the info over it, and maps clicks on them back here instead of passing
//! them to [`App::handle_mouse`]. A list with a view is handed over as
//! it is drawn ([`App::set_host_panels`]), and stays in the grid too.

use super::{AgentsTab, App, ChatTab, RecordsTab, SidePanelTab, WorkflowTab};
use crate::animation::AccentSpan;
use crate::view::PaneView;
use ratatui::{layout::Rect, style::Color};

/// The panels on screen: the ones a front end can draw title bars for,
/// and the one under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Agents,
    Chat,
    Records,
    Side,
}

/// A tab of any panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneTab {
    Agents(AgentsTab),
    Chat(ChatTab),
    Records(RecordsTab),
    Side(SidePanelTab),
    /// A tab of an open workflow's panel, which takes the side panel's
    /// place in the right column
    Workflow(WorkflowTab),
}

impl PaneTab {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Agents(tab) => tab.label(),
            Self::Chat(tab) => tab.label(),
            Self::Records(tab) => tab.label(),
            Self::Side(tab) => tab.label(),
            Self::Workflow(tab) => tab.label(),
        }
    }

    /// The panel this tab belongs to.
    #[must_use]
    pub const fn pane(self) -> Pane {
        match self {
            Self::Agents(_) => Pane::Agents,
            Self::Chat(_) => Pane::Chat,
            Self::Records(_) => Pane::Records,
            Self::Side(_) | Self::Workflow(_) => Pane::Side,
        }
    }

    /// Label for bars too narrow for `label`.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Agents(tab) => tab.short_label(),
            Self::Chat(tab) => tab.short_label(),
            Self::Records(tab) => tab.short_label(),
            Self::Side(tab) => tab.short_label(),
            Self::Workflow(tab) => tab.short_label(),
        }
    }
}

/// What a panel's title bar shows: its tabs, or a title and an info text.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneChrome {
    pub pane: Pane,
    /// The whole panel, title bar and body, in screen cells
    pub area: Rect,
    /// The title bar's rows, framed and empty on the grid
    pub bar: Rect,
    pub tabs: Vec<PaneTab>,
    /// A tab drawn as its icon at the bar's end, left of the scope and
    /// expand buttons: HOST's computer, or BENCH's wrench
    pub icon_tab: Option<PaneTab>,
    /// More tabs drawn as their icons, left of `icon_tab`, from left to
    /// right: the agents panel's Archive box and Integrations plug
    pub lead_icon_tabs: Vec<PaneTab>,
    pub active: Option<PaneTab>,
    /// Where the accent border is this frame, in tab-index space over
    /// `tabs`, then `lead_icon_tabs`, then `icon_tab`: on the active tab,
    /// or swiping to it (see [`crate::animation::TabsAccent`]). `None` on a
    /// bar showing none of its tabs; [`Self::accent_span`] rests it on the
    /// active tab then.
    pub accent: Option<AccentSpan>,
    /// Shown first, for panels without tabs
    pub title: Option<String>,
    /// Shown at the right end; `info_short` stands in when it doesn't fit
    pub info: Option<String>,
    pub info_short: Option<String>,
    pub info_color: Color,
    /// Whether the bar ends in a close button, which
    /// [`App::close_pane_view`] works
    pub closable: bool,
    /// Whether the bar has a button that expands the panel to fill the
    /// screen, which [`App::expand_pane`] works; `Some(true)` while it is
    /// expanded
    pub expand: Option<bool>,
    /// Whether the bar ends in a [`crate::SideScope::BUTTON`] box, which
    /// [`App::toggle_pane_scope`] works; `Some(true)` while the panel's
    /// lists show the whole project's items rather than the active agent's
    pub scope: Option<bool>,
    /// How the bar shows its `title`
    pub title_style: TitleStyle,
    /// Whether the bar has a PLAN button, which [`App::open_pane_plan`]
    /// works: the agent on screen has a plan
    pub plan: bool,
    /// How the bar's right end, its `info` and PLAN button, shows: held
    /// back over an agent whose plan is not known yet, then faded in
    pub end: BarEnd,
}

/// How a bar's right end, its info and PLAN button, shows. The end is
/// laid out the same whichever it is, so once it shows nothing on it
/// moves.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum BarEnd {
    /// Drawn as it is
    #[default]
    Shown,
    /// Held back: the agent's plan is not known yet, so whether the bar
    /// has a PLAN button is not either. Nothing there is drawn or clicked.
    Hidden,
    /// Fading in, this far from 0 (hidden) to 1 (shown)
    Fading(f32),
}

/// How a bar shows its title.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TitleStyle {
    /// In a box with a faint edge, first on the bar
    #[default]
    Boxed,
    /// An agent's name in the middle of the bar, with no edge, so the
    /// tabs before it stay where they are whatever the name: a channel
    /// member's chat. The desktop fills the whole bar with the accent and
    /// draws everything on it in dark text.
    AgentHeader,
}

impl PaneChrome {
    /// Every tab of the bar, left to right: the accent's tab-index space.
    pub fn tab_order(&self) -> impl Iterator<Item = PaneTab> + '_ {
        self.tabs
            .iter()
            .chain(&self.lead_icon_tabs)
            .copied()
            .chain(self.icon_tab)
    }

    /// Where the accent border is: [`Self::accent`], or at rest on the
    /// active tab when that is not set.
    #[must_use]
    pub fn accent_span(&self) -> Option<AccentSpan> {
        self.accent.or_else(|| {
            let active = self.active?;
            self.tab_order()
                .position(|tab| tab == active)
                .map(AccentSpan::on)
        })
    }
}

/// Where the dividers between panels sit, as shares of the room they
/// split. `None` keeps the default share.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PaneSplits {
    /// Width of the agents column, of the panels' width
    pub agents: Option<f32>,
    /// Width of the right column, of the panels' width
    pub right: Option<f32>,
    /// Height of the record panel, of the right column's height, when the
    /// panel below shares the column
    pub records: Option<f32>,
}

impl App {
    /// Leave the panels' title bars to the front end: the grid keeps a
    /// framed, empty row for each (see [`Self::pane_chrome`]).
    pub fn set_host_chrome(&mut self, on: bool) {
        self.host.chrome = on;
    }

    #[must_use]
    pub const fn host_chrome(&self) -> bool {
        self.host.chrome
    }

    /// The title bars of the panels in the last frame, while the front end
    /// draws them.
    #[must_use]
    pub fn pane_chrome(&self) -> &[PaneChrome] {
        &self.host.pane_chrome
    }

    pub(crate) fn clear_pane_chrome(&mut self) {
        self.host.pane_chrome.clear();
    }

    pub(crate) fn push_pane_chrome(&mut self, chrome: PaneChrome) {
        self.host.pane_chrome.push(chrome);
    }

    /// Hand the lists of the side panels that have views to the front end
    /// as they are drawn ([`Self::pane_views`]), for it to draw them
    /// itself. While this is on, those rows are left blank after the
    /// frame is captured: the pointer and a copy read the view.
    pub fn set_host_panels(&mut self, on: bool) {
        self.host.panels = on;
    }

    #[must_use]
    pub const fn host_panels(&self) -> bool {
        self.host.panels
    }

    /// The lists the panels drew in the last frame, while the front end
    /// draws them ([`Self::set_host_panels`]).
    #[must_use]
    pub fn pane_views(&self) -> &[PaneView] {
        &self.host.pane_views
    }

    pub(crate) fn clear_pane_views(&mut self) {
        self.host.pane_views.clear();
    }

    /// Keep `view`, the list a panel just drew, for a front end that
    /// draws the lists.
    pub(crate) fn show_pane_view(&mut self, view: PaneView) {
        if self.host.panels {
            self.host.pane_views.push(view);
        }
    }

    /// Remember `theme` for a copy taken from a hosted panel's view.
    pub(crate) fn note_theme(&mut self, theme: &crate::Theme) {
        self.host.theme = Some(theme.clone());
    }

    /// Move the dividers between panels; the next frame lays them out so.
    pub fn set_pane_splits(&mut self, splits: PaneSplits) {
        self.host.pane_splits = splits;
    }

    #[must_use]
    pub const fn pane_splits(&self) -> PaneSplits {
        self.host.pane_splits
    }

    /// Show `tab`, as clicking it in a drawn bar does.
    pub fn select_pane_tab(&mut self, tab: PaneTab) {
        self.clear_selection();
        match tab {
            PaneTab::Agents(tab) => self.show_agents_tab(tab),
            PaneTab::Chat(tab) => {
                if tab != self.chat_tab() {
                    self.show_chat_tab(tab);
                }
            }
            PaneTab::Records(tab) => self.show_records_tab(tab),
            PaneTab::Side(tab) => self.show_side_tab(tab),
            PaneTab::Workflow(tab) => self.show_workflow_tab(tab),
        }
    }

    /// Close what covers `pane`, as its bar's close button does: on the
    /// chat, a view over it, else a channel member's chat.
    pub fn close_pane_view(&mut self, pane: Pane) {
        self.clear_selection();
        if pane == Pane::Chat {
            self.close_chat_view();
        }
    }

    /// Expand `pane` to fill the screen, or the side panel the right
    /// column, or restore it, as its bar's expand button does.
    pub fn expand_pane(&mut self, pane: Pane) {
        self.clear_selection();
        match pane {
            Pane::Chat => self.toggle_chat_expanded(),
            Pane::Side => self.toggle_side_expanded(),
            Pane::Agents | Pane::Records => {}
        }
    }

    /// Switch `pane`'s lists between the active agent's items and the
    /// whole project's, as its bar's scope box does.
    pub fn toggle_pane_scope(&mut self, pane: Pane) {
        self.clear_selection();
        if pane == Pane::Side {
            self.toggle_side_scope();
        }
    }

    /// Open the agent's plan over `pane`, as its bar's PLAN button does:
    /// the chat's only.
    pub fn open_pane_plan(&mut self, pane: Pane) {
        if pane == Pane::Chat {
            self.open_agent_plan();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selecting_a_tab_shows_it() {
        let mut app = App::new();
        app.select_pane_tab(PaneTab::Side(SidePanelTab::Trace));
        assert_eq!(app.side_tab(), SidePanelTab::Trace);

        app.select_pane_tab(PaneTab::Chat(ChatTab::Terminal));
        assert_eq!(app.chat_tab(), ChatTab::Terminal);

        app.select_pane_tab(PaneTab::Agents(AgentsTab::Roster));
        assert_eq!(app.agents_tab(), AgentsTab::Roster);

        app.select_pane_tab(PaneTab::Records(RecordsTab::Members));
        assert_eq!(app.records_tab(), RecordsTab::Members);
    }

    #[test]
    fn closing_the_chat_pane_view_uncovers_the_chat() {
        let mut app = App::new();
        app.open_detail(super::super::DetailView::Graph);
        app.close_pane_view(Pane::Chat);
        assert!(app.detail_view().is_none());
    }

    #[test]
    fn the_chat_expands_over_the_other_panels_and_back() {
        let mut app = App::new();
        app.expand_pane(Pane::Chat);
        assert!(app.chat_expanded());
        assert!(!app.swarm_panel_visible());
        assert!(!app.record_panel_visible());
        assert!(!app.sandbox_panel_visible());

        app.expand_pane(Pane::Chat);
        assert!(!app.chat_expanded());
        assert!(app.swarm_panel_visible());
        assert!(app.record_panel_visible());
        assert!(app.sandbox_panel_visible());
    }

    #[test]
    fn the_side_panel_maximizes_over_the_record_panel_and_back() {
        let mut app = App::new();
        let splits = PaneSplits {
            records: Some(0.3),
            ..PaneSplits::default()
        };
        app.set_pane_splits(splits);
        app.expand_pane(Pane::Side);
        assert!(app.side_expanded());
        assert!(!app.record_panel_visible());
        assert!(app.sandbox_panel_visible());
        assert!(app.swarm_panel_visible());

        // The chat expands over it and gives it back maximized.
        app.expand_pane(Pane::Chat);
        assert!(!app.sandbox_panel_visible());
        app.expand_pane(Pane::Chat);
        assert!(app.side_expanded());
        assert!(!app.record_panel_visible());

        app.expand_pane(Pane::Side);
        assert!(!app.side_expanded());
        assert!(app.record_panel_visible());
        assert_eq!(app.pane_splits(), splits, "the split comes back");
    }

    #[test]
    fn hiding_the_maximized_side_panel_brings_the_record_panel_back() {
        let mut app = App::new();
        app.expand_pane(Pane::Side);
        let _ = app.handle_command("/files");
        assert!(!app.side_expanded());
        assert!(app.record_panel_visible());

        let _ = app.handle_command("/files");
        app.expand_pane(Pane::Side);
        let _ = app.handle_command("/kernel");
        assert!(!app.side_expanded(), "/kernel shows the record panel");
        assert!(app.record_panel_visible());
        assert!(app.sandbox_panel_visible());
    }

    #[test]
    fn tab_labels_come_from_their_panel() {
        let tab = PaneTab::Side(SidePanelTab::Processes);
        assert_eq!(tab.label(), "PROCESSES");
        assert_eq!(tab.short_label(), "PRC");
    }
}
