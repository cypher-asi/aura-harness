//! Profile and Settings on screen: the left panel lists the app's areas,
//! the main panel shows the picked area's page, from the top of the chat
//! column down to the footer. Neither has the chat's input, plan bar or
//! queue, nor the right column.
//!
//! ```text
//! ┌──────────────┐ ┌──────────────────────────────────────┐
//! │ SETTINGS     │ │ NOTIFICATIONS                        │
//! ├──────────────┤ ├──────────────────────────────────────┤
//! │ Appearance   │ │    WHEN A LONG TURN ENDS             │
//! │▓Notifications│ │    Terminal bell          on         │
//! │ Keyboard     │ │▓   Alert after            10 s      ▓│
//! └──────────────┘ └──────────────────────────────────────┘
//!   ⌂    ☺    ⚙▓    qwen3:4b · auto thinking        ● Ready
//! ```
//!
//! The dock's icons sit in the footer lane under the left panel
//! ([`dock`]), so the left panel ends level with the main panel.
//!
//! Colors are the theme's: the picked row takes `selection` and
//! `on_selection`, a hovered one `surface_hover`. Page headings are the
//! design system's `ListHeading`s and account commands its `Button`s
//! ([`page`]).

pub(super) mod dock;
mod page;

use super::chrome::render_body_block;
use super::header::{self, PanelHeader, Title};
use super::panel_themes::PanelThemes;
use super::tabs::Tabs;
use crate::app::shell::{ScreenFocus, ShellHover};
use crate::components::ROW_INSET;
use crate::{App, Pane, Theme};
use ratatui::{layout::Rect, style::Style, Frame};

/// Draw Profile or Settings in the left column `swarm` and the chat
/// column `main`, each with its panel's theme, returning the main
/// panel's body.
pub(super) fn render_shell_screen(
    frame: &mut Frame,
    (swarm, main): (Option<Rect>, Rect),
    app: &mut App,
    themes: &PanelThemes,
) -> Rect {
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

/// The bar of `pane`, covering `area`, titled `title`; returns the body.
fn titled_panel(
    frame: &mut Frame,
    (pane, area): (Pane, Rect),
    title: &str,
    app: &mut App,
    theme: &Theme,
) -> Option<Rect> {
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
    render_body_block(frame, body, hosted, theme)
}

/// The left panel: the app's name over its areas, the picked one
/// filled. Returns where each area's row went.
fn render_area_list(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    theme: &Theme,
) -> Vec<(Rect, usize)> {
    let label = app.shell_app().label();
    let Some(body) = titled_panel(frame, (Pane::Agents, area), label, app, theme) else {
        return Vec::new();
    };
    let screen = app.shell_screen().copied().unwrap_or_default();
    let hovered = app.shell_hover();
    let colors = &theme.colors;
    let mut rows = Vec::new();
    for (index, name) in app.shell_area_names().iter().enumerate() {
        let y = body.y + 1 + u16::try_from(index).unwrap_or(u16::MAX);
        if y >= body.bottom() {
            break;
        }
        let row = Rect::new(body.x, y, body.width, 1);
        let style = if index == screen.area {
            let fill = if screen.focus == ScreenFocus::List {
                colors.selection
            } else {
                colors.surface
            };
            Style::default().fg(colors.on_selection).bg(fill)
        } else if hovered == Some(ShellHover::Area(index)) {
            Style::default()
                .fg(colors.list_primary)
                .bg(colors.surface_hover)
        } else {
            Style::default().fg(colors.list_primary)
        };
        let buffer = frame.buffer_mut();
        buffer.set_style(row, style);
        let inset = u16::try_from(ROW_INSET).unwrap_or(1).min(row.width);
        let room = usize::from(row.width - inset);
        buffer.set_stringn(row.x + inset, y, name, room, style);
        rows.push((row, index));
    }
    rows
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
    let Some(body) = titled_panel(frame, (Pane::Chat, area), title, app, theme) else {
        return (area, Vec::new());
    };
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
    let spots = page::render(frame.buffer_mut(), body, &rows, &look);
    (body, spots)
}
