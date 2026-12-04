//! Which of the drawer's entries fit on screen, measured in the units of
//! its pitch ([`DockPitch`]): rows in a terminal, a front end's pixels at
//! its taller list pitch, where an item's lines and the header's
//! single-line rows differ in height.

use super::{Entry, MAX_LOADED_ROWS};
use crate::events::TodoState;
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
    /// Open items left out, which the header's `+N more` counts
    pub(in crate::renderer::todo_drawer) hidden: usize,
    /// Whether they are a window the wheel and `Alt+PgUp`/`PgDn` scroll
    pub(in crate::renderer::todo_drawer) scrolls: bool,
    /// Units the drawer takes for them: all of `room` while they scroll,
    /// so scrolling never changes its height, however many the entries
    /// in view take
    pub(in crate::renderer::todo_drawer) units: usize,
}

/// What the drawer shows of `entries` in at most `room` units. With more
/// to-dos loaded ([`App::todo_loaded`]) it is a window of at most
/// [`MAX_LOADED_ROWS`] rows' height from where it was scrolled; else the
/// default view ([`fit`]) in [`MAX_TODO_ROWS`] rows' height. Either way
/// the items left out are counted for the header's `+N more`, not given a
/// row.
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
    let (shown, more) = fit(entries, room, start, measure);
    let scrolls = start.is_some() && more;
    let units = if scrolls {
        room
    } else {
        units_of(entries, &shown, measure)
    };
    // An opened history scrolls; else the open items left out are counted.
    let hidden = if scrolls {
        0
    } else {
        (0..entries.len())
            .filter(|at| matches!(entries[*at], Entry::Open(_)) && !shown.contains(at))
            .count()
    };
    Fitted {
        shown,
        hidden,
        scrolls,
        units,
    }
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
            scrolls: false,
            units: total,
        };
    }
    Fitted {
        shown: scrolled(entries, app.todo_history_scroll(), (room, measure)),
        hidden,
        scrolls: true,
        units: room,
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
/// Otherwise they start at the item in progress, so it stays in view,
/// and keep the history row; the item in progress shows even in less
/// room than it takes, cut short.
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
    let current = entries
        .iter()
        .position(|e| matches!(e, Entry::Open(t) if t.state == TodoState::InProgress))
        .unwrap_or(0);
    let (first, end) = window(entries, current, (room, measure));
    if first == end {
        return (vec![current], true);
    }
    let mut shown: Vec<usize> = (first..end).collect();
    let history = entries
        .iter()
        .position(|e| matches!(e, Entry::History { .. }));
    if let Some(history) = history.filter(|&at| at >= end) {
        // The last items give their room to the history row.
        let needs = entries[history].units(measure);
        while shown.len() > 1 && units_of(entries, &shown, measure) + needs > room {
            shown.pop();
        }
        if units_of(entries, &shown, measure) + needs <= room {
            shown.push(history);
        }
    }
    (shown, true)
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

/// Where the drawer starts its entries while the history is open: the
/// entry the wheel left first. `None` while the history is folded.
fn history_start(app: &App, entries: &[Entry<'_>]) -> Option<usize> {
    entries
        .iter()
        .any(|e| matches!(e, Entry::History { open: true, .. }))
        .then(|| app.todo_history_scroll())
}

/// The entries that fill `room` units from `current` on, then before it
/// once the list ends, as the range `first..end`; empty when `current`
/// alone takes more.
fn window(
    entries: &[Entry<'_>],
    current: usize,
    (room, measure): (usize, Measure),
) -> (usize, usize) {
    let units = |at: usize| entries[at].units(measure);
    let (mut first, mut end, mut used) = (current, current, 0);
    while end < entries.len() && used + units(end) <= room {
        used += units(end);
        end += 1;
    }
    while end > current && first > 0 && used + units(first - 1) <= room {
        first -= 1;
        used += units(first);
    }
    (first, end)
}
