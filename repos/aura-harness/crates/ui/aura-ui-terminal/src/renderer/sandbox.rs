//! The panel below the Record panel: a FILES | REPO | TRACE | TASKS header
//! bar over the file tree of the active agent's workspace, its repo's
//! timeline, the trace feed, or its tasks grouped under their plans, or
//! the Processes list. While a channel is open the bar lists only the
//! channel's MEMBERS, INFO and QUEUE (see `channel_side` and
//! `channel_queue`), then TASKS with the whole project's plans and tasks,
//! and the panel fills the right column. Outside a channel the bar ends
//! in PROCESSES' `∿` tab and HOST's 🖥 tab, a `*` button that lists the
//! whole project's processes, steps, plans and tasks instead of the
//! active agent's, then a ⤢ button that maximizes the panel over the
//! Record panel, or restores it. PROCESSES is an icon so the labelled
//! tabs fit in full.

use super::chrome::{render_body_block, Body};
use super::header::{self, PanelHeader};
use super::side_list::render_empty;
use super::tabs::{IconTab, Tabs};
use crate::app::sandbox::{SandboxEntryKind, SandboxRow};
use crate::app::{DetailView, HoverTarget, Pane, PaneTab, SidePanelTab, SideScope};
use crate::components::{fold_chevron, CellState, StatusIcon};
use crate::design;
use crate::view::{ListItem, ListRow, ListView};
use crate::{App, Theme};
use ratatui::{layout::Rect, Frame};

/// Render the panel: its header bar, then the open tab.
pub(super) fn render_sandbox_panel(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let panel = area;
    let (bar, area) = header::split(area, app.host_chrome());
    let header = side_header(app, bar);
    header::show(frame, app, (Pane::Side, panel, bar), &header, theme);

    if let Some(body) = render_body_block(frame, area, header.hosted, theme) {
        render_tab(frame, area, body, app, theme);
    }
}

/// The panel's header in `bar`: the labelled tabs, then the icon tabs and
/// buttons at its end. Where they fell is recorded for the pointer.
fn side_header(app: &mut App, bar: Rect) -> PanelHeader<'static, SidePanelTab> {
    let hosted = app.host_chrome();
    // An open channel's panel fills the column until it closes, and its
    // TASKS lists the whole project's, so the expand and scope buttons
    // are left out.
    let channel_open = app.channel_open();
    let layout = |width| SidePanelTab::layout(width, channel_open);
    let icon_tab = SidePanelTab::icon_tab(channel_open);
    let icon = icon_tab.and_then(SidePanelTab::icon_glyph);
    let leads = lead_glyphs(app, channel_open);
    let lead_icons: Vec<&str> = leads.iter().map(|&(_, glyph)| glyph).collect();
    let buttons = (icon, !channel_open, !channel_open);
    let end = header::bar_end(bar, &lead_icons, buttons, layout);
    if !hosted {
        set_bar_areas(app, bar, &end);
    }
    let hovered = match app.hover() {
        Some(HoverTarget::SideTab(tab)) => Some(tab),
        _ => None,
    };
    PanelHeader {
        tabs: Tabs {
            icon_tab: icon_tab.zip(icon).map(|(tab, icon)| IconTab {
                tab,
                icon,
                cell: end.icon,
            }),
            lead_icons: lead_icon_tabs(&leads, &end),
            ..Tabs::new(layout(end.tabs), Some(app.side_tab()), hovered)
        },
        title: None,
        info: None,
        close: None,
        expand: (!channel_open).then(|| header::ExpandButton {
            expanded: app.side_expanded(),
            hovered: app.hover() == Some(HoverTarget::ExpandSide),
            cell: end.expand,
        }),
        scope: (!channel_open).then(|| header::ScopeButton {
            on: app.side_scope() == SideScope::Project,
            hovered: app.hover() == Some(HoverTarget::SideScope),
            cell: end.scope,
        }),
        hosted,
    }
}

/// The tabs drawn as icons left of HOST's, with the glyph each writes
/// through [`App::icon`]: PROCESSES' pulse outside a channel.
fn lead_glyphs(app: &App, channel_open: bool) -> Vec<(SidePanelTab, &'static str)> {
    SidePanelTab::lead_icon_tabs(channel_open)
        .iter()
        .filter_map(|&tab| tab.icon().map(|icon| (tab, app.icon(icon))))
        .collect()
}

/// The lead icon tabs in the cells `end` placed them in; `None` for one a
/// bar too narrow for icons left out.
fn lead_icon_tabs(
    leads: &[(SidePanelTab, &'static str)],
    end: &header::BarEnd,
) -> Vec<IconTab<SidePanelTab>> {
    leads
        .iter()
        .enumerate()
        .map(|(i, &(tab, icon))| IconTab {
            tab,
            icon,
            cell: end.leads.get(i).copied(),
        })
        .collect()
}

/// Record where `bar`'s tabs and the buttons at its `end` fell, for the
/// pointer.
fn set_bar_areas(app: &mut App, bar: Rect, end: &header::BarEnd) {
    app.set_side_tabs_area(Rect {
        width: end.tabs,
        ..bar
    });
    app.set_side_icon_tab_area(end.icon);
    let mut leads = [None; SidePanelTab::LEAD_ICONS.len()];
    for (slot, &cell) in leads.iter_mut().zip(&end.leads) {
        *slot = Some(cell);
    }
    app.set_side_lead_icon_areas(leads);
    app.set_side_scope_area(end.scope);
    app.set_side_expand_area(end.expand);
}

/// Draw the open tab into `body`, the body below the tab bar of the panel
/// bordered by `area`.
fn render_tab(frame: &mut Frame, area: Rect, body: Rect, app: &mut App, theme: &Theme) {
    match app.side_tab() {
        SidePanelTab::Files => render_tree(frame, area, body, app, theme),
        SidePanelTab::Repo => super::repo_tab::render_repo(frame, area, body, app, theme),
        SidePanelTab::Processes => {
            super::processes::render_processes(frame, area, body, app, theme);
        }
        SidePanelTab::Host => super::host_tab::render_host(frame, area, body, app, theme),
        SidePanelTab::Trace => {
            super::trace_feed::render_trace_feed(frame, area, body, app, theme);
        }
        SidePanelTab::Tasks => super::tasks::render_tasks(frame, area, body, app, theme),
        SidePanelTab::ChannelMembers => {
            super::channel_side::render_channel_members(frame, area, body, app, theme);
        }
        SidePanelTab::ChannelInfo => {
            super::channel_info::render_channel_info(frame, area, body, app, theme);
        }
        SidePanelTab::ChannelQueue => {
            super::channel_queue::render_channel_queue(frame, area, body, app, theme);
        }
        SidePanelTab::ChannelHistory => {
            super::channel_history::render_channel_history(frame, area, body, app, theme);
        }
    }
}

/// Draw the sandbox tree into `inner`, the body below the tab bar of the
/// panel bordered by `area`. The file shown over the chat is lit.
fn render_tree(frame: &mut Frame, area: Rect, inner: Rect, app: &mut App, theme: &Theme) {
    if app.sandbox().rows().is_empty() {
        render_empty(frame, inner, &empty_message(app), theme);
        return;
    }

    let body = Body::list(app, area, inner);
    let visible = body.visible();
    let scroll = app.sync_sandbox_scroll(visible);
    let hovered = match app.hover() {
        Some(HoverTarget::SandboxRow(index)) => Some(index),
        _ => None,
    };
    let shown = match app.detail_view() {
        Some(DetailView::File(view)) => Some(view.path.as_path()),
        _ => None,
    };
    let icons = app.host_icons();
    let tree = app.sandbox();
    let rows = tree
        .rows()
        .iter()
        .enumerate()
        .skip(scroll)
        .take(visible)
        .map(|(i, row)| {
            let state = CellState::of(shown == Some(row.path.as_path()), hovered == Some(i));
            ListRow::Item(sandbox_item(row, (state, icons), theme))
        })
        .collect();
    let list = ListView {
        rows,
        first: scroll,
        total: tree.rows().len(),
        ..ListView::default()
    };
    app.set_sandbox_rows_area(body.rows(), scroll);
    let tab = PaneTab::Side(SidePanelTab::Files);
    body.draw_list(frame, app, (tab, list), theme);
}

/// What a tree with no rows says; a cloud machine's tree says why it has
/// none yet.
fn empty_message(app: &App) -> String {
    let tree = app.sandbox();
    if tree.is_remote() {
        if app.machine_asleep() {
            return "The machine is asleep; its files show when it wakes.".to_string();
        }
        return match tree.unlisted() {
            Some(None) => "Reading the machine's files…".to_string(),
            Some(Some(reason)) => format!("Could not read the machine's files: {reason}"),
            None => "The workspace is empty.".to_string(),
        };
    }
    if tree.root().is_some() {
        "The workspace is empty.".to_string()
    } else {
        "No workspace yet.".to_string()
    }
}

/// A tree item: the shared fold chevron of a directory ([`fold_chevron`],
/// the front end's own icon when it draws `icons`; none for files), then
/// the name, a symlink's with `@`.
fn sandbox_item(row: &SandboxRow, (state, icons): (CellState, bool), theme: &Theme) -> ListItem {
    let blank = || StatusIcon::new(" ", design::icon_color(theme));
    let (icon, name) = match row.kind {
        SandboxEntryKind::Dir => (fold_chevron(row.expanded, icons, theme), row.name.clone()),
        SandboxEntryKind::File | SandboxEntryKind::More(_) => (blank(), row.name.clone()),
        SandboxEntryKind::Symlink => (blank(), format!("{}@", row.name)),
    };
    ListItem {
        depth: row.depth,
        ..ListItem::new(state, icon, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Icon;
    use ratatui::style::Color;
    use ratatui::text::Line;
    use std::path::PathBuf;

    fn sandbox_line(
        row: &SandboxRow,
        state: CellState,
        width: usize,
        theme: &Theme,
    ) -> Line<'static> {
        sandbox_item(row, (state, false), theme).line(width, theme)
    }

    fn row(name: &str, kind: SandboxEntryKind) -> SandboxRow {
        SandboxRow {
            path: PathBuf::from(name),
            name: name.to_string(),
            depth: 0,
            kind,
            expanded: false,
        }
    }

    fn text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    fn name_fg(row: &SandboxRow, state: CellState, theme: &Theme) -> Option<Color> {
        let line = sandbox_line(row, state, 40, theme);
        line.spans
            .iter()
            .find(|span| span.content.as_ref() == row.name)
            .and_then(|span| span.style.fg)
    }

    #[test]
    fn every_entry_name_is_content_gray() {
        let theme = Theme::cyber();
        let normal = CellState::Normal;
        let fg = Some(theme.colors.list_primary);
        for (name, kind) in [
            ("src", SandboxEntryKind::Dir),
            ("main.rs", SandboxEntryKind::File),
            (".git", SandboxEntryKind::Dir),
            (".env", SandboxEntryKind::File),
        ] {
            assert_eq!(name_fg(&row(name, kind), normal, &theme), fg, "{name}");
        }
    }

    #[test]
    fn rows_use_the_shared_selection_and_hover_cells() {
        let theme = Theme::cyber();
        let file = row("main.rs", SandboxEntryKind::File);
        let selected = sandbox_line(&file, CellState::Selected, 40, &theme);
        assert!(selected
            .spans
            .iter()
            .all(|span| span.style.bg == Some(theme.colors.selection)));
        assert_eq!(
            name_fg(&file, CellState::Selected, &theme),
            Some(theme.colors.on_selection)
        );
        let hovered = sandbox_line(&file, CellState::Hovered, 40, &theme);
        assert!(hovered
            .spans
            .iter()
            .all(|span| span.style.bg == Some(theme.colors.surface_hover)));
    }

    #[test]
    fn directories_show_their_fold_state() {
        let theme = Theme::cyber();
        let mut dir = row("src", SandboxEntryKind::Dir);
        assert!(text(&sandbox_line(&dir, CellState::Normal, 40, &theme)).starts_with(" ▸"));
        dir.expanded = true;
        assert!(text(&sandbox_line(&dir, CellState::Normal, 40, &theme)).starts_with(" ▾"));
        let hosted = sandbox_item(&dir, (CellState::Normal, true), &theme).line(40, &theme);
        let chevron = &hosted.spans[1];
        assert_eq!(chevron.content.as_ref(), Icon::FoldOpen.hosted());
        assert_eq!(chevron.style.fg, Some(design::icon_color(&theme)));
    }

    #[test]
    fn an_empty_tree_of_a_machine_says_whether_it_is_read_failed_or_asleep() {
        use crate::events::UiCommand;
        use crate::host::{PlacementState, PlacementView};
        let mut app = App::new();
        app.process_command(UiCommand::SetSandboxRemote("/workspace".into()));
        assert_eq!(empty_message(&app), "Reading the machine's files…");

        app.process_command(UiCommand::SandboxListing {
            dir: "/workspace".into(),
            entries: Err("refused".into()),
        });
        assert_eq!(
            empty_message(&app),
            "Could not read the machine's files: refused"
        );

        let agent_id = app.active_agent_id().to_string();
        app.process_command(UiCommand::SetPlacement {
            agent_id,
            state: PlacementState {
                placement: PlacementView::Cloud,
                asleep: true,
                ..PlacementState::default()
            },
        });
        assert_eq!(
            empty_message(&app),
            "The machine is asleep; its files show when it wakes."
        );
    }
}
