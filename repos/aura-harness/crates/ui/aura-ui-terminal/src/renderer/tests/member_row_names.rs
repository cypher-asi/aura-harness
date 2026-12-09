//! A spawned member's row in MEMBERS names it by its task's title beside
//! its code, not by the permanent agent its code already names; one with
//! no title yet falls back on that agent, and a long title is cut to the
//! row with its code kept. INFO's coordinator keeps its agent's name.

use super::channels::channels_app;
use super::*;
use crate::app::{PaneTab, SidePanelTab};
use crate::events::{AgentSummary, UiCommand};
use crate::member_card::MemberTaskView;

const TITLE: &str = "xYOLO label in bottom-left selector";
const LONG: &str = "Release feed: classify landings with an LLM, group them by project \
                    and post one digest to the channel";

/// `rust-engineer #<n>` with code `RUS<n>`, as the registry names a member
/// it spawns, handed `title` when there is one.
fn spawned(n: u32, title: Option<&str>) -> AgentSummary {
    AgentSummary {
        id: format!("m{n}"),
        name: format!("rust-engineer #{n}"),
        code: Some(format!("RUS{n}")),
        definition: Some("rust-engineer".into()),
        task: title.map(|title| MemberTaskView {
            title: title.into(),
            description: "What was asked.".into(),
            done: false,
        }),
        ..AgentSummary::default()
    }
}

/// `#zode` open on its coordinator with `members` after it.
fn zode_with(members: Vec<AgentSummary>) -> crate::App {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels[0].members = vec![AgentSummary {
        id: "co".into(),
        name: "Coordinator".into(),
        definition: Some("coordinator".into()),
        code: Some("COO2".into()),
        ..AgentSummary::default()
    }];
    channels[0].members.extend(members);
    app.process_command(UiCommand::SetChannels(channels));
    app.process_command(UiCommand::SetActiveAgent("co".into()));
    app.open_channel_by_id("c1");
    app
}

/// The row with `needle`, and the one under it.
fn rows_of(rows: &[String], needle: &str) -> (String, String) {
    let at = rows
        .iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")));
    (rows[at].clone(), rows[at + 1].clone())
}

#[test]
fn a_spawned_member_shows_its_code_and_task_title_not_its_agent() {
    let mut app = zode_with(vec![spawned(770, Some(TITLE))]);
    let rows = render_rows(&mut app, 160);
    let (first, second) = rows_of(&rows, "RUS770");
    assert!(first.contains("xYOLO label in"), "{first}");
    assert!(!first.contains("rust-engineer"), "{first}");
    assert!(!first.contains("#770"), "{first}");
    assert!(!second.contains("xYOLO"), "not again below: {second}");
    assert!(second.contains("Idle"), "{second}");
}

#[test]
fn a_member_with_no_title_yet_shows_its_agent() {
    let starting = AgentSummary {
        starting: true,
        ..spawned(771, None)
    };
    let mut app = zode_with(vec![starting]);
    let rows = render_rows(&mut app, 160);
    let (first, second) = rows_of(&rows, "RUS771");
    assert!(
        first.contains("rust-engineer"),
        "never an empty row: {first}"
    );
    assert!(second.contains("Starting in the cloud"), "{second}");
}

#[test]
fn a_long_title_is_cut_to_the_row_and_keeps_the_code() {
    let mut app = zode_with(vec![spawned(772, Some(LONG))]);
    let rows = render_rows(&mut app, 140);
    let (first, _) = rows_of(&rows, "RUS772");
    assert!(first.contains("Release feed"), "{first}");
    assert!(first.contains('…'), "cut: {first}");
    assert!(!first.contains("the channel"), "{first}");
    assert!(
        first.contains("RUS772 │"),
        "the code at the row's end: {first}"
    );
}

#[test]
fn infos_coordinator_keeps_its_agents_name() {
    let titled = AgentSummary {
        title: Some("Plan the release".into()),
        ..spawned(773, None)
    };
    let mut app = zode_with(vec![titled]);
    let mut channels = app.channels().to_vec();
    channels[0].members[0].title = Some("Plan the release".into());
    app.process_command(UiCommand::SetChannels(channels));
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelInfo));
    let rows = render_rows(&mut app, 160);
    let (row, _) = rows_of(&rows, "COO2");
    assert!(row.contains("coordinator"), "{row}");
}
