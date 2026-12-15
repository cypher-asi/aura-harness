//! The queued-messages panel, between the Chat body and the input, in
//! the same column of borders: the Chat body's bottom border is the line
//! above it, its own bottom border the line above the input. It is a
//! list drawer, drawn as the to-do drawer is (`super::list_drawer`).
//!
//! ```text
//! ├──────────────────────────────────────────────────┤
//! │ ▾  QUEUE  3 queued · 2 from agents  +1 more   —  │
//! │ ●  RE36 replied: Parser done                     │
//! │    reply from RE36, Reviewer                     │
//! │ ●  Fix the footer              → Send Now  ✎  ✕  │
//! │    your message                                  │
//! ├──────────────────────────────────────────────────┤
//! ```
//!
//! The header is the panel's foldable heading, QUEUE
//! (`list_drawer::Header`). It gives the count, from agents and commands after it, and at
//! the right `+N more` while entries are off screen and the toggle, `—`
//! to fold the panel to the header, `+` to open it. Each entry takes two
//! rows ([`rows`]): its headline in the list's first tier, then in the
//! second what it is and who sent it. The
//! entry under the pointer, or the one the keyboard is on, fills both
//! rows and shows its actions on the first. Only messages have `✎`. Past
//! [`MAX_VISIBLE_ROWS`] entries the rows on screen follow the keyboard.
//! While an entry is dragged it stays lit and a rail marks where it
//! lands, down both rows.
//!
//! A click on `+N more` expands the panel to [`EXPANDED_ENTRIES`] entries,
//! with a `Show less` row (`list_drawer::show_less_line`)
//! under the last; it takes the panel back to its first view. Expanded,
//! `+N more` and the wheel show the next entries.
//!
//! ```text
//! │ ▾  QUEUE  10 queued                 +1 more   —  │
//! │ ●  m1                                            │
//! │    your message                                  │
//! │    …                                             │
//! │ ●  m9                                            │
//! │    your message                                  │
//! │    Show less                                     │
//! ```
//!
//! At a front end's taller list pitch the panel keeps the footprint its
//! rows give it on the grid, its header and `Show less` single-line rows
//! and each entry's lines at the two-line pitch, so it shows fewer
//! entries, and records itself as a band (`list_drawer::DockPitch`). The
//! header and `Show less` fill under the pointer.
//!
//! The panel records where it drew its header, entries and actions on
//! the [`App`] for the mouse.

mod actions;
mod rows;
mod view;

use super::agents::projects::DROP_RAIL;
use super::chrome::stacked_block;
use super::hud::truncate;
use super::input::join_divider;
use super::list_drawer::{self, DockPitch, ITEM_ROWS};
use super::text::display_width;
use crate::animation::AURA_WIDTH;
use crate::app::queue_panel::{QueueAreas, QueuePart, QueueRowArea, QueueSpot, MAX_VISIBLE_ROWS};
use crate::app::DockList;
use crate::components::{detail_row, icon_lead, list_primary, StatusDot, StatusIcon, ROW_INSET};
use crate::{App, FoldExtent, Theme};
use actions::{action_rects, action_spans, ACTIONS_WIDTH};
use aura_ui_widgets::zui_look::{cell_lines, frame as zui_frame};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    Frame,
};

/// Rows the border adds: only the bottom one, since the Chat body's
/// bottom border sits on top.
const BORDER_ROWS: u16 = 1;
/// What the panel's heading reads, drawn QUEUE.
const LABEL: &str = "Queue";
/// Narrowest text the row keeps beside its actions; narrower rows leave
/// the actions to the keyboard.
const MIN_TEXT_WIDTH: u16 = 8;

/// Rows the panel wants: none for an empty queue, the header alone when
/// folded, else the header and two rows per entry on screen (the header
/// counts the rest), and `Show less` under them while expanded.
#[must_use]
pub(super) fn height(app: &App) -> u16 {
    let len = app.queue().len();
    // With no agent on screen there is no agent's queue to show.
    if len == 0 || app.no_agent_on_screen() {
        return 0;
    }
    if app.queue_collapsed() {
        return BORDER_ROWS + 1;
    }
    let pitch = DockPitch::of(app.list_pitch());
    let shown = len.min(max_shown(app, pitch));
    pitch
        .rows_for(units(pitch, shown, expanded(app)))
        .saturating_add(BORDER_ROWS)
}

/// Units `entries` entries take under the header, and `Show less` under
/// them when `less`.
fn units(pitch: DockPitch, entries: usize, less: bool) -> usize {
    entries * entry_units(pitch) + usize::from(less) * pitch.single()
}

/// Units an entry takes: its two lines.
fn entry_units(pitch: DockPitch) -> usize {
    ITEM_ROWS * pitch.line()
}

/// Whether the panel is open and expanded, with a `Show less` row.
fn expanded(app: &App) -> bool {
    app.queue_expanded() && !app.queue_collapsed()
}

/// Entries the panel shows at most, as many as fit at `pitch` in the
/// rows the grid gives them: [`MAX_VISIBLE_ROWS`] entries' rows in its
/// first view, and once `+N more` expanded it the rows any list drawer
/// takes expanded, `Show less` under them. A taller pitch keeps the
/// panel's footprint and shows fewer.
fn max_shown(app: &App, pitch: DockPitch) -> usize {
    let room = if expanded(app) {
        pitch
            .cap(list_drawer::MAX_LOADED_ROWS)
            .saturating_sub(pitch.single())
    } else {
        pitch.cap(MAX_VISIBLE_ROWS * ITEM_ROWS)
    };
    (room / entry_units(pitch).max(1)).max(1)
}

/// How the entry at one row is drawn.
#[derive(Clone, Copy)]
struct RowLook {
    selected: bool,
    lit: bool,
    drop_target: bool,
    hovered_part: Option<QueuePart>,
    /// Whether the front end draws the icons itself
    icons: bool,
}

/// Render the panel into `area`, which [`height`] sized, and record where
/// its parts went.
pub(super) fn render(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let len = app.queue().len();
    if len == 0 || app.no_agent_on_screen() || area.height < BORDER_ROWS + 1 || area.width < 6 {
        app.set_queue_areas(QueueAreas::default());
        app.set_dock_view(DockList::Queue, None);
        return;
    }
    let block = stacked_block(theme);
    let inner = block.inner(area);
    zui_frame::clear(frame.buffer_mut(), area);
    block.draw(frame.buffer_mut(), area, theme);
    join_divider(frame, area, theme);

    let header = Rect { height: 1, ..inner };
    let pitch = DockPitch::of(app.list_pitch());
    // While expanded, room under the entries is kept for `Show less`.
    let less = expanded(app);
    let room = pitch
        .room(inner.height)
        .saturating_sub(units(pitch, 0, less));
    let room = room / entry_units(pitch).max(1);
    // A panel cut down to its header has no row for an entry, so its
    // `+N more` counts them all.
    let shown = if app.queue_collapsed() || inner.height <= 1 {
        0
    } else {
        len.min(max_shown(app, pitch)).min(room.max(1))
    };
    let hidden = if app.queue_collapsed() {
        0
    } else {
        len - shown
    };
    let heading = heading(app, hidden, theme);
    let cells = heading.draw(frame, app, (header, extent(app)), theme);
    let entry_rows = u16::try_from(shown * ITEM_ROWS).unwrap_or(u16::MAX);
    let entries_bottom = inner
        .bottom()
        .saturating_sub(u16::from(less))
        .min(header.bottom().saturating_add(entry_rows))
        .max(header.bottom());
    let rows = render_entries(frame, app, (header, entries_bottom, shown), theme);
    let less = render_less(frame, app, (header, &rows, inner.bottom()), theme);
    let first = app.queue_first_visible(shown);
    app.set_dock_view(DockList::Queue, view::dock_view(&rows, first));
    // Before the band copies the rows, so it holds the selection too.
    app.track_docked_selection(DockList::Queue, frame.buffer_mut());
    app.highlight_docked_selection(frame.buffer_mut(), inner, theme);
    dock(frame, app, (area, inner), (&rows, less));
    let areas = QueueAreas {
        header: Some(header),
        more: cells.more.map(|cell| list_drawer::cell_at(header, cell)),
        less,
        rows,
    };
    app.set_queue_areas(areas);
}

/// Record the panel in `area`, its rows `inner`, as a band of its
/// header, the entries drawn in `rows` and `Show less` at `less`, the
/// header and `Show less` its headings. Its rows stop under the last one
/// drawn where the panel has rows to spare, so the lines keep their
/// pitch.
fn dock(
    frame: &mut Frame,
    app: &mut App,
    (area, inner): (Rect, Rect),
    (rows, less): (&[QueueRowArea], Option<Rect>),
) {
    let pitch = DockPitch::of(app.list_pitch());
    let lines: u16 = rows.iter().map(|area| area.row.height).sum();
    let units = usize::from(lines) * pitch.line() + usize::from(less.is_some()) * pitch.single();
    let band = Rect {
        height: inner.height.min(pitch.rows_open(units)),
        ..inner
    };
    let mut heads = vec![0];
    heads.extend(less.map(|row| row.y - inner.y));
    let shown = 1 + lines + u16::from(less.is_some());
    app.dock_band(frame.buffer_mut(), (area, band), (shown, heads));
}

/// Draw `Show less` straight under the last entry drawn in `rows`, above
/// `bottom`, while the panel is expanded, and return where it went. A
/// click on it takes the panel back to its first view, so it is part of
/// the panel's collapsible.
fn render_less(
    frame: &mut Frame,
    app: &mut App,
    (header, rows, bottom): (Rect, &[QueueRowArea], u16),
    theme: &Theme,
) -> Option<Rect> {
    if !expanded(app) {
        return None;
    }
    let y = rows
        .last()
        .map_or(header.bottom(), |area| area.row.bottom());
    if y >= bottom {
        return None;
    }
    let row = Rect {
        y,
        height: 1,
        ..header
    };
    let hovered = app.queue_hover() == Some(QueueSpot::Less);
    let line = list_drawer::show_less_line(hovered, theme);
    let ground = if hovered {
        Style::default().bg(theme.colors.surface_hover)
    } else {
        Style::default()
    };
    cell_lines::paragraph_on(frame.buffer_mut(), row, line, ground);
    list_drawer::note_drawer_hit(app, LABEL, (header, row), extent(app));
    Some(row)
}

/// How far the panel is open: folded to its header, expanded by `+N
/// more`, or at its first view.
fn extent(app: &App) -> FoldExtent {
    if app.queue_collapsed() {
        FoldExtent::Folded
    } else if expanded(app) {
        FoldExtent::Expanded
    } else {
        FoldExtent::Open
    }
}

/// Draw the `shown` entries on screen under `header`, above `bottom`,
/// two rows each, and return where each went.
fn render_entries(
    frame: &mut Frame,
    app: &App,
    (header, bottom, shown): (Rect, u16, usize),
    theme: &Theme,
) -> Vec<QueueRowArea> {
    if shown == 0 {
        return Vec::new();
    }
    let first = app.queue_first_visible(shown);
    let mut drawn = Vec::new();
    let mut y = header.y + 1;
    for index in first..(first + shown).min(app.queue().len()) {
        let height = u16::try_from(ITEM_ROWS)
            .unwrap_or(2)
            .min(bottom.saturating_sub(y));
        if height == 0 {
            break;
        }
        let row = Rect {
            y,
            height,
            ..header
        };
        drawn.extend(render_entry(frame, row, index, app, theme));
        y += height;
    }
    drawn
}

/// `▾  QUEUE  3 queued · 2 from agents` at the left; at the right
/// `+N more` while `hidden` entries are off screen, then the toggle.
fn heading(app: &App, hidden: usize, theme: &Theme) -> list_drawer::Header {
    let colors = &theme.colors;
    let open = !app.queue_collapsed();
    let mut detail = vec![Span::styled(
        format!("{} queued", app.queue().len()),
        list_primary(theme),
    )];
    for count in rows::counts(app.queue()) {
        detail.push(Span::styled(
            format!(" · {count}"),
            Style::default().fg(colors.muted),
        ));
    }
    let toggle_hovered = app.queue_hover() == Some(QueueSpot::Header);
    let more_hovered = app.queue_hover() == Some(QueueSpot::More);
    list_drawer::Header {
        label: LABEL,
        open,
        detail,
        more: (hidden > 0).then_some((list_drawer::Toggle::More(hidden), more_hovered)),
        buttons: vec![list_drawer::fold_button(open, toggle_hovered)],
        hosted: app.host_icons(),
        hovered: toggle_hovered || more_hovered,
    }
}

fn row_look(app: &App, index: usize, id: u64) -> RowLook {
    let drag = app.queue_drag();
    let hovered_part = match app.queue_hover() {
        Some(QueueSpot::Row { id: at, part }) if at == id => Some(part),
        _ => None,
    };
    RowLook {
        selected: app.queue_selected() == Some(index) || app.queue_editing_index() == Some(index),
        lit: hovered_part.is_some() || drag.is_some_and(|d| d.from == index),
        drop_target: drag.is_some_and(|d| d.to == index && d.from != index),
        hovered_part,
        icons: app.host_icons(),
    }
}

/// Draw entry `index` on `area`, its two rows, and return where its parts
/// went: the actions, on its first row, only when they are drawn, so a
/// press where they would be is a press on the entry. `None` when there
/// is no such entry.
fn render_entry(
    frame: &mut Frame,
    area: Rect,
    index: usize,
    app: &App,
    theme: &Theme,
) -> Option<QueueRowArea> {
    let item = app.queue().get(index)?;
    let look = row_look(app, index, item.id);
    let colors = &theme.colors;
    let (bg, text_fg) = row_colors(look, item.editable, theme);
    let base = bg.map_or_else(Style::default, |bg| Style::default().bg(bg));
    let first_row = Rect { height: 1, ..area };

    let has_actions = area.width >= ACTIONS_WIDTH + MIN_TEXT_WIDTH + 2;
    let show_actions = has_actions && (look.selected || look.lit);
    let (send_now, edit, remove) = action_rects(first_row, show_actions, item.editable);
    let drawn = QueueRowArea {
        id: item.id,
        row: area,
        send_now,
        edit,
        remove,
    };

    let dot = StatusDot::Waiting;
    let dot_color = if look.selected {
        colors.on_selection
    } else {
        dot.color(theme)
    };
    // Centred across the icon column, under the header's chevron.
    let icon = StatusIcon::new(dot.glyph(), dot_color).hosted(look.icons);
    let mut first = icon_lead(icon, base);
    if look.drop_target {
        first[0] = Span::styled(DROP_RAIL, base.fg(colors.success));
    }
    let lead_width = ROW_INSET + AURA_WIDTH + 1;
    // The headline is cut to the columns it has beside the actions,
    // drawn or not, so the pointer coming onto the row moves none of it:
    // at rest the actions' columns stay blank. A row too narrow for them
    // keeps only its inset.
    let tail = if has_actions {
        usize::from(ACTIONS_WIDTH + 1)
    } else {
        ROW_INSET
    };
    let text_width = usize::from(area.width).saturating_sub(lead_width + tail);
    let text = truncate(&rows::headline(item), text_width);
    let pad = text_width.saturating_sub(display_width(&text));
    first.extend([
        Span::styled(text, crate::components::as_content(theme, base.fg(text_fg))),
        Span::styled(" ".repeat(pad), base),
    ]);
    if show_actions {
        first.extend(action_spans(look, base, item.editable, theme));
    } else if has_actions {
        first.push(Span::styled(" ".repeat(usize::from(ACTIONS_WIDTH)), base));
    }
    first.push(Span::styled(" ", base));

    let detail = detail_line(item, look, base, area.width, theme);
    list_drawer::draw_item(frame, area, (Line::from(first), detail), bg, area.bottom());
    Some(drawn)
}

/// An entry's second row: what it is and who sent it, in the list's
/// second tier, under the headline. A drop paints its rail in the first
/// column, where the row's inset was.
fn detail_line(
    item: &crate::events::QueuedItemView,
    look: RowLook,
    base: Style,
    width: u16,
    theme: &Theme,
) -> Line<'static> {
    let fg = if look.selected {
        theme.colors.on_selection
    } else {
        theme.colors.list_secondary
    };
    let bg = base.bg;
    let mut line = detail_row(
        usize::from(width),
        "",
        &rows::detail(item),
        (bg, base.fg(fg)),
        theme,
    );
    if look.drop_target {
        if let Some(span) = line.spans.first_mut() {
            let rest: String = span.content.chars().skip(1).collect();
            *span = Span::styled(format!("{DROP_RAIL}{rest}"), base.fg(theme.colors.success));
        }
    }
    line
}

/// The row's background, if any, and its text color.
fn row_colors(look: RowLook, _editable: bool, theme: &Theme) -> (Option<Color>, Color) {
    let colors = &theme.colors;
    if look.selected {
        (Some(colors.selection), colors.on_selection)
    } else if look.lit {
        (Some(colors.surface_hover), colors.list_primary)
    } else {
        (None, colors.list_primary)
    }
}

/// The input box's title while it holds a queued message being edited.
#[must_use]
pub(super) fn editing_title(color: Color) -> Line<'static> {
    Line::from(Span::styled(
        " Editing queued message ",
        Style::default().fg(color),
    ))
}

#[cfg(test)]
mod tests;
