//! The Kernel panel's MEMBERS tab: the agent on screen, which leads its
//! run, then every agent the run brought in, each under the one that
//! started it, with how it is doing and how long it has worked.

use super::chrome::Body;
use super::processes::{format_elapsed, status_icon};
use super::side_list::{render_empty, shown_process, Lit};
use crate::app::{HoverTarget, MemberRow, MenuTarget};
use crate::view::{ListItem, ListRow, ListView, RowEnd};
use crate::{App, PaneTab, RecordsTab, Theme};
use aura_core_types::time::now_ms;
use ratatui::{layout::Rect, Frame};

/// Draw the members into `inner`, the body below the tab bar of the
/// panel bordered by `area`.
pub(super) fn render_members(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    if app.members().is_empty() {
        render_empty(frame, inner, "No agent on screen.", theme);
        return;
    }

    let body = Body::list(app, area, inner);
    let visible = body.visible();
    let scroll = app.sync_members_scroll(visible);
    let list = members_list(app, (scroll, visible), theme);
    app.set_member_rows_area(body.rows(), scroll);
    let tab = PaneTab::Records(RecordsTab::Members);
    body.draw_list(frame, app, (tab, list), theme);
}

/// The members on screen, the `visible` from `first` on.
fn members_list(app: &App, (first, visible): (usize, usize), theme: &Theme) -> ListView {
    let hovered = match app.hover() {
        Some(HoverTarget::MemberRow(index)) => Some(index),
        _ => None,
    };
    let menu_open = matches!(
        app.context_menu().map(|menu| &menu.target),
        Some(MenuTarget::Member(_))
    );
    let lit = Lit::new(hovered, (app.selected_member(), menu_open));
    let shown = shown_process(app);
    let now = now_ms();
    let rows = app
        .members()
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(i, member)| {
            let process = member.process.as_ref().map(|process| process.id.as_str());
            let state = lit.state(i, process.is_some() && process == shown);
            let icon = status_icon(app, member.status, theme);
            ListRow::Item(ListItem {
                depth: member.depth,
                end: Some(RowEnd::Text(member_time(member, now))),
                ..ListItem::new(state, icon, member.label.clone())
            })
        })
        .collect();
    let total = app.members().len();
    ListView {
        rows,
        first,
        total,
        // The lead alone: say who would join.
        note: (total == 1 && visible >= 2).then(|| "No agents joined yet.".to_owned()),
        ..ListView::default()
    }
}

/// `lead` for the agent on screen; how a member joined and how long it
/// has worked, or worked, for the rest: `task 4m12s`.
fn member_time(member: &MemberRow, now_ms: u64) -> String {
    let Some(kind) = member.kind else {
        return "lead".to_string();
    };
    let elapsed = member
        .ended_ms
        .unwrap_or(now_ms)
        .saturating_sub(member.started_ms);
    format!("{} {}", kind.label(), format_elapsed(elapsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{AgentSummary, ProcessKind, ProcessStatus, ProcessSummary, UiCommand};
    use crate::RecordsTab;
    use ratatui::{backend::TestBackend, Terminal};

    fn render_rows(app: &mut App, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| crate::renderer::render(frame, app, &Theme::cyber()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect()
            })
            .collect()
    }

    fn app_with_members() -> App {
        let mut app = App::new();
        app.process_command(UiCommand::SetAgents(vec![AgentSummary {
            id: "aa".into(),
            name: "Lead".into(),
            ..AgentSummary::default()
        }]));
        app.process_command(UiCommand::SetActiveAgent("aa".into()));
        let task = |id: &str, owner: &str, status: ProcessStatus| ProcessSummary {
            id: format!("task:{id}"),
            kind: ProcessKind::Task,
            label: format!("{id}-worker (explorer)"),
            status,
            owner_agent_id: owner.into(),
            started_ms: 1_000,
            ended_ms: (!status.is_live()).then_some(5_000),
            jump_agent_id: id.into(),
            ..ProcessSummary::default()
        };
        app.process_command(UiCommand::SetProcesses(vec![
            task("bb", "aa", ProcessStatus::Exited),
            task("cc", "bb", ProcessStatus::Failed),
        ]));
        app
    }

    #[test]
    fn the_members_tab_lists_the_run_under_its_lead() {
        let mut app = app_with_members();
        app.select_pane_tab(crate::PaneTab::Records(RecordsTab::Members));
        let rows = render_rows(&mut app, 300, 30);
        let screen = rows.join("\n");
        assert!(
            screen.contains("│  KERNEL  │ MEMBERS  │ POLICIES │"),
            "{screen}"
        );
        let lead = rows.iter().find(|row| row.contains("Lead")).unwrap();
        assert!(lead.contains("lead"), "{lead}");
        let child = rows.iter().find(|row| row.contains("bb-worker")).unwrap();
        assert!(child.contains("✓") && child.contains("task 4s"), "{child}");
        let grandchild = rows.iter().find(|row| row.contains("cc-worker")).unwrap();
        assert!(grandchild.contains("✗"), "{grandchild}");
        // In columns, not bytes: the panels beside it hold wide glyphs.
        let indent = |row: &str| row.chars().position(|c| c == '✓' || c == '✗').unwrap();
        assert!(
            indent(grandchild) > indent(child),
            "nested under its starter"
        );
        assert!(!screen.contains("o chat"), "no tab spells out its keys");
    }

    #[test]
    fn no_kernel_panel_tab_shows_a_count() {
        let mut app = app_with_members();
        let screen = render_rows(&mut app, 300, 30).join("\n");
        assert_eq!(app.records_tab(), RecordsTab::Kernel);
        assert!(
            screen.contains("│  KERNEL  │ MEMBERS  │ POLICIES │"),
            "{screen}"
        );
        assert!(!screen.contains("0 RECORDS"), "{screen}");
        assert!(!screen.contains("bb-worker"), "{screen}");

        app.set_host_chrome(true);
        let counted = [
            RecordsTab::Kernel,
            RecordsTab::Members,
            RecordsTab::Inbox,
            RecordsTab::Memory,
        ];
        for tab in counted {
            app.select_pane_tab(crate::PaneTab::Records(tab));
            render_rows(&mut app, 240, 30);
            let chrome = app
                .pane_chrome()
                .iter()
                .find(|chrome| chrome.pane == crate::Pane::Records)
                .expect("the kernel bar is handed over");
            assert_eq!(chrome.info, None, "{tab:?} shows no count");
        }
    }

    #[test]
    fn a_lead_alone_says_who_would_join() {
        let mut app = App::new();
        app.process_command(UiCommand::SetActiveAgent("aa".into()));
        app.select_pane_tab(crate::PaneTab::Records(RecordsTab::Members));
        let screen = render_rows(&mut app, 240, 30).join("\n");
        assert!(screen.contains("No agents joined yet."), "{screen}");
    }

    #[test]
    fn hosted_kernel_bars_hand_the_front_end_every_tab() {
        let mut app = app_with_members();
        app.set_host_chrome(true);
        app.select_pane_tab(crate::PaneTab::Records(RecordsTab::Members));
        render_rows(&mut app, 240, 30);
        let chrome = app
            .pane_chrome()
            .iter()
            .find(|chrome| chrome.pane == crate::Pane::Records)
            .expect("the kernel bar is handed over");
        assert_eq!(
            chrome.tabs,
            [
                crate::PaneTab::Records(RecordsTab::Kernel),
                crate::PaneTab::Records(RecordsTab::Members),
                crate::PaneTab::Records(RecordsTab::Policies),
                crate::PaneTab::Records(RecordsTab::Inbox),
                crate::PaneTab::Records(RecordsTab::Memory),
            ]
        );
        assert_eq!(
            chrome.active,
            Some(crate::PaneTab::Records(RecordsTab::Members))
        );
        assert_eq!(chrome.title, None);
        assert_eq!(chrome.info, None, "no count of the members");
    }
}
