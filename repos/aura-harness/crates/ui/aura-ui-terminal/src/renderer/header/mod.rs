//! A panel's header bar: its tabs, or a title and an info cell, inside a
//! bordered frame of their own, above the panel's body.
//!
//! ```text
//! ┌──────────┬──────────┬───────────┐
//! │   CHAT   │▓TERMINAL▓│  PLANNER  │
//! └──────────┴──────────┴───────────┘
//! ```

mod draw;

use super::tabs::Tabs;
use crate::animation::AccentSpan;
use crate::app::tab_bar::{TabFit, TabLayout};
#[cfg(doc)]
use crate::app::SideScope;
use crate::app::{
    AgentsTab, ChatTab, Pane, PaneChrome, PaneTab, RecordsTab, SidePanelTab, TitleStyle,
};
use crate::components::{Button, ButtonContent};
use crate::design::ButtonSize;
use crate::renderer::text::display_width;
use crate::{App, Icon, Theme};
pub(in crate::renderer) use draw::draw_centered;
pub(super) use draw::render_panel_header;
use ratatui::{layout::Rect, style::Color, Frame};

/// Rows of a framed header bar.
const FRAMED_HEIGHT: u16 = 3;

/// Rows of a bar the front end draws (see [`crate::App::set_host_chrome`]): the
/// frame's top and an empty row. The body's top border closes it.
const HOSTED_HEIGHT: u16 = 2;

/// Shortest panel given a framed bar; shorter ones get its middle row.
const FRAMED_MIN_PANEL_HEIGHT: u16 = 6;

/// Rows of a panel's whole header bar, `hosted` or framed.
pub(super) const fn full_height(hosted: bool) -> u16 {
    if hosted {
        HOSTED_HEIGHT
    } else {
        FRAMED_HEIGHT
    }
}

/// Narrowest bar with room for a close button.
const CLOSE_MIN_WIDTH: u16 = 8;

/// Narrowest bar with room for an expand button, beside tabs or a close
/// button.
const EXPAND_MIN_WIDTH: u16 = 20;

/// Columns an expand button takes from a tabbed bar: its cell and the
/// divider before it.
const EXPAND_COLUMNS: u16 = 4;

/// The size of a bar's close, expand and scope buttons: small, a column
/// of padding each side, so each is the three-column cell [`close_cell`],
/// [`expand_cell`] and a padded [`bar_end`] cell ([`BUTTON_PADDING`]) give
/// it. A large one would need two more columns per button, taken from
/// the tabs ([`EXPAND_COLUMNS`], [`tabs_beside_expand`]).
const BUTTON_SIZE: ButtonSize = ButtonSize::Small;

/// The terminal draws these bars only where the front end doesn't (it
/// draws its own, with Carbon's icons), so their buttons show the plain
/// glyphs.
const HOSTED_ICONS: bool = false;

/// The close button, lit while `hovered`.
fn close_button(hovered: bool) -> Button {
    Button::new(ButtonContent::Icon(Icon::Close), BUTTON_SIZE).with_hover(hovered)
}

/// Narrowest bar with room for a scope button or an icon tab beside its
/// tabs.
const SCOPE_MIN_WIDTH: u16 = 20;

/// Columns a button's cell at the end of a tabbed bar from [`bar_end`]
/// adds to its label: a space on each side, or none when the tabs need
/// the room.
const BUTTON_PADDING: u16 = 2;

/// Split a panel's area into its header bar and the body below it.
/// `hosted` bars are the front end's to draw.
pub(super) fn split(area: Rect, hosted: bool) -> (Rect, Rect) {
    let height = if area.height >= FRAMED_MIN_PANEL_HEIGHT {
        full_height(hosted)
    } else {
        area.height.min(1)
    };
    let bar = Rect { height, ..area };
    let body = Rect {
        y: area.y + height,
        height: area.height - height,
        ..area
    };
    (bar, body)
}

/// The cells of `bar`'s close button: `✕` with a space on each side,
/// against the right border on the row with the labels.
pub(super) fn close_cell(bar: Rect) -> Option<Rect> {
    if bar.width < CLOSE_MIN_WIDTH || bar.height == 0 {
        return None;
    }
    Some(Rect::new(bar.right() - 4, label_row(bar), 3, 1))
}

/// The cells of `bar`'s expand button, a small button like the close
/// button: beside a close button, left of its cell; otherwise a cell of
/// its own against the right border, after the tabs' last divider.
///
/// ```text
/// │ src/main.rs    100 LINES ⤢  ✕ │
/// │  CHAT  │ TERMINAL │ GRAPH │ ⤢ │
/// ```
pub(super) fn expand_cell(bar: Rect, beside_close: bool) -> Option<Rect> {
    if bar.width < EXPAND_MIN_WIDTH || bar.height == 0 {
        return None;
    }
    let row = label_row(bar);
    Some(if beside_close {
        Rect::new(bar.right() - 7, row, 3, 1)
    } else {
        Rect::new(bar.right() - 4, row, 3, 1)
    })
}

/// The width a tabbed bar leaves its tabs when it ends in an expand
/// button: the tab layout for this width puts the last divider before
/// the button's cell.
pub(super) fn tabs_beside_expand(bar: Rect) -> u16 {
    if expand_cell(bar, false).is_some() {
        bar.width - EXPAND_COLUMNS
    } else {
        bar.width
    }
}

/// Where the buttons at the right end of a tabbed bar fall, and the
/// columns they leave its tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BarEnd {
    /// Width to lay the tabs out in: their last divider is the one before
    /// the first button
    pub tabs: u16,
    pub icon: Option<Rect>,
    /// The cells of more icon tabs, left of `icon`, from left to right
    /// (see [`bar_end`]); as many as asked for, or none on a bar too
    /// narrow for icons
    pub leads: Vec<Rect>,
    pub scope: Option<Rect>,
    pub expand: Option<Rect>,
}

/// The buttons at the right end of a tabbed bar that asks for icon tabs,
/// a scope button, an expand button or any of them, each a cell after a
/// divider of its own: the expand button against the border, the scope
/// button left of it, the icon left of that, and the `leads`, more icon
/// tabs from left to right, left of the icon: the side panel's PROCESSES
/// pulse before HOST's computer, or the agents panel's Archive box and
/// Integrations plug before BENCH's wrench.
///
/// ```text
/// │FILES│REPO │TRACE│TASKS│ ∿ │ 🖥  │ * │ ⤢ │
/// │FLS │REPO│TRC │TSK │∿│🖥 │*│⤢│
/// ```
///
/// The cells are padded unless the tabs, laid out by `layout` for the
/// width left to them, would then need their three-letter labels or not
/// fit at all; then they shrink to their glyphs, and on a bar too narrow
/// even for that the expand button goes. A bar too narrow for the others
/// alone keeps them padded and clips its tabs; under [`SCOPE_MIN_WIDTH`]
/// it has no buttons.
pub(super) fn bar_end<T: Copy + PartialEq>(
    bar: Rect,
    leads: &[&str],
    (icon, scope, expand): (Option<&str>, bool, bool),
    layout: impl Fn(u16) -> TabLayout<T>,
) -> BarEnd {
    let room = bar.width >= SCOPE_MIN_WIDTH && bar.height > 0;
    let width_of = |icon: &str| u16::try_from(display_width(icon)).unwrap_or(u16::MAX);
    let icon = icon.filter(|_| room).map(width_of);
    let leads: Vec<u16> = if room {
        leads.iter().map(|lead| width_of(lead)).collect()
    } else {
        Vec::new()
    };
    let icon = (icon, leads.as_slice());
    let scope = scope && room;
    let expand = expand && bar.width >= EXPAND_MIN_WIDTH && bar.height > 0;
    let end = |(expand, padding)| lay_out_end(bar, (icon, scope, expand), padding);
    let fits = |end: &BarEnd, full: bool| {
        let tabs = layout(end.tabs);
        tabs.fits(end.tabs) && !(full && tabs.fit == TabFit::Short)
    };
    // Full labels come before padded buttons: tight buttons that leave
    // the tabs room for their whole labels win over padded ones beside
    // three-letter labels. Failing that, padded buttons without the
    // expand button leave the tabs about the room of tight ones with it,
    // so the expand button goes only once those fail too.
    let keeping_expand = [(expand, BUTTON_PADDING), (expand, 0)];
    keeping_expand
        .into_iter()
        .map(end)
        .find(|end| fits(end, true))
        .or_else(|| {
            [(expand, BUTTON_PADDING), (expand, 0), (false, 0)]
                .into_iter()
                .map(end)
                .find(|end| fits(end, false))
        })
        .unwrap_or_else(|| lay_out_end(bar, (icon, scope, false), BUTTON_PADDING))
}

/// [`BarEnd`] for the buttons asked for, the icon by its width, each
/// `padding` columns wider than its label.
fn lay_out_end(
    bar: Rect,
    ((icon, leads), scope, expand): ((Option<u16>, &[u16]), bool, bool),
    padding: u16,
) -> BarEnd {
    let row = label_row(bar);
    // The column right of the next button's cell, from the right border.
    let mut right = bar.right().saturating_sub(1);
    let mut place = |label: Option<u16>| {
        label.map(|label| {
            let cell = label + padding;
            let x = right.saturating_sub(cell);
            right = x.saturating_sub(1);
            Rect::new(x, row, cell, 1)
        })
    };
    let expand = place(expand.then_some(1));
    let scope = place(scope.then_some(1));
    let icon = place(icon);
    // Placed from the right, so the rightmost lead first.
    let mut leads: Vec<Rect> = leads
        .iter()
        .rev()
        .filter_map(|&lead| place(Some(lead)))
        .collect();
    leads.reverse();
    BarEnd {
        tabs: (right + 1).saturating_sub(bar.x).min(bar.width),
        icon,
        leads,
        scope,
        expand,
    }
}

/// The row of `bar` its labels are drawn on.
const fn label_row(bar: Rect) -> u16 {
    if bar.height >= FRAMED_HEIGHT {
        bar.y + 1
    } else {
        bar.y
    }
}

/// A bar's expand button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ExpandButton {
    /// Whether the panel fills the screen, or the column, so the button
    /// restores it
    pub expanded: bool,
    pub hovered: bool,
    /// Where it is drawn, from [`expand_cell`] or [`bar_end`]; `None` on
    /// a bar too narrow for it
    pub cell: Option<Rect>,
}

impl ExpandButton {
    /// The [`Button`] it draws: [`Icon::Maximize`], or [`Icon::Restore`]
    /// while expanded, lit under the pointer.
    pub(super) fn button(&self) -> Button {
        let icon = if self.expanded {
            Icon::Restore
        } else {
            Icon::Maximize
        };
        Button::new(ButtonContent::Icon(icon), BUTTON_SIZE).with_hover(self.hovered)
    }
}

/// A bar's scope button, [`SideScope::BUTTON`], lit while the panel's
/// lists show the whole project's items rather than the active agent's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ScopeButton {
    pub on: bool,
    pub hovered: bool,
    /// Where it is drawn, from [`bar_end`]; `None` on a bar too narrow
    /// for it
    pub cell: Option<Rect>,
}

impl ScopeButton {
    /// The [`Button`] it draws: its mark, which is not one of the icons,
    /// lit under the pointer.
    pub(super) fn button(&self) -> Button {
        let mark = ButtonContent::Mark(crate::app::SideScope::BUTTON, None);
        Button::new(mark, BUTTON_SIZE).with_hover(self.hovered)
    }
}

/// Text for a header's info cell. `short` stands in when `text` does not
/// fit.
pub(super) struct HeaderInfo {
    pub text: String,
    pub short: String,
    pub color: Color,
}

impl HeaderInfo {
    /// `4 AGENTS`, shortened to `4`.
    pub(super) fn count(count: impl std::fmt::Display, unit: &str, color: Color) -> Self {
        Self {
            text: format!("{count} {unit}"),
            short: count.to_string(),
            color,
        }
    }
}

/// A header bar's title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Title<'a> {
    /// What the panel shows, in capitals as the tab labels are:
    /// `REVIEWER`, `COMPARE 2`, `RECORD #60`
    Name(&'a str),
    /// A file's or an image's path, as it is, since case matters in a
    /// path: `src/main.rs`
    Path(&'a str),
}

impl Title<'_> {
    /// The title as the bar shows it.
    pub(super) fn shown(self) -> String {
        match self {
            Self::Name(name) => name.to_uppercase(),
            Self::Path(path) => path.to_string(),
        }
    }
}

/// What a panel shows in its header bar.
pub(super) struct PanelHeader<'a, T> {
    /// The bar's tabs, none for a bar with a title
    pub tabs: Tabs<T>,
    /// Drawn on the left of the info cell, for panels without tabs
    pub title: Option<Title<'a>>,
    pub info: Option<HeaderInfo>,
    /// A close button at the right end, `Some(true)` while the pointer is
    /// over it
    pub close: Option<bool>,
    /// An expand button at the right end, left of any close button. A
    /// tabbed bar lays out its tabs in [`tabs_beside_expand`] columns, or
    /// [`bar_end`]'s beside a scope button.
    pub expand: Option<ExpandButton>,
    /// A scope button at the right end of a tabbed bar, left of any
    /// expand button; the bar lays out its tabs in [`bar_end`]'s columns.
    pub scope: Option<ScopeButton>,
    /// Whether the front end draws the bar: the grid keeps only its frame
    pub hosted: bool,
}

/// A tab of a header bar, as the front end names it.
pub(super) trait HostTab: Copy + PartialEq {
    fn pane_tab(self) -> Option<PaneTab>;
}

impl HostTab for () {
    fn pane_tab(self) -> Option<PaneTab> {
        None
    }
}

impl HostTab for AgentsTab {
    fn pane_tab(self) -> Option<PaneTab> {
        Some(PaneTab::Agents(self))
    }
}

impl HostTab for ChatTab {
    fn pane_tab(self) -> Option<PaneTab> {
        Some(PaneTab::Chat(self))
    }
}

impl HostTab for RecordsTab {
    fn pane_tab(self) -> Option<PaneTab> {
        Some(PaneTab::Records(self))
    }
}

impl HostTab for SidePanelTab {
    fn pane_tab(self) -> Option<PaneTab> {
        Some(PaneTab::Side(self))
    }
}

impl<T: HostTab> PanelHeader<'_, T> {
    /// What the front end draws for this bar of `pane`, which covers
    /// `area`, the accent where `accent` puts it.
    pub(super) fn chrome(
        &self,
        (pane, area, bar): (Pane, Rect, Rect),
        accent: Option<AccentSpan>,
    ) -> PaneChrome {
        let tabs = &self.tabs;
        PaneChrome {
            pane,
            area,
            bar,
            tabs: tabs
                .layout
                .cells
                .iter()
                .filter_map(|cell| cell.tab.pane_tab())
                .collect(),
            icon_tab: tabs.icon_tab.and_then(|icon| icon.tab.pane_tab()),
            lead_icon_tabs: tabs
                .lead_icons
                .iter()
                .filter_map(|icon| icon.tab.pane_tab())
                .collect(),
            active: tabs.active.and_then(HostTab::pane_tab),
            accent,
            title: self.title.map(Title::shown),
            info: self.info.as_ref().map(|info| info.text.clone()),
            info_short: self.info.as_ref().map(|info| info.short.clone()),
            info_color: self.info.as_ref().map_or(Color::Reset, |info| info.color),
            closable: self.close.is_some(),
            expand: self.expand.map(|button| button.expanded),
            scope: self.scope.map(|button| button.on),
            title_style: TitleStyle::Boxed,
            plan: false,
        }
    }
}

/// What the chat bar over an agent hands the front end beside its
/// header: whether it has a PLAN button, and how it shows its title.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct AgentBar {
    pub plan: bool,
    pub title: TitleStyle,
}

/// Draw the header of `pane`, which covers `area`, into `bar`; a hosted
/// one is also handed to the front end to draw over its frame. The
/// accent swipes to a tab shown since the last frame, and the screen is
/// drawn again until it rests.
pub(super) fn show<T: HostTab>(
    frame: &mut Frame,
    app: &mut App,
    at: (Pane, Rect, Rect),
    header: &PanelHeader<'_, T>,
    theme: &Theme,
) {
    show_agent(frame, app, at, (header, AgentBar::default()), theme);
}

/// [`show`] for a bar over an agent, handing the front end `agent` too.
pub(super) fn show_agent<T: HostTab>(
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
            ..header.chrome((pane, area, bar), accent)
        };
        app.push_pane_chrome(chrome);
    }
}

#[cfg(test)]
mod tests;
