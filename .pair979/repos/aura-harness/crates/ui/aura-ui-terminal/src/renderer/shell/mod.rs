//! Profile, Dev and Settings on screen: the left panel lists the app's
//! areas, the main panel shows the picked area's page, from the top of
//! the chat column down to the footer. None has the chat's input, plan
//! bar or queue, nor the right column.
//!
//! ```text
//! ┌──────────────┐ ┌──────────────────────────────────────┐
//! │ SETTINGS     │ │ NOTIFICATIONS                        │
//! ├──────────────┤ ├──────────────────────────────────────┤
//! │   Appearance │ │    WHEN A LONG TURN ENDS             │
//! │▓  Notificati▓│ │ ●  Terminal bell  on                 │
//! │   Keyboard   │ │▓   Alert after  10 s                ▓│
//! └──────────────┘ └──────────────────────────────────────┘
//!   ⌂    ☺    λ    ⚙▓    qwen3:4b · auto        ● Ready
//! ```
//!
//! The dock's icons sit in the footer lane under the left panel
//! ([`dock`]), so the left panel ends level with the main panel.
//!
//! Both panels are lists of the design system's shared rows, as CHANNELS
//! is: each area and each page row a [`ListItem`](crate::view::ListItem),
//! each page heading a `ListHeading`, built into a [`ListView`] and drawn
//! through the panel [`Body`] at the list pitch ([`App::list_rows`]), so
//! their rows are as tall, as padded and as lit as every other list's.
//! The page's rows are built in [`page`]. Dev's Features page is the
//! release feed instead, a zui component drawn by [`features`], and
//! Profile's Billing page is one drawn by [`billing`].

mod billing;
pub(super) mod dock;
mod features;
mod note_editor;
mod notes;
mod page;
mod sidekick;

use super::chrome::{render_body_block, Body, ScrollView};
use super::header::{self, PanelHeader, Title};
use super::panel_themes::PanelThemes;
use super::tabs::Tabs;
use crate::app::follow_selection;
use crate::app::shell::{ScreenFocus, ShellHover};
use crate::components::{CellState, StatusIcon};
use crate::view::{ListItem, ListRow, ListView};
use crate::{App, Pane, ShellApp, Theme};
use ratatui::{layout::Rect, Frame};

/// Draw Profile or Settings in the left column `swarm` and the chat
/// column `main`, each with its panel's theme, returning the main
/// panel's body.
pub(super) fn render_shell_screen(
    frame: &mut Frame,
    (swarm, main): (Option<Rect>, Rect),
    app: &mut App,
    themes: &PanelThemes,
) -> Rect {
    if app.shell_app() == ShellApp::Notes {
        return notes::render(frame, (swarm, main), app, themes);
    }
    app.set_panel_areas(crate::app::PanelAreas {
        swarm,
        chat: Some(main),
        ..crate::app::PanelAreas::default()
    });
    let list = swarm.map_or_else(Vec::new, |swarm| {
        render_area_list(frame, swarm, app, &themes.left)
    });
    let (body, rows) = render_page_panel(frame, main, app, &themes.main);
    app.set_shell_rows(list, rows);
    body
}

/// The bar of `pane`, covering `area`, titled `title`; returns the
/// bordered body under the bar and the inside of its border. An
/// integration's page is titled the same way (`integration_page`).
pub(super) fn titled_panel(
    frame: &mut Frame,
    (pane, area): (Pane, Rect),
    title: &str,
    app: &mut App,
    theme: &Theme,
) -> Option<(Rect, Rect)> {
    let hosted = app.host_chrome();
    let (bar, body) = header::split(area, hosted);
    let bar_header = PanelHeader::<()> {
        tabs: Tabs::untabbed(bar.width),
        title: Some(Title::Name(title)),
        info: None,
        close: None,
        expand: None,
        scope: None,
        hosted,
    };
    header::show(frame, app, (pane, area, bar), &bar_header, theme);
    render_body_block(frame, body, hosted, theme).map(|inner| (body, inner))
}

/// Draw `rows`, a whole list, inside `inner`, the border of `panel`,
/// scrolled so row `keep` shows, as every panel list is drawn: its rows
/// cut to the list pitch, its icons the front end's when it draws them,
/// its scrollbar on the border. Returns each drawn row's full-width
/// line with the row's index.
///
/// Every row here is one line (no item has a row under its name, no
/// heading a blank row), so row `first + k` is drawn on line `k`.
pub(super) fn draw_list(
    frame: &mut Frame,
    (panel, inner): (Rect, Rect),
    (rows, keep): (Vec<ListRow>, usize),
    app: &mut App,
    theme: &Theme,
) -> Vec<(Rect, usize)> {
    let body = Body::list(app, panel, inner);
    let area = body.rows();
    let total = rows.len();
    let first = follow_selection(0, keep, body.visible(), total);
    let shown: Vec<ListRow> = rows.into_iter().skip(first).take(body.visible()).collect();
    let spots = (first..first + shown.len())
        .zip(area.y..area.bottom())
        .map(|(index, y)| (Rect::new(area.x, y, area.width, 1), index))
        .collect();
    let list = ListView {
        rows: shown,
        first,
        total,
        ..ListView::default()
    }
    .with_icons(app.host_icons());
    let scroll = ScrollView {
        total,
        visible: body.visible(),
        first,
    };
    body.draw(frame, &list.lines(area.width, theme), scroll, theme);
    spots
}

/// The left panel: the app's name over its areas, each a list item, the
/// picked one lit as CHANNELS lights the open channel. Returns where each
/// area's row went.
fn render_area_list(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    theme: &Theme,
) -> Vec<(Rect, usize)> {
    let label = app.shell_app().label();
    let Some(panel) = titled_panel(frame, (Pane::Agents, area), label, app, theme) else {
        return Vec::new();
    };
    let screen = app.shell_screen().copied().unwrap_or_default();
    let rows = area_rows(
        app.shell_area_names(),
        screen.area,
        app.shell_hover(),
        theme,
    );
    draw_list(frame, panel, (rows, screen.area), app, theme)
}

/// The areas `names` as list items: `picked` selected, the one under the
/// pointer hovered, each with a blank icon column.
fn area_rows(
    names: &[&str],
    picked: usize,
    hover: Option<ShellHover>,
    theme: &Theme,
) -> Vec<ListRow> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let state = CellState::of(index == picked, hover == Some(ShellHover::Area(index)));
            let icon = StatusIcon::new("", theme.colors.muted);
            ListRow::Item(ListItem::new(state, icon, *name))
        })
        .collect()
}

/// The main panel: the picked area's name over its page. Returns its
/// body and where each row that can be picked went.
fn render_page_panel(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    theme: &Theme,
) -> (Rect, Vec<(Rect, usize)>) {
    let screen = app.shell_screen().copied().unwrap_or_default();
    let title = app
        .shell_area_names()
        .get(screen.area)
        .copied()
        .unwrap_or_default();
    let Some(panel) = titled_panel(frame, (Pane::Chat, area), title, app, theme) else {
        return (area, Vec::new());
    };
    if app.shell_app() == ShellApp::Dev {
        let spots = features::draw(frame, panel.1, app, theme);
        return (panel.1, spots);
    }
    if app.is_billing_page() {
        let spots = billing::draw(frame, panel.1, app, theme);
        return (panel.1, spots);
    }
    let rows = app.shell_page_rows();
    let picked = (screen.focus == ScreenFocus::Page).then_some(screen.row);
    let hovered = match app.shell_hover() {
        Some(ShellHover::Row(row)) => Some(row),
        _ => None,
    };
    let look = page::Look {
        picked,
        hovered,
        theme,
    };
    let list = page::list_rows(&rows, &look);
    let spots = draw_list(frame, panel, (list, picked.unwrap_or(0)), app, theme);
    let pickable = spots
        .into_iter()
        .filter(|&(_, index)| rows.get(index).and_then(|row| row.action()).is_some())
        .collect();
    (panel.1, pickable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picked_area_is_selected_and_the_hovered_one_hovered() {
        let theme = Theme::cyber();
        let rows = area_rows(&["A", "B", "C"], 1, Some(ShellHover::Area(2)), &theme);
        let states: Vec<CellState> = rows
            .iter()
            .filter_map(|row| row.item().map(|item| item.state))
            .collect();
        assert_eq!(
            states,
            [CellState::Normal, CellState::Selected, CellState::Hovered]
        );
        let item = rows[0].item().unwrap();
        assert_eq!(item.name, "A");
        assert_eq!(item.second, None);
    }
}
