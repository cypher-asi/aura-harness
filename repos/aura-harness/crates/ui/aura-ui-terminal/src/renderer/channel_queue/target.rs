//! QUEUE's first row: `Merges into main`, the branch the queue lands
//! merges on, as an item of its own one-row list.
//!
//! ```text
//!     Merges into main
//!  ▾  TODAY
//!  ●  fix-parser-rus201                 RUS201
//! ```
//!
//! It is the shared [`ListItem`], so it has a list row's height, face,
//! inset and icon column, its name in the column the entries' titles and
//! the days' labels start in. Its list is a band of its own above the
//! rest of the tab ([`App::list_span`]), so at a front end's taller pitch
//! it is drawn as tall as a list row, never over the row under it.

use crate::components::{CellState, StatusIcon};
use crate::events::MergeQueueView;
use crate::renderer::chrome::Body;
use crate::view::{ListItem, ListRow, ListView};
use crate::{App, PaneTab, SidePanelTab, Theme};
use ratatui::{layout::Rect, Frame};

/// The row naming `target`, the branch merges land on.
pub(super) fn target_item(target: &str, theme: &Theme) -> ListItem {
    let icon = StatusIcon::new("", theme.colors.muted);
    ListItem::new(
        CellState::of(false, false),
        icon,
        format!("Merges into {target}"),
    )
}

/// Draw `queue`'s target row at the top of `inner`, the body of the panel
/// bordered by `area`, and return the rows left under it: all of `inner`
/// while the target is not known, or there is no room.
pub(super) fn draw_target(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
    queue: &MergeQueueView,
) -> Rect {
    let target = queue.target.trim();
    let span = app.list_span(1, 1);
    if target.is_empty() || inner.height <= span {
        return inner;
    }
    let rows = Rect {
        height: span,
        ..inner
    };
    let list = ListView {
        rows: vec![ListRow::Item(target_item(target, theme))],
        total: 1,
        ..ListView::default()
    };
    let tab = PaneTab::Side(SidePanelTab::ChannelQueue);
    Body::list(app, area, rows).draw_list(frame, app, (tab, list), theme);
    Rect {
        y: inner.y + span,
        height: inner.height - span,
        ..inner
    }
}
