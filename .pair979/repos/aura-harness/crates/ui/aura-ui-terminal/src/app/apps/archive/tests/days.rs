//! The Archive's day headings: where they go, folding them by a click,
//! the pointer on them and the scroll over a folded day.

use super::{agent, app, cell_of, click, screen, shown_ids};
use crate::app::days::day_of;
use crate::app::{AgentsTab, App, ArchiveRow, HoverTarget, Pane};
use crate::events::{AgentSummary, UiCommand, UiEvent};
use chrono::{DateTime, Local, NaiveDate, TimeZone};
use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

/// Noon local time on `day` of January 2024.
fn noon(day: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2024, 1, day, 12, 0, 0)
        .single()
        .unwrap()
}

/// The local day `day` of January 2024, as an archived agent's day.
fn date(day: u32) -> Option<NaiveDate> {
    day_of(u64::try_from(noon(day).timestamp_millis()).ok())
}

fn archived_at(id: &str, depth: usize, at: DateTime<Local>) -> AgentSummary {
    AgentSummary {
        archived_at_ms: u64::try_from(at.timestamp_millis()).ok(),
        ..agent(id, depth)
    }
}

/// `dd` (over `ee`, opened) and `ff` on the 10th, `gg` on the 9th, `hh`
/// at no known time.
fn three_days() -> App {
    let (mut app, _rx) = app();
    app.process_command(UiCommand::SetArchivedAgents(vec![
        archived_at("dd", 0, noon(10)),
        // Under dd: it stays with its head whatever its own time.
        archived_at("ee", 1, noon(3)),
        archived_at("ff", 0, noon(10)),
        archived_at("gg", 0, noon(9)),
        agent("hh", 0),
    ]));
    app.toggle_archived(0);
    app
}

#[test]
fn archive_rows_put_a_heading_before_each_new_day() {
    let mut app = three_days();
    let agent_row = |index| ArchiveRow::Agent { index };
    assert_eq!(
        app.archive_rows(),
        vec![
            ArchiveRow::Day(date(10)),
            agent_row(0),
            agent_row(1),
            agent_row(2),
            ArchiveRow::Day(date(9)),
            agent_row(3),
            ArchiveRow::Day(None),
            agent_row(4),
        ]
    );

    app.process_command(UiCommand::SetArchivedAgents(Vec::new()));
    assert!(app.archive_rows().is_empty());
}

#[test]
fn a_folded_day_keeps_its_heading_and_drops_its_agents() {
    let mut app = three_days();
    app.toggle_archive_day(date(10));
    assert!(!app.archive_day_open(date(10)));
    assert!(app.archive_day_open(date(9)), "the other days stay open");
    assert_eq!(
        app.archive_rows(),
        vec![
            ArchiveRow::Day(date(10)),
            ArchiveRow::Day(date(9)),
            ArchiveRow::Agent { index: 3 },
            ArchiveRow::Day(None),
            ArchiveRow::Agent { index: 4 },
        ],
        "dd, the agent under it and ff go"
    );

    // Kept while another app is in front.
    app.show_agents_tab(AgentsTab::Projects);
    app.show_agents_tab(AgentsTab::Archive);
    assert_eq!(shown_ids(&app), ["gg", "hh"]);

    app.toggle_archive_day(date(10));
    assert_eq!(shown_ids(&app), ["dd", "ee", "ff", "gg", "hh"]);
}

#[test]
fn a_click_on_a_day_heading_folds_it_and_opens_no_chat() {
    let (mut app, mut rx) = app();
    app.process_command(UiCommand::SetArchivedAgents(vec![
        archived_at("dd", 0, Local::now()),
        agent("ee", 0),
    ]));
    app.show_agents_tab(AgentsTab::Archive);
    while rx.try_recv().is_ok() {}
    let rows = screen(&mut app, 100);
    assert!(rows.iter().any(|row| row.contains("▾  TODAY")));
    assert!(rows.iter().any(|row| row.contains("▾  EARLIER")));

    click(&mut app, cell_of(&rows, "TODAY"));
    assert!(
        !std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(e, UiEvent::SelectAgent(_))),
        "a heading opens no chat"
    );
    let rows = screen(&mut app, 100);
    assert!(rows.iter().any(|row| row.contains("▸  TODAY")), "it turns");
    assert_eq!(shown_ids(&app), ["ee"], "its agent folds away");

    click(&mut app, cell_of(&rows, "TODAY"));
    screen(&mut app, 100);
    assert_eq!(shown_ids(&app), ["dd", "ee"], "a second click opens it");
}

#[test]
fn the_pointer_on_a_day_heading_lights_it_in_the_agents_panel() {
    let (mut app, _rx) = app();
    app.process_command(UiCommand::SetArchivedAgents(vec![
        agent("dd", 0),
        agent("ee", 0),
    ]));
    app.show_agents_tab(AgentsTab::Archive);
    let (column, row) = cell_of(&screen(&mut app, 100), "EARLIER");
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.hover(), Some(HoverTarget::ArchiveDay(0)));
    let target = app.panel_target_at(column, row).map(|hit| hit.pane);
    assert_eq!(target, Some(Pane::Agents), "a desktop press reaches it");
}

#[test]
fn a_highlight_in_a_folded_day_scrolls_to_its_heading() {
    let (mut app, _rx) = app();
    let mut archive: Vec<AgentSummary> = (0..30)
        .map(|n| archived_at(&format!("a{n:02}"), 0, noon(10)))
        .collect();
    archive.push(agent("zz", 0));
    app.process_command(UiCommand::SetArchivedAgents(archive));
    app.select_archived_row(30);
    app.sync_archived_scroll(5);
    // Rows: TODAY, 30 agents, EARLIER, zz.
    assert_eq!(app.archived_scroll(), 28, "zz and its heading on screen");

    app.toggle_archive_day(None);
    app.sync_archived_scroll(5);
    assert_eq!(app.selected_archived(), 30, "the highlight stays on zz");
    assert!(
        (27..=31).contains(&app.archived_scroll()),
        "the heading, row 31, is on screen: {}",
        app.archived_scroll()
    );
}
