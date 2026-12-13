//! The to-do drawer, between the Chat body and the input, in the same
//! column of borders: the Chat body's bottom border is the line above it,
//! its own bottom border the line above whatever comes next.
//!
//! ```text
//! ├────────────────────────────────────────────────┤
//! │ ▾  TO-DO  Working on 2 active · 1 done  ⤢   —  │
//! │ ◐  Write the lexer                             │
//! │    FEN6 · working 4m                           │
//! │ ●  Run the tests                               │
//! │    REV6 · idle                                 │
//! │ ▸  Finished to-dos  1                          │
//! ├────────────────────────────────────────────────┤
//! │ →   Add a follow-up                            │
//! ```
//!
//! The header, the items, and the input share one list column, and the
//! drawer has no blank row on top: it is as tall as its rows.
//!
//! The header is the drawer's foldable heading, TO-DO
//! ([`list_drawer::Header`]): it counts the items still open and those
//! done, then has the maximize button and the fold toggle, `—` to fold the
//! drawer to the header, `+` to open it. Folded, the drawer is that
//! header alone, read as it is open: no item's text follows the count.
//! Open, each item still open is its text, wrapped over as many rows as
//! it takes, then in the second tier the agent it was given to and how
//! that agent is doing, as a member is on the side panel ([`rows`]). Closed items only show under the
//! "Finished to-dos" row, once it is opened. Past [`MAX_TODO_ROWS`] rows,
//! or past the rows the screen leaves it, the entries on screen are
//! picked by what matters most (`rows::pick`): the item in progress so
//! it stays in view, the history row, the items waiting on the user,
//! then the rest, shown in list order. The wheel and `Alt+PgUp`/`PgDn`
//! over a drawer that leaves entries out scroll it: the first notch turns
//! the picked entries into a window from the first of them, in the same
//! rows, so the drawer keeps its height (`App::scroll_todo_drawer`). A
//! `+N more` in the header counts
//! every active entry left out, open merges included, so the rows on
//! screen and `N` always add up to the header's `N active`. A click on
//! it (or `Alt+M`) loads the next page of items still open
//! (`App::load_more_todos`): the drawer then lists them in order from the
//! first entry left out, a window of at most
//! [`rows::MAX_LOADED_ROWS`] rows the wheel and `Alt+PgUp`/`PgDn` scroll,
//! loading the next page as the last one loaded comes into view. The
//! header's slot then reads `less`, centred in the cell `+N more` took so
//! nothing beside it moves; a click on it (like `Alt+L`) goes back to the
//! first view, `+N more` and all. A maximized drawer, which loads them
//! itself, keeps `+N more`. An opened history starts them at its
//! own row instead, and the wheel scrolls them from there; `+N more`
//! still counts the active entries scrolled out of view. Only the
//! entries on screen are laid out.
//!
//! The drawer is measured in the units of the list pitch
//! ([`DockPitch`]): rows in a terminal; at a front end's taller pitch the
//! header and the history row are single-line rows and each line of an
//! item is at the two-line pitch, in the footprint [`MAX_TODO_ROWS`] rows
//! give it, and the drawer is recorded as a band of those rows. The
//! header and the history row fill under the pointer.
//!
//! The drawer records where it drew its header, its history row, each
//! item and the rows the wheel scrolls on the [`App`] for the mouse, and
//! the header and the history row as collapsibles for a front end that
//! animates them.

mod rows;
mod view;

use super::chrome::stacked_block;
use super::input::join_divider;
use super::list_drawer::{self, DockPitch, Toggle};
use crate::app::{AppState, DockList, DockView, TodoHit};
use crate::components::Button;
use crate::events::MergeStateView;
use crate::{App, FoldExtent, Icon, Theme};
use aura_ui_widgets::zui_look::{cell_lines, frame as zui_frame};
use ratatui::{layout::Rect, style::Style, text::Line, Frame};

/// What the drawer's heading reads, drawn TO-DO.
const LABEL: &str = "To-do";

/// The maximize button, `⤡` while maximized, lit under the pointer.
fn maximize_button(app: &App) -> Button {
    let icon = if app.todo_drawer_maximized() {
        Icon::Restore
    } else {
        Icon::Maximize
    };
    list_drawer::icon_button(icon, app.todo_maximize_hovered())
}

/// Rows the border adds: only the bottom one, since the Chat body's
/// bottom border sits on top.
const BORDER_ROWS: u16 = 1;

/// Columns an entry's text has in a drawer `width` columns wide: inside
/// its borders, a column clear of each.
fn text_columns(width: u16) -> usize {
    // Inside the borders. The list row keeps its own inset.
    usize::from(width.saturating_sub(2))
}

/// Rows the drawer wants, `width` columns wide: none when it has nothing
/// to show, the header alone when folded, else the header, the rows of
/// the items on screen and a `+N more` row when some are hidden.
#[must_use]
pub(super) fn height(app: &App, width: u16) -> u16 {
    if !app.todo_drawer_shown() {
        return 0;
    }
    if app.todo_drawer_folded() {
        return BORDER_ROWS + 1;
    }
    // As tall as the chat panel lets it be.
    if app.todo_drawer_maximized() {
        return u16::MAX;
    }
    // Mid-gesture the wheel's panel keeps its place, whatever the list did.
    if let Some(held) = app.todo_drawer_height_held() {
        return held;
    }
    let entries = rows::entries(app);
    let fitted = rows::fit_drawer(app, &entries, (usize::MAX, measure(app, width)));
    let pitch = DockPitch::of(app.list_pitch());
    pitch.rows_for(fitted.units).saturating_add(BORDER_ROWS)
}

/// How the drawer, `width` columns wide, measures its entries: their
/// text's columns and the pitch their lines are drawn at.
fn measure(app: &App, width: u16) -> rows::Measure {
    rows::Measure {
        columns: text_columns(width),
        pitch: DockPitch::of(app.list_pitch()),
    }
}

/// Render the drawer into `area`, which [`height`] sized, and record
/// where its header went.
pub(super) fn render(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if !app.todo_drawer_shown() || area.height < BORDER_ROWS + 1 || area.width < 6 {
        forget_rows(app);
        app.set_todo_drawer_header(None);
        app.set_todo_drawer_body(None);
        app.note_todo_drawer_height(0);
        return;
    }
    app.note_todo_drawer_height(area.height);
    let block = stacked_block(theme);
    let inner = block.inner(area);
    app.set_todo_drawer_body(Some(inner));
    zui_frame::clear(frame.buffer_mut(), area);
    block.draw(frame.buffer_mut(), area, theme);
    join_divider(frame, area, theme);

    let header = Rect { height: 1, ..inner };
    let measure = measure(app, area.width);
    let room = measure.pitch.room(inner.height);
    load_while_expanded(app, false);
    let hidden = rows::fit_drawer(app, &rows::entries(app), (room, measure)).hidden;
    let heading = heading(app, hidden, theme);
    let cells = heading.draw(frame, app, (header, extent(app)), theme);
    app.set_todo_drawer_header(Some(header));
    let more = cells.more.map(|cell| list_drawer::cell_at(header, cell));
    let maximize = cells
        .buttons
        .first()
        .map(|&cell| list_drawer::cell_at(header, cell));
    app.set_todo_maximize_cell(maximize);

    if app.todo_drawer_folded() || measure.pitch.lines_in(room) == 0 {
        forget_rows(app);
        app.note_todo_more(None);
        app.highlight_docked_selection(frame.buffer_mut(), inner, theme);
        dock(frame, app, (area, inner), Lines::default());
        return;
    }
    let lines = draw_rows(frame, app, (header, inner.bottom(), room), theme);
    app.note_todo_more(more);
    // Before the band copies the rows, so it holds the selection too.
    app.track_docked_selection(DockList::TodoDrawer, frame.buffer_mut());
    app.highlight_docked_selection(frame.buffer_mut(), inner, theme);
    dock(frame, app, (area, inner), lines);
}

/// The first of `entry`'s lines lit under the pointer, if it is lit: an
/// item or a merge under it (`hovered`) all of its lines, the history row
/// its own line, past its blank row.
fn lit_from(app: &App, entry: rows::Entry<'_>, hovered: bool) -> Option<usize> {
    match entry {
        rows::Entry::Open(_) | rows::Entry::Closed(_) | rows::Entry::Merge(_) => {
            hovered.then_some(0)
        }
        rows::Entry::History { gap, .. } => app.todo_history_hovered().then_some(usize::from(gap)),
    }
}

/// The lines drawn under the header: how many, and which of them, from
/// the first under it, is the "Finished to-dos" row.
#[derive(Debug, Default, Clone, Copy)]
struct Lines {
    count: u16,
    history: Option<u16>,
}

/// Record the drawer in `area`, its rows `inner`, as a band of the
/// header and the `lines` under it, the header and the history row its
/// headings. Its rows stop under the last line drawn where the drawer
/// has rows to spare (maximized, or held through a wheel gesture), so
/// the lines keep their pitch.
fn dock(frame: &mut Frame, app: &mut App, (area, inner): (Rect, Rect), lines: Lines) {
    let pitch = DockPitch::of(app.list_pitch());
    let heads_under = u16::from(lines.history.is_some());
    let units = usize::from(lines.count - heads_under) * pitch.line()
        + usize::from(heads_under) * pitch.single();
    let rows = Rect {
        height: inner.height.min(pitch.rows_open(units)),
        ..inner
    };
    let mut heads = vec![0];
    heads.extend(lines.history.map(|at| at + 1));
    app.dock_band(frame.buffer_mut(), (area, rows), (1 + lines.count, heads));
}

/// Nothing under the header was drawn: no history row, items or rows to
/// scroll for the mouse.
fn forget_rows(app: &mut App) {
    app.set_todo_history_row(None);
    app.set_todo_item_hits(Vec::new());
    app.note_todo_merge_running(false);
    let first = app.todo_history_scroll();
    app.set_todo_history_scroll(first, None);
    app.note_todo_window((first, 0, 0, None));
    app.set_dock_view(DockList::TodoDrawer, None);
}

/// Draw the rows under `header`, above `bottom`, in at most `room`
/// units, and record where the history row, each item and the rows the
/// wheel scrolls went. Only the entries on screen are laid out, however
/// many the list has. The item under the pointer fills all its rows, the
/// history row its own. Returns the lines drawn.
fn draw_rows(
    frame: &mut Frame,
    app: &mut App,
    (header, bottom, room): (Rect, u16, usize),
    theme: &Theme,
) -> Lines {
    let entries = rows::entries(app);
    // A column clear of each border.
    let text_room = usize::from(header.width);
    let measure = rows::Measure {
        columns: text_room,
        pitch: DockPitch::of(app.list_pitch()),
    };
    let rows::Fitted {
        shown,
        scrolls,
        first_hidden,
        cut,
        ..
    } = rows::fit_drawer(app, &entries, (room, measure));
    // An entry cut short is cut where its lines stop fitting at the pitch.
    let fits = u16::try_from(measure.pitch.lines_in(room)).unwrap_or(u16::MAX);
    let lines_bottom = bottom.min(header.y.saturating_add(1).saturating_add(fits));
    let hovered = app.todo_hovered_item();
    let mut drawn = Drawn::new(header);
    let mut groups = rows::Groups::new(&app.hud().todos);
    for &index in &shown {
        let entry = entries[index];
        let lit = lit_from(app, entry, hovered == Some(drawn.hits.len()));
        let mut lines = rows::entry_lines(app, entry, &mut groups, text_room, theme);
        lines.truncate(
            cut.filter(|(at, _)| *at == index)
                .map_or(usize::MAX, |(_, n)| n),
        );
        let area = drawn.entry(frame, lines, lines_bottom, lit.map(|from| (theme, from)));
        drawn.note((index, entry), area);
    }
    // Every row under the header, so the wheel over a blank last row still
    // scrolls the drawer.
    let scroll_rows = scrolls.then(|| Rect {
        y: header.y + 1,
        height: bottom.saturating_sub(header.y + 1),
        ..header
    });
    let (open, at_end) = open_shown(&entries, &shown);
    let view = view::dock_view(&entries, &drawn.placed, measure.columns, scroll_rows);
    note_window(app, (&shown, open, first_hidden), (scroll_rows, view));
    app.set_todo_item_hits(drawn.hits);
    app.note_todo_merge_running(drawn.running);
    app.set_todo_history_row(drawn.history);
    // A front end opens and closes what it holds as it does the drawer.
    if let Some(row) = drawn.history {
        let extent = FoldExtent::of(drawn.history_open);
        list_drawer::note_drawer_hit(app, rows::HISTORY, (row, row), extent);
    }
    load_while_expanded(app, at_end);
    Lines {
        count: drawn.y - (header.y + 1),
        history: drawn.history.map(|row| row.y - (header.y + 1)),
    }
}

/// How many of the entries `shown` of `entries` are open items, and
/// whether the last open item loaded is among them, so the next page is
/// due.
fn open_shown(entries: &[rows::Entry<'_>], shown: &[usize]) -> (usize, bool) {
    let is_open = |at: &usize| matches!(entries[*at], rows::Entry::Open(_));
    let open = shown.iter().filter(|at| is_open(at)).count();
    let at_end = shown.iter().rev().find(|at| is_open(at))
        == (0..entries.len()).rev().find(is_open).as_ref();
    (open, at_end)
}

/// Record the window `shown` drawn, the `open` items in it, the first
/// active entry it left out, and the rows the wheel scrolls with where
/// the entries went in them (`None` when they all fit).
fn note_window(
    app: &mut App,
    (shown, open, first_hidden): (&[usize], usize, Option<usize>),
    (scroll_rows, view): (Option<Rect>, Option<DockView>),
) {
    app.set_dock_view(DockList::TodoDrawer, view);
    let window_first = shown.first().copied().unwrap_or(0);
    // The wheel moves on from where the window was drawn, not from past
    // its end; a history that fits keeps its start for when it no longer
    // does.
    let first = if scroll_rows.is_some() {
        window_first
    } else {
        app.todo_history_scroll()
    };
    app.set_todo_history_scroll(first, scroll_rows);
    app.note_todo_window((window_first, open, shown.len(), first_hidden));
}

/// Maximized, the whole list is reached by scrolling: a first page loads
/// at once, and the next each time the last item loaded is on screen
/// (`more_shown`), drawn from the next frame on. Expanded by `+N more`,
/// whose slot then reads `less`, the next page loads the same way.
fn load_while_expanded(app: &mut App, more_shown: bool) {
    let maximized = app.todo_drawer_maximized();
    let first = app.todo_loaded().is_none();
    if !maximized && first {
        return;
    }
    let loaded = (first || more_shown) && app.load_more_todos();
    if loaded && !first {
        app.request_redraw();
    }
}

/// Where the drawer's rows went as they were drawn.
struct Drawn {
    header: Rect,
    /// The next row to draw on
    y: u16,
    history: Option<Rect>,
    /// Whether the history row drawn is open
    history_open: bool,
    hits: Vec<(Rect, TodoHit)>,
    /// Each entry drawn, by index, with the screen row it starts on
    placed: Vec<(u16, usize)>,
    /// Whether a merge under test is on screen, whose time moves
    running: bool,
}

impl Drawn {
    fn new(header: Rect) -> Self {
        Self {
            header,
            y: header.y + 1,
            history: None,
            history_open: false,
            hits: Vec::new(),
            placed: Vec::new(),
            running: false,
        }
    }

    /// Note where `entry` went: the history row, on its own line under any
    /// blank row above it, or an item.
    fn note(&mut self, (index, entry): (usize, rows::Entry<'_>), area: Option<Rect>) {
        if let Some(area) = area {
            self.placed.push((area.y, index));
        }
        match entry {
            rows::Entry::History { open, gap } => {
                let skip = u16::from(gap);
                self.history_open = open;
                self.history = area.filter(|area| area.height > skip).map(|area| Rect {
                    y: area.y + skip,
                    height: 1,
                    ..area
                });
            }
            rows::Entry::Open(todo) | rows::Entry::Closed(todo) => {
                if let Some(area) = area {
                    self.hits.push((area, TodoHit::item(todo)));
                }
            }
            rows::Entry::Merge(entry) => {
                if let Some(area) = area {
                    self.hits.push((area, TodoHit::Merge(entry.id.clone())));
                }
                self.running |= entry.state == MergeStateView::Running;
            }
        }
    }

    /// Draw an entry's `lines`, each after a space, those that fit above
    /// `bottom` (past it are the border and the input): an entry the
    /// screen cuts short keeps its first rows. Returns where it went,
    /// `None` when nothing of it fit. With `lit`'s theme the pointer is on
    /// it: every row of it from the one given takes the hover color, as
    /// on MEMBERS (the history row's own row, past its blank row).
    fn entry(
        &mut self,
        frame: &mut Frame,
        lines: Vec<Line<'static>>,
        bottom: u16,
        lit: Option<(&Theme, usize)>,
    ) -> Option<Rect> {
        let top = self.y;
        for (at, line) in lines.into_iter().enumerate() {
            if self.y >= bottom {
                break;
            }
            let ground = match lit.filter(|&(_, from)| at >= from) {
                Some((theme, _)) => Style::default().bg(theme.colors.surface_hover),
                None => Style::default(),
            };
            let row = Rect {
                y: self.y,
                ..self.header
            };
            cell_lines::paragraph_on(frame.buffer_mut(), row, line, ground);
            self.y += 1;
        }
        (self.y > top).then(|| Rect {
            y: top,
            height: self.y - top,
            ..self.header
        })
    }
}

/// How far the drawer is open: folded to its header, maximized, past its
/// first view once `+N more` loaded more (while `less` shows), or open.
fn extent(app: &App) -> FoldExtent {
    if app.todo_drawer_folded() {
        FoldExtent::Folded
    } else if app.todo_drawer_maximized() {
        FoldExtent::Maximized
    } else if app.todo_less_width_of().is_some() {
        FoldExtent::Expanded
    } else {
        FoldExtent::Open
    }
}

/// `▾  TO-DO  2 active · 5 done` at the left, folded or open; at the
/// right `+N more` while items are left out (`less`
/// in its cell once it loaded more), then the
/// maximize button (`⤢`, `⤡` while maximized) and the fold toggle
/// ([`list_drawer::Header`]).
fn heading(app: &App, hidden: usize, theme: &Theme) -> list_drawer::Header {
    let working = app.state() == AppState::Processing;
    let shimmer = (working && theme.animate_spinners).then(|| app.animation_frame());
    let folded = app.todo_drawer_folded();
    let toggle = match app.todo_less_width_of() {
        Some(width_of) => Some(Toggle::Less(width_of)),
        None => (hidden > 0).then_some(Toggle::More(hidden)),
    };
    let more = toggle
        .filter(|_| !folded)
        .map(|toggle| (toggle, app.todo_more_hovered()));
    list_drawer::Header {
        label: LABEL,
        open: !folded,
        detail: rows::count_spans(app, theme, working, shimmer),
        more,
        buttons: vec![
            maximize_button(app),
            list_drawer::fold_button(!folded, app.todo_drawer_hovered()),
        ],
        hosted: app.host_icons(),
        hovered: app.todo_header_hovered(),
    }
}

#[cfg(test)]
mod tests;
