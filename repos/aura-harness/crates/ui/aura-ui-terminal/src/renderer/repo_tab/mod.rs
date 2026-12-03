//! The side panel's REPO tab (see [`crate::app::repo_tab`]): a strip of
//! filters over the branch's sync, the uncommitted changes and the
//! timeline, newest first, or over the repo's branches, tags or
//! worktrees. A strip too wide for the panel shows the filters around the
//! one picked, with `‹` and `›` where it is cut.
//!
//! ```text
//!  All  Changes  Commits  Pushes │ Branches  Tags
//!  ↑  main  2 ahead of origin/main         a1b2c3d4
//!  ▾  Uncommitted changes                   2 files
//!    M  src/lib.rs                           staged
//!    ?  notes.txt
//!  ○  Add the REPO tab  a1b2c3d4 · main          now
//!  ↑  Pushed 2 commits to origin/main             5m
//!  ●  Fix the parser  e5f6a7b8                    2h
//! ```

mod rows;
mod strip;
#[cfg(test)]
mod tests;

use super::chrome::Body;
use super::side_list::{render_empty, Lit};
use crate::app::repo_tab::RepoFilter;
use crate::app::{HoverTarget, MenuTarget};
use crate::view::ListView;
use crate::{App, PaneTab, SidePanelTab, Theme};
use aura_core_types::time::now_ms;
use ratatui::{layout::Rect, Frame};
use rows::{row_item, Look};

/// What the tab says until the first view of the agent on screen comes.
const READING: &str = "Reading the repo…";

/// Draw the REPO tab into `inner`, the body below the tab bar of the
/// panel bordered by `area`.
pub(super) fn render_repo(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let problem = match app.repo_view() {
        None => Some(READING.to_string()),
        Some(view) => view.problem.clone(),
    };
    if let Some(problem) = problem {
        app.set_repo_strip(Vec::new(), (None, None));
        app.set_repo_rows_area(None, 0);
        render_empty(frame, inner, &problem, theme);
        return;
    }
    let strip = Rect {
        height: inner.height.min(1),
        ..inner
    };
    strip::render_strip(frame, area, strip, app, theme);

    let list = Rect {
        y: inner.y + strip.height,
        height: inner.height - strip.height,
        ..inner
    };
    render_list(frame, area, list, app, theme);
}

/// Draw the rows into `list`, the body below the strip of the panel
/// bordered by `area`, and record where they went.
fn render_list(frame: &mut Frame, area: Rect, list: Rect, app: &mut App, theme: &Theme) {
    let body = Body::list(app, area, list);
    let visible = body.visible();
    let scroll = app.sync_repo_scroll(visible);
    let hovered = match app.hover() {
        Some(HoverTarget::RepoRow(index)) => Some(index),
        _ => None,
    };
    let menu_open = matches!(
        app.context_menu().map(|menu| &menu.target),
        Some(MenuTarget::Repo(_))
    );
    let lit = Lit::new(hovered, (app.repo_selected(), menu_open));
    let look = Look {
        now: now_ms(),
        folded: app.repo_changes_folded(),
        nested: app.repo_filter() == RepoFilter::All,
        icons: app.host_icons(),
    };
    let Some(view) = app.repo_view() else {
        return;
    };
    let rows = app.repo_rows();
    let shown: Vec<_> = rows
        .iter()
        .enumerate()
        .skip(scroll)
        .take(visible)
        .map(|(i, &row)| row_item(view, row, lit.state(i, false), look, theme))
        .collect();
    let list = ListView {
        rows: shown,
        first: scroll,
        total: rows.len(),
        ..ListView::default()
    };
    app.set_repo_rows_area(Some(body.rows()), scroll);
    let tab = PaneTab::Side(SidePanelTab::Repo);
    body.draw_list(frame, app, (tab, list), theme);
}
