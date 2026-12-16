//! The chat bar over an agent, as the front end gets it: the header with
//! whether it has a PLAN button, how it shows its title, and how its
//! right end shows while the agent's plan is not known yet.

use super::{render_panel_header, HostTab, PanelHeader};
use crate::app::{BarEnd, Pane, PaneChrome, PaneTab, TitleStyle};
use crate::{App, Theme};
use ratatui::{layout::Rect, Frame};

/// What the chat bar over an agent hands the front end beside its
/// header: whether it has a PLAN button, how it shows its title, and how
/// its right end shows. Any other bar has the default: no PLAN button, a
/// boxed title and its end shown.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::renderer) struct AgentBar {
    pub plan: bool,
    pub title: TitleStyle,
    pub end: BarEnd,
}

/// Draw the header of `pane`, which covers `area`, into `bar`; a hosted
/// one is also handed to the front end to draw over its frame. The
/// accent swipes to a tab shown since the last frame, and the screen is
/// drawn again until it rests.
pub(in crate::renderer) fn show<T: HostTab>(
    frame: &mut Frame,
    app: &mut App,
    at: (Pane, Rect, Rect),
    header: &PanelHeader<'_, T>,
    theme: &Theme,
) {
    show_agent(frame, app, at, (header, AgentBar::default()), theme);
}

/// [`show`] for a bar over an agent, handing the front end `agent` too.
pub(in crate::renderer) fn show_agent<T: HostTab>(
    frame: &mut Frame,
    app: &mut App,
    (pane, area, bar): (Pane, Rect, Rect),
    (header, agent): (&PanelHeader<'_, T>, AgentBar),
    theme: &Theme,
) {
    let tabs = &header.tabs;
    let order: Vec<PaneTab> = tabs
        .order()
        .into_iter()
        .filter_map(HostTab::pane_tab)
        .collect();
    let active = tabs.active.and_then(HostTab::pane_tab);
    let accent = app.tab_accent(pane, &order, active);
    if accent != tabs.resting_accent() {
        app.request_redraw();
    }
    render_panel_header(frame, bar, header, accent, theme);
    if header.hosted {
        let chrome = PaneChrome {
            title_style: agent.title,
            plan: agent.plan,
            end: agent.end,
            ..header.chrome((pane, area, bar), accent)
        };
        app.push_pane_chrome(chrome);
    }
}
