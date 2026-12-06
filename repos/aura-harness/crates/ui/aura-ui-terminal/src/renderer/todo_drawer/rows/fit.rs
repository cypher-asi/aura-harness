//! Which of the drawer's entries fit on screen, measured in the units of
//! its pitch ([`DockPitch`]): rows in a terminal, a front end's pixels at
//! its taller list pitch, where an item's lines and the header's
//! single-line rows differ in height.
//!
//! Invariant: in the default view, the active entries shown plus
//! [`Fitted::hidden`] are the header's `N active`, whatever the room and
//! whether the history is open; nothing active is left out uncounted.

use super::pick::pick;
use super::{Entry, MAX_LOADED_ROWS};
use crate::renderer::list_drawer::DockPitch;
use crate::App;

/// How the drawer measures its entries: the columns their text wraps in
/// and the pitch their lines are drawn at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::renderer::todo_drawer) struct Measure {
    /// Columns for an entry's text
    pub(in crate::renderer::todo_drawer) columns: usize,
    /// The pitch its lines are drawn at
    pub(in crate::renderer::todo_drawer) pitch: DockPitch,
}

impl Measure {
    /// Entries `columns` wide on the grid, every line one unit.
    #[cfg(test)]
    pub(in crate::renderer::todo_drawer) const fn rows(columns: usize) -> Self {
        Self {
            columns,
            pitch: DockPitch::GRID,
        }
    }
}

impl Entry<'_> {
    /// Units the entry takes: a line of the pitch for each of an item's
    /// rows, and for the history row a single-line row, after a line for
    /// its blank row when it has one.
    pub(in crate::renderer::todo_drawer) fn units(self, measure: Measure) -> usize {
        let pitch = measure.pitch;
        match self {
            Self::History { gap, .. } => pitch.single() + usize::from(gap) * pitch.line(),
            _ => self.rows(measure.columns) * pitch.line(),
        }
    }
}

/// Which entries the drawer shows in at most `room` units, and how.
pub(in crate::renderer::todo_drawer) struct Fitted {
    /// The entries on screen, by index
    pub(in crate::renderer::todo_drawer) shown: Vec<usize>,
    /// Active entries left out (items still open and merges that wait or
    /// run), which the header's `+N more` counts: with those shown, the
    /// header's `N active`
    pub(in crate::renderer::todo_drawer) hidden: usize,
    /// The first active entry left out, by index, where `+N more` starts
    /// the drawer it expands; `None` once more were loaded
    pub(in crate::renderer::todo_drawer) first_hidden: Option<usize>,
    /// Whether they are a window the wheel and `Alt+PgUp`/`PgDn` scroll
    pub(in crate::renderer::todo_drawer) scrolls: bool,
    /// Units the drawer takes for them: all of `room` while they scroll,
    /// so scrolling never changes its height, however many the entries
    /// in view take; only what they take in a picked view that leaves
    /// room nothing can fill, so it pads nothing
    pub(in crate::renderer::todo_drawer) units: usize,
    /// The entry shown cut short to fill the room the others leave, and
    /// how many of its lines show; the wheel brings the rest into view
    pub(in crate::renderer::todo_drawer) cut: Option<(usize, usize)>,
}

/// What the drawer shows of `entries` in at most `room` units. With more
/// to-dos loaded ([`App::todo_loaded`]) it is a window of at most
/// [`MAX_LOADED_ROWS`] rows' height from where it was scrolled, and the
/// items not loaded yet are counted for the header. Else it is the
/// default view ([`fit`]) in [`MAX_TODO_ROWS`] rows' height, a window
/// from where the wheel left it once the history is open or the wheel
/// scrolled it, and every active entry it leaves out is counted, so no
/// row goes missing without the header saying so. Whatever it leaves
/// out, it scrolls.
///
/// [`MAX_TODO_ROWS`]: crate::renderer::hud::MAX_TODO_ROWS
pub(in crate::renderer::todo_drawer) fn fit_drawer(
    app: &App,
    entries: &[Entry<'_>],
    (room, measure): (usize, Measure),
) -> Fitted {
    if let Some(loaded) = app.todo_loaded() {
        return fit_loaded(app, entries, (room, measure), loaded);
    }
    let start = history_start(app, entries);
    let room = room.min(measure.pitch.cap(crate::renderer::hud::MAX_TODO_ROWS));
    let (mut shown, more) = fit(entries, room, start, measure);
    // Whatever is left out, the wheel brings into view, the room left
    // under the entries filled with the next one cut short; a window
    // keeps all of its room meanwhile, so scrolling never changes its
    // height. A picked view with nothing to fill it pads nothing.
    let scrolls = more;
    let cut = scrolls
        .then(|| fill_room(entries, &mut shown, (room, measure)))
        .flatten();
    let units = if scrolls && (start.is_some() || cut.is_some()) {
        room
    } else {
        units_of(entries, &shown, measure).min(room)
    };
    let left_out = left_out(entries, &shown);
    Fitted {
        hidden: left_out.len(),
        first_hidden: left_out.first().copied(),
        shown,
        scrolls,
        units,
        cut,
    }
}

/// Fill the room `shown` leaves in `room` units with the entry that comes
/// after the last item or merge shown, cut to the lines that fit: under
/// it, or above the history row when that is shown last. Returns that
/// entry and its lines; `None` when no line is left, or no item or merge
/// comes next.
pub(in crate::renderer::todo_drawer) fn fill_room(
    entries: &[Entry<'_>],
    shown: &mut Vec<usize>,
    (room, measure): (usize, Measure),
) -> Option<(usize, usize)> {
    let left = room.checked_sub(units_of(entries, shown, measure))?;
    let lines = left / measure.pitch.line().max(1);
    let is_history = |at: usize| matches!(entries.get(at), Some(Entry::History { .. }));
    let last = shown.iter().copied().filter(|&at| !is_history(at)).max()?;
    let next = (last + 1..entries.len()).find(|at| !shown.contains(at))?;
    if lines == 0 || is_history(next) {
        return None;
    }
    let lines = lines.min(entries[next].rows(measure.columns));
    shown.insert(shown.partition_point(|&at| at < next), next);
    Some((next, lines))
}

/// The active entries of `entries` not in `shown`, in list order.
pub(in crate::renderer::todo_drawer) fn left_out(
    entries: &[Entry<'_>],
    shown: &[usize],
) -> Vec<usize> {
    (0..entries.len())
        .filter(|at| entries[*at].is_active() && !shown.contains(at))
        .collect()
}

/// [`fit_drawer`] once `loaded` open items were loaded: all of them in
/// `room` (at most [`MAX_LOADED_ROWS`] rows' height unless maximized),
/// else a window from where the wheel left it.
fn fit_loaded(
    app: &App,
    entries: &[Entry<'_>],
    (room, measure): (usize, Measure),
    loaded: usize,
) -> Fitted {
    let open = app
        .hud()
        .todos
        .iter()
        .filter(|t| !t.state.is_closed())
        .count();
    let hidden = open.saturating_sub(loaded);
    // Maximized, the drawer takes the rows the chat panel leaves it.
    let room = if app.todo_drawer_maximized() {
        room
    } else {
        room.min(measure.pitch.cap(MAX_LOADED_ROWS))
    };
    let all: Vec<usize> = (0..entries.len()).collect();
    let total = units_of(entries, &all, measure);
    if total <= room {
        return Fitted {
            shown: all,
            hidden,
            first_hidden: None,
            scrolls: false,
            units: total,
            cut: None,
        };
    }
    let mut shown = scrolled(entries, app.todo_history_scroll(), (room, measure));
    let cut = fill_room(entries, &mut shown, (room, measure));
    Fitted {
        shown,
        hidden,
        first_hidden: None,
        scrolls: true,
        units: room,
        cut,
    }
}

/// Units the entries `shown` of `entries` take.
pub(in crate::renderer::todo_drawer) fn units_of(
    entries: &[Entry<'_>],
    shown: &[usize],
    measure: Measure,
) -> usize {
    shown.iter().map(|&at| entries[at].units(measure)).sum()
}

/// Which of `entries` fit in `room` units, and whether some are left out
/// (the header counts them). With the history open the entries start at
/// `start`, where the wheel left them, moved up so the last page is full.
/// Otherwise they are picked by what matters most ([`pick`]): the item in
/// progress, which shows even in less room than it takes, cut short, the
/// history row, the items waiting on the user, then the rest.
pub(in crate::renderer::todo_drawer) fn fit(
    entries: &[Entry<'_>],
    room: usize,
    start: Option<usize>,
    measure: Measure,
) -> (Vec<usize>, bool) {
    let all: Vec<usize> = (0..entries.len()).collect();
    if units_of(entries, &all, measure) <= room {
        return (all, false);
    }
    if let Some(start) = start {
        return (scrolled(entries, start, (room, measure)), true);
    }
    (pick(entries, (room, measure)), true)
}

/// The entries that fill `room` units from `start` on, `start` moved up
/// so the window reaches the last entry when it can; at least one entry.
fn scrolled(entries: &[Entry<'_>], start: usize, (room, measure): (usize, Measure)) -> Vec<usize> {
    let units = |at: usize| entries[at].units(measure);
    let (mut last_page, mut used) = (entries.len(), 0);
    while last_page > 0 && used + units(last_page - 1) <= room {
        last_page -= 1;
        used += units(last_page);
    }
    let start = start.min(last_page).min(entries.len().saturating_sub(1));
    let (mut end, mut used) = (start, 0);
    while end < entries.len() && used + units(end) <= room {
        used += units(end);
        end += 1;
    }
    if end == start {
        return vec![start];
    }
    (start..end).collect()
}

/// Where the drawer starts its entries once they are a window: while the
/// history is open, or once the wheel or the keys scrolled the picked
/// view ([`App::todo_scrolled`]), the entry they left first. `None` for
/// the picked view.
fn history_start(app: &App, entries: &[Entry<'_>]) -> Option<usize> {
    let history_open = entries
        .iter()
        .any(|e| matches!(e, Entry::History { open: true, .. }));
    (history_open || app.todo_scrolled()).then(|| app.todo_history_scroll())
}
