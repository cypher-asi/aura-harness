//! Room between list items: at a front end's taller pitch every list
//! records a band whose rows are painted taller, a single-line row (KERNEL's
//! records too) at 1.5 grid rows, each line of a two-line item at 1.25 and
//! of a four-line QUEUE entry at 1.125, so every item has the same half row
//! more. A channel's MEMBERS, TASKS and HISTORY share the two-line pitch,
//! so switching between them leaves the day heading where it was. QUEUE's
//! target row is a one-row list docked at the bottom; a channel's INFO
//! and an empty QUEUE's note are single-line rows too, so their headings
//! and lines are as tall as every list's. Every channel tab's band starts
//! on the body's first row led by its first heading, painted a
//! single-line row tall, and a terminal keeps every list as it was.

use super::channels::channels_app;
use super::*;
use crate::app::{AgentsTab, ListPitch, PaneTab, SidePanelTab};
use crate::events::ChannelCommand;
use crate::events::{AgentSummary, BenchView, IntegrationView, UiCommand};

/// The desktop's pitch at its 14 pt font: 18 px cells, a gap of 9.
const DESKTOP: ListPitch = ListPitch { cell: 18, gap: 9 };

/// A single-line row's pixels at [`DESKTOP`], and each line of a two-line
/// item's.
const ONE_LINE: u16 = 27;
const TWO_LINES: u16 = 23;
/// Each line of a four-line QUEUE entry's, on whole pixels.
const FOUR_LINES: u16 = 20;

/// `channels_app` with something in every left-panel list, drawn at the
/// desktop's pitch.
fn padded_app() -> crate::App {
    let mut app = channels_app();
    let agent = |id: &str| AgentSummary {
        id: id.to_string(),
        name: format!("Agent {id}"),
        last_active_ms: Some(1_700_000_000_000),
        ..AgentSummary::default()
    };
    app.process_command(UiCommand::SetAgents(vec![agent("aa"), agent("bb")]));
    app.process_command(UiCommand::SetArchivedAgents(vec![agent("zz")]));
    app.process_command(UiCommand::BenchList {
        benches: vec![BenchView {
            id: "b1".to_string(),
            name: "Compare #1".to_string(),
            title: "fix the parser".to_string(),
            ..BenchView::default()
        }],
    });
    app.process_command(UiCommand::SetIntegrations(vec![IntegrationView {
        id: "gh".to_string(),
        name: "GitHub".to_string(),
        ..IntegrationView::default()
    }]));
    app.set_list_pitch(DESKTOP);
    app
}

/// The pixels the rows of the band drawn over `text` are painted, after
/// drawing `app`; `None` when no band covers any place it is drawn (the
/// chat may name it too).
fn band_over(app: &mut crate::App, text: &str) -> Option<u16> {
    let rows = render_rows_sized(app, 160, 40);
    assert!(rows.iter().any(|row| row.contains(text)), "no {text:?}");
    let places = rows.iter().enumerate().filter_map(|(y, row)| {
        let at = row.find(text)?;
        let x = row[..at].chars().count();
        Some((u16::try_from(x).ok()?, u16::try_from(y).ok()?))
    });
    let places: Vec<(u16, u16)> = places.collect();
    app.list_bands()
        .iter()
        .find(|band| {
            places
                .iter()
                .any(|&(x, y)| band.rows.contains(&y) && band.columns.contains(&x))
        })
        .map(|band| band.tall)
}

#[test]
fn every_left_panel_list_has_its_rows_taller() {
    let mut app = padded_app();
    for (tab, text, tall) in [
        (AgentsTab::Channels, "Search channels", Some(ONE_LINE)),
        (AgentsTab::Channels, "#  zode", Some(ONE_LINE)),
        (AgentsTab::Projects, "Agent aa", Some(ONE_LINE)),
        (AgentsTab::Archive, "Agent zz", Some(ONE_LINE)),
        (AgentsTab::Bench, "fix the parser", Some(TWO_LINES)),
        (AgentsTab::Integrations, "GitHub", Some(ONE_LINE)),
    ] {
        app.select_pane_tab(PaneTab::Agents(tab));
        assert_eq!(band_over(&mut app, text), tall, "{tab:?} {text}");
    }
    // AGENTS lists the roster's permanent agents: its band is a list row.
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Roster));
    render_rows_sized(&mut app, 160, 40);
    assert!(
        app.list_bands().iter().any(|band| band.tall == ONE_LINE),
        "AGENTS is a single-line list too"
    );
}

#[test]
fn a_channels_members_and_history_are_two_line_items_and_queue_four_line_ones() {
    let mut app = padded_app();
    app.open_channel_by_id("c1");
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    assert_eq!(band_over(&mut app, "subagent"), Some(TWO_LINES), "MEMBERS");

    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![crate::events::ChannelPostView {
            seq: 1,
            author: crate::events::ChannelPostAuthor::User,
            text: "Kick off the footer work".to_string(),
            ..crate::events::ChannelPostView::default()
        }],
    }));
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelHistory));
    assert_eq!(
        band_over(&mut app, "Kick off the footer work"),
        Some(TWO_LINES),
        "HISTORY"
    );

    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelQueue));
    assert_eq!(
        band_over(&mut app, "No merges yet."),
        Some(ONE_LINE),
        "an empty QUEUE's note is a single-line row, as a list's"
    );
    app.process_command(UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".to_string(),
        queue: super::channel_queue::zode_queue(),
    }));
    assert_eq!(band_over(&mut app, "feat/lexer"), Some(FOUR_LINES), "QUEUE");
    assert_eq!(band_over(&mut app, "docs/readme"), Some(FOUR_LINES));
    assert_eq!(
        band_over(&mut app, "Merges into main"),
        Some(ONE_LINE),
        "the target's row is a one-row list of its own"
    );
    let band = app
        .list_bands()
        .iter()
        .find(|band| band.heads.first() == Some(&0) && band.tall == FOUR_LINES)
        .cloned()
        .expect("the first day leads the entries' band");
    assert_eq!((band.single, band.lead), (ONE_LINE, Some(ONE_LINE)));
}

fn reply_record(seq: u64) -> crate::events::RecordSummary {
    crate::events::RecordSummary {
        seq,
        timestamp: String::new(),
        full_hash: String::new(),
        hash_suffix: String::new(),
        tx_kind: "Reply".to_string(),
        sender: String::new(),
        message: String::new(),
        action_count: 0,
        effect_status: String::new(),
        status: crate::events::RecordStatus::Ok,
        info: String::new(),
        what: String::new(),
        group: String::new(),
        detail: String::new(),
        error_details: String::new(),
        tx_id: String::new(),
        agent_id: String::new(),
        ts_ms: 0,
        policy: None,
    }
}

#[test]
fn kernels_records_are_a_single_line_list_at_the_taller_pitch_only() {
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetRecords((1..=40).map(reply_record).collect()));
    app.select_pane_tab(PaneTab::Records(crate::app::RecordsTab::Kernel));
    render_rows_sized(&mut app, 160, 40);
    assert!(app.list_bands().is_empty(), "a terminal records no band");
    app.set_list_pitch(DESKTOP);
    assert_eq!(band_over(&mut app, "#40  ✓ REPLY"), Some(ONE_LINE));
}

#[test]
fn a_terminal_keeps_every_item_on_its_own_rows_with_no_spacer() {
    let mut app = channels_app();
    app.open_channel_by_id("c1");
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    let rows = render_rows_sized(&mut app, 160, 40);
    assert!(app.list_bands().is_empty(), "no band at a terminal's pitch");
    let lead = line_with(&rows, "Coordinator");
    let worker = rows
        .iter()
        .enumerate()
        .skip(lead + 1)
        .find(|(_, row)| row.contains("subagent") || row.contains("Worker"))
        .map_or_else(
            || panic!("no worker row:\n{}", rows.join("\n")),
            |(at, _)| at,
        );
    assert_eq!(worker, lead + 2, "two rows an item, nothing between");
}

#[test]
fn a_channels_info_is_single_line_rows_with_its_headings_marked() {
    let mut app = super::channels::channel_info_app(None);
    app.set_list_pitch(DESKTOP);
    assert_eq!(band_over(&mut app, "AGENTS RUN"), Some(ONE_LINE), "INFO");
    let side = app.areas.sandbox.expect("the channel's panel");
    let band = app
        .list_bands()
        .iter()
        .find(|band| band.columns.contains(&(side.x + 1)))
        .cloned()
        .expect("INFO's band");
    assert_eq!(band.single, band.tall, "a heading is an item's height");
    assert_eq!(band.heads.first(), Some(&0), "CHANNEL heads the list");
    assert!(band.heads.len() > 1, "every section's heading: {band:?}");
}

/// Where the side panel draws its `Today` heading, and the band over it
/// (its rows, how many it shows and how tall each is), after drawing
/// `app` on `tab`.
fn today_on(app: &mut crate::App, tab: SidePanelTab) -> (usize, (std::ops::Range<u16>, u16, u16)) {
    app.select_pane_tab(PaneTab::Side(tab));
    let rows = render_rows_sized(app, 160, 40);
    let side = app.areas.sandbox.expect("the channel's panel");
    let in_panel = |row: &String| -> String {
        row.chars()
            .skip(usize::from(side.x))
            .take(usize::from(side.width))
            .collect()
    };
    let heading = rows
        .iter()
        .position(|row| in_panel(row).to_lowercase().contains("today"))
        .unwrap_or_else(|| panic!("{tab:?} has no Today heading:\n{}", rows.join("\n")));
    let y = u16::try_from(heading).unwrap_or(u16::MAX);
    let band = app
        .list_bands()
        .iter()
        .find(|band| band.rows.contains(&y) && band.columns.contains(&(side.x + 1)))
        .map_or_else(
            || panic!("{tab:?}: no band over its Today heading"),
            |band| (band.rows.clone(), band.shown, band.tall),
        );
    (heading, band)
}

#[test]
fn a_channels_tasks_members_and_history_share_one_pitch_so_the_day_heading_stays_put() {
    let now = aura_core_types::time::now_ms();
    let mut app = super::channel_tasks::channel_tasks_app();
    app.process_command(UiCommand::SetPlans(vec![crate::events::PlanView {
        step: None,
        path: ".aura/plans/auth.plan.md".to_string(),
        name: "Auth rework".to_string(),
        todos: Vec::new(),
        changed_ms: Some(now),
        stage: None,
    }]));
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![crate::events::ChannelPostView {
            seq: 1,
            author: crate::events::ChannelPostAuthor::User,
            text: "Kick off the footer work".to_string(),
            at_ms: now,
            ..crate::events::ChannelPostView::default()
        }],
    }));
    app.set_list_pitch(DESKTOP);

    let tasks = today_on(&mut app, SidePanelTab::Tasks);
    let history = today_on(&mut app, SidePanelTab::ChannelHistory);
    assert_eq!(tasks, history, "TASKS and HISTORY draw Today alike");
    assert_eq!(tasks.1 .2, TWO_LINES, "two-line items' rows");

    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    assert_eq!(band_over(&mut app, "subagent"), Some(TWO_LINES), "MEMBERS");
}

/// The band over the top of the side panel after drawing `app` on `tab`:
/// where it starts, its first drawn heading and its lead.
fn first_band_on(app: &mut crate::App, tab: SidePanelTab) -> (u16, Option<u16>, Option<u16>) {
    app.select_pane_tab(PaneTab::Side(tab));
    let rows = render_rows_sized(app, 160, 40);
    let side = app.areas.sandbox.expect("the channel's panel");
    let band = (app.list_bands().iter())
        .filter(|band| band.columns.contains(&(side.x + 1)) && band.rows.start > side.y)
        .min_by_key(|band| band.rows.start)
        .unwrap_or_else(|| panic!("{tab:?}: no band:\n{}", rows.join("\n")));
    (band.rows.start, band.heads.first().copied(), band.lead)
}

#[test]
fn every_channel_tab_starts_with_its_first_heading_on_the_same_row_and_height() {
    let now = aura_core_types::time::now_ms();
    let mut app = super::channel_tasks::channel_tasks_app();
    app.process_command(UiCommand::SetPlans(vec![crate::events::PlanView {
        step: None,
        path: ".aura/plans/auth.plan.md".to_string(),
        name: "Auth rework".to_string(),
        todos: Vec::new(),
        changed_ms: Some(now),
        stage: None,
    }]));
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![crate::events::ChannelPostView {
            seq: 1,
            author: crate::events::ChannelPostAuthor::User,
            text: "Kick off the footer work".to_string(),
            at_ms: now,
            ..crate::events::ChannelPostView::default()
        }],
    }));
    app.process_command(UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".to_string(),
        queue: super::channel_queue::zode_queue(),
    }));
    app.set_list_pitch(DESKTOP);
    let first = first_band_on(&mut app, SidePanelTab::ChannelMembers);
    assert_eq!((first.1, first.2), (Some(0), Some(ONE_LINE)), "MEMBERS");
    for tab in [
        SidePanelTab::ChannelInfo,
        SidePanelTab::ChannelQueue,
        SidePanelTab::Tasks,
        SidePanelTab::ChannelHistory,
    ] {
        assert_eq!(
            first_band_on(&mut app, tab),
            first,
            "{tab:?} against MEMBERS"
        );
    }
}
