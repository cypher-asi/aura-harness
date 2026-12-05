//! INFO's link to the channel project's repo on GitHub: PROJECT's last
//! line, the repo's `owner/name` as a link (`list_primary`, underlined
//! under the pointer, as HOST's links are), and at the row's right end a
//! small arrow button (`Icon::Launch`, `↗` in a terminal) in the column
//! of the headings' copy buttons, lit under the pointer. A click on
//! either opens `https://github.com/owner/name` in the browser.
//!
//! ```text
//!  ▾  PROJECT                           ⧉
//!     zodeproj  /src/zodeproj
//!     cypher-asi/aura-harness           ↗
//! ```
//!
//! There is no row when the project has no repo on GitHub, or one that
//! would not make a clean link ([`crate::events::ChannelProjectView::github_page`]): no
//! broken link is ever drawn. A row too narrow to keep [`MIN_LINK`]
//! columns of the name drops the arrow and keeps the link.

use super::channel_info::detail_line;
use crate::app::{HoverTarget, InfoRepoSpot};
use crate::components::{Button, ButtonContent, Info, ROW_INSET};
use crate::design::ButtonSize;
use crate::events::ChannelSummary;
use crate::{App, Icon, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
};
use std::ops::Range;

/// The fewest columns of the repo's name kept beside the arrow; a row
/// narrower than that drops the arrow.
const MIN_LINK: usize = 8;

/// Columns between the end of the link's room and the arrow.
const ARROW_GAP: usize = 1;

/// The repo row as drawn: its line, and the columns of its link and its
/// arrow within the row, with the page both open.
pub(super) struct RepoRow {
    pub line: Line<'static>,
    pub link: Range<usize>,
    pub arrow: Option<Range<usize>>,
    pub url: String,
}

/// The arrow button, lit under the pointer: the size of the headings'
/// copy buttons, so its glyph sits in their column.
fn arrow(app: &App) -> Button {
    Button::new(ButtonContent::Icon(Icon::Launch), ButtonSize::Small)
        .with_hover(app.hover() == Some(HoverTarget::ChannelInfoRepoArrow))
}

/// The repo row of `channel`'s project in a row `width` columns wide,
/// when it has a repo on GitHub.
pub(super) fn repo_row(
    app: &App,
    channel: &ChannelSummary,
    width: usize,
    theme: &Theme,
) -> Option<RepoRow> {
    let project = channel.project.as_ref()?;
    let url = project.github_page()?;
    let slug = project.github.as_deref()?.trim();
    let button = arrow(app);
    let lead = super::channel_info::DETAIL_LEAD.len();
    let arrow_start = width
        .checked_sub(ROW_INSET + button.width())
        .filter(|start| start.saturating_sub(lead + ARROW_GAP) >= MIN_LINK + 2);
    let room = arrow_start.map_or(width.saturating_sub(lead), |start| start - lead - ARROW_GAP);
    let hovered = app.hover() == Some(HoverTarget::ChannelInfoRepoLink);
    let mut info = Info::new(room, theme).side_panel();
    info.link(slug, hovered);
    let line = info.into_lines().into_iter().next()?;
    let mut line = detail_line(line);
    let end = line.width();
    let start = end - line.spans.last().map_or(0, Span::width);
    let arrow = arrow_start.map(|at| {
        line.spans
            .push(Span::raw(" ".repeat(at.saturating_sub(end))));
        line.spans
            .push(button.span(theme, app.host_icons(), Style::default()));
        at..at + button.width()
    });
    Some(RepoRow {
        line,
        link: start..end,
        arrow,
        url,
    })
}

/// Where the repo row, row `index` of the list drawn in `rows` from row
/// `first`, put its link and arrow on screen; none once it is scrolled
/// off.
pub(super) fn repo_spot(
    (index, repo): (usize, &RepoRow),
    rows: Rect,
    first: usize,
) -> Option<InfoRepoSpot> {
    let offset = u16::try_from(index.checked_sub(first)?).ok()?;
    if offset >= rows.height {
        return None;
    }
    let y = rows.y + offset;
    let cells = |columns: &Range<usize>| {
        let x = u16::try_from(columns.start).ok()?;
        let width = u16::try_from(columns.len()).ok()?;
        Some(Rect::new(rows.x.saturating_add(x), y, width, 1))
    };
    Some(InfoRepoSpot {
        link: cells(&repo.link)?,
        arrow: repo.arrow.as_ref().and_then(cells),
        url: repo.url.clone(),
    })
}
