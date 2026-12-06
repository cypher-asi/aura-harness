//! The plan bar, straight under the Chat body: the plan the agent on
//! screen works to, on one row shared by the to-do drawer, the benchmark
//! panel and the queued messages under it, and there whether or not any
//! of those show. It sits in the same column of borders: the Chat body's
//! bottom border is the line above it, its own bottom border the line
//! above whatever comes next.
//!
//! ```text
//! ├──────────────────────────────────────────────┤
//! │ ●  Fix the footer links                  3/5 │
//! │    plan · building                           │
//! ├──────────────────────────────────────────────┤
//! │ ▾  Working on 2 active · 1 done           —  │
//! ```
//!
//! Its two rows give the plan's name and progress, then `plan`, with
//! where the software factory stands when it builds it. The progress is
//! the steps done, then the share of the step under way while it has
//! finished sub-work (`3/5 · 50%`, [`PlanView::progress_label`]). Under the
//! pointer both take the hover color; a click opens the plan over the
//! chat. The bar records where it went on the [`App`] for the mouse.
//!
//! It is laid out as a to-do drawer item is, so it lines up with the
//! drawer under it: the same list row and detail row, its dot marked to
//! be centred across the icon column where the front end draws icons
//! ([`StatusIcon::hosted`]), its count where the drawer header's last
//! button ends. At a front end's taller list pitch its lines are at the
//! drawer's two-line pitch ([`DockPitch`]) and it records itself as a
//! band (`App::dock_band`), so its rows, and the hover fill, run from
//! one border line to the other and from the stroke above to the one
//! below. In a terminal nothing is recorded and every line is a row.

use super::chrome::{join_above, stacked_block, Scene};
use super::list_drawer::DockPitch;
use crate::components::{
    cell_style, content_text, detail_row, list_secondary, wrap_name, wrapped_list_row, CellState,
    StatusDot, StatusIcon,
};
use crate::events::PlanView;
use crate::{App, Theme};
use ratatui::{layout::Rect, text::Line, Frame};
use zui::{Node, State};

/// Rows the border adds: only the bottom one, since the Chat body's
/// bottom border sits on top.
const BORDER_ROWS: u16 = 1;

/// Rows the bar wants for a column `width` wide: the name, wrapped, then
/// where the factory stands with it, at the list pitch, and the bottom
/// border. None when there is no plan to show.
#[must_use]
pub(super) fn height(app: &App, width: u16) -> u16 {
    let Some(plan) = app.plan_bar_plan() else {
        return 0;
    };
    let lines = row_count(plan, usize::from(width.saturating_sub(2)));
    let pitch = DockPitch::of(app.list_pitch());
    pitch.rows_for_lines(lines).saturating_add(BORDER_ROWS)
}

/// Name rows plus the detail row. The progress keeps the same room on
/// every name row, so a long name wraps once.
fn row_count(plan: &PlanView, width: usize) -> usize {
    let end = plan.progress_label().chars().count() + 2;
    wrap_name(width, 0, &plan.name, end).len() + 1
}

/// Render the bar into `area`, which [`height`] sized, and record where
/// its rows went, with the plan's path, and at a taller pitch its band.
/// A screen too short for it draws the rows that fit above the border.
pub(super) fn render(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let Some(plan) = app.plan_bar_plan() else {
        app.set_plan_bar_row(None);
        return;
    };
    if area.height < BORDER_ROWS + 1 || area.width < 6 {
        app.set_plan_bar_row(None);
        return;
    }
    let block = stacked_block(theme);
    let inner = block.inner(area);
    let hovered = app.plan_bar_hovered();
    let lines = plan_lines(
        plan,
        usize::from(inner.width),
        theme,
        (hovered, app.host_icons()),
    );
    let path = plan.path.clone();
    let drawn = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .min(inner.height);
    let mut scene = Scene::new(area, theme);
    scene.place(area, Node::column().class("ground"));
    block.place(&mut scene, area);
    if hovered {
        let lit = Rect {
            height: drawn,
            ..inner
        };
        scene.place(
            lit,
            Node::column().class("ground").state(State::Hover, true),
        );
    }
    scene.lines(inner, &lines);
    scene.draw(frame.buffer_mut());
    join_above(frame.buffer_mut(), area, theme);
    app.set_plan_bar_row(Some((inner, path)));
    app.dock_band(frame.buffer_mut(), (area, inner), (drawn, Vec::new()));
}

/// The plan's rows, each `width` columns wide: a dot, since a click opens
/// the plan and does not fold a list, then the name wrapped under itself
/// with the progress at the right of the first row, then `plan`. Where
/// the front end draws icons (`icons`), the dot is centred across the
/// icon column, as a to-do's is.
fn plan_lines(
    plan: &PlanView,
    width: usize,
    theme: &Theme,
    (hovered, icons): (bool, bool),
) -> Vec<Line<'static>> {
    let count = plan.progress_label();
    let dot = StatusDot::Waiting;
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme)).hosted(icons);
    let cell = cell_style(theme, CellState::of(false, hovered), content_text(theme));
    let names = wrap_name(width, 0, &plan.name, count.chars().count() + 2);
    let mut lines = wrapped_list_row(width, 0, icon, &names, cell, Some(&count));
    let detail = match plan.stage.as_deref() {
        Some(stage) => format!("plan · {}", stage.to_lowercase()),
        None => "plan".to_string(),
    };
    let bg = hovered.then_some(theme.colors.surface_hover);
    lines.push(detail_row(
        width,
        "",
        &detail,
        (bg, list_secondary(theme)),
        theme,
    ));
    lines
}

#[cfg(test)]
mod tests;
