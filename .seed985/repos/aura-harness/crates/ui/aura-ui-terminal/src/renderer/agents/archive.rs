//! The agents panel's ARCHIVE tab: the search row, with no `+`, then
//! the archived agents whose name holds what is typed in it, under the
//! day they were archived on, a foldable one-row heading as a channel's archived
//! members have (see `day_heading`), the agents under one hanging from
//! its name as the projects list hangs spawns.
//!
//! ```text
//!  ⌕  Search archive
//!  ▾  YESTERDAY
//!  ▾  Agent                    2d
//!     └── reviewer #1          2d
//!     Agent 2                  3d
//!  ▸  EARLIER
//! ```

use super::projects::spawn_guides;
use super::{fold_icon, search_row, split_search};
use crate::app::list_search::SearchList;
use crate::app::{AgentsTab, ArchiveRow, HoverTarget, MenuTarget, PaneTab};
use crate::components::{format_ago, CellState, StatusIcon};
use crate::renderer::chrome::Body;
use crate::renderer::day_heading::day_heading;
use crate::view::{ListItem, ListRow, ListView, RowEnd};
use crate::{App, Theme};
use aura_core_types::time::now_ms;
use ratatui::{layout::Rect, Frame};

/// Draw the ARCHIVE tab into `body`, the inside of the panel bordered by
/// `area`.
pub(super) fn render_archive(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let split = split_search(app, (area, body), 1, false);
    let rows = split.rows;
    let visible = usize::from(rows.height);
    let (search, _) = search_row(app, SearchList::Archive, split.search, None);
    app.set_archived_rows_area(rows);
    app.sync_archived_scroll(visible);
    let list = ListView {
        search: Some(search),
        ..archive_list(app, (app.archived_scroll(), visible), theme)
    };
    let tab = PaneTab::Agents(AgentsTab::Archive);
    Body::new(area, rows)
        .with_search(split.search)
        .draw_list(frame, app, (tab, list), theme);
}

/// The archive from `first`, `visible` rows of it: a heading for each day
/// agents were archived on, which folds the day, then each archived
/// agent while its day is open, with the agents
/// under it on tree lines below while it is open, each showing how long
/// ago it was last active on the right. An agent with agents under it
/// shows ▸ in the icon column while folded over them, as it starts, and
/// ▾ once opened. The agent on screen is lit, or the folded agent over
/// it.
fn archive_list(app: &App, (first, visible): (usize, usize), theme: &Theme) -> ListView {
    if app.archived().is_empty() {
        return ListView {
            total: 1,
            empty: Some("No archived agents.".to_owned()),
            ..ListView::default()
        };
    }
    let archive = Archive {
        app,
        theme,
        shown_active: app.shown_active_archived(),
        now_ms: now_ms(),
        menu_target: app.context_menu().map(|menu| &menu.target),
    };
    let rows = app.archive_rows();
    let total = rows.len();
    let shown = rows
        .into_iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .filter_map(|(at, row)| match row {
            ArchiveRow::Day(day) => Some(archive.day_row(at, day)),
            ArchiveRow::Agent { index } => archive.agent_item(index).map(ListRow::Item),
        })
        .collect();
    ListView {
        rows: shown,
        first,
        total,
        ..ListView::default()
    }
}

/// What every row of the ARCHIVE tab is drawn with, worked out once a
/// frame.
struct Archive<'s> {
    app: &'s App,
    theme: &'s Theme,
    shown_active: Option<usize>,
    now_ms: u64,
    menu_target: Option<&'s MenuTarget>,
}

impl Archive<'_> {
    /// The heading of day `day` at row `at` of the list: one row, its
    /// chevron turned while the day is folded, lit under the pointer.
    fn day_row(&self, at: usize, day: Option<chrono::NaiveDate>) -> ListRow {
        let app = self.app;
        let hovered = app.hover() == Some(HoverTarget::ArchiveDay(at));
        ListRow::Heading(day_heading(day, app.archive_day_open(day), hovered))
    }
    /// The item of archived agent `index`, `None` when there is none.
    fn agent_item(&self, index: usize) -> Option<ListItem> {
        let (app, theme) = (self.app, self.theme);
        let agent = app.archived().get(index)?;
        let selected = self.shown_active == Some(index);
        let hovered = matches!(app.hover(), Some(HoverTarget::ArchivedRow(i)) if i == index)
            || matches!(self.menu_target, Some(MenuTarget::Archived(id)) if *id == agent.id);
        // The fold chevron over agents under it, folded as it starts.
        let icon = if app.archived_has_spawns(index) {
            fold_icon(app, !app.archived_folded(index), theme)
        } else {
            StatusIcon::new("", theme.colors.muted)
        };
        let state = CellState::of(selected, hovered);
        Some(ListItem {
            depth: agent.depth,
            guides: Some(spawn_guides(app.archived(), index)),
            end: agent
                .last_active_ms
                .map(|ms| RowEnd::Text(format_ago(ms, self.now_ms))),
            ..ListItem::new(state, icon, agent.name.clone())
        })
    }
}
