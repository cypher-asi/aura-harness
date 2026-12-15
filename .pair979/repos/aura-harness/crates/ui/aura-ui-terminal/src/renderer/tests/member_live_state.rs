//! A member's row as its state changes: a start's step and time where an
//! old failure was, and the whole reason of a failure the row cuts off
//! under it while pointed at.

use super::channels::channels_app;
use super::*;
use crate::events::{AgentSummary, StartStep, UiCommand};
use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

/// The channels app with its member `r1` (`RUS2`) as `state` makes it.
fn channel_with(state: AgentSummary) -> crate::App {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels[0].members = vec![
        AgentSummary {
            id: "co".to_string(),
            name: "Coordinator".to_string(),
            definition: Some("coordinator".to_string()),
            ..AgentSummary::default()
        },
        AgentSummary {
            id: "r1".to_string(),
            name: "RUS2".to_string(),
            definition: Some("rust-engineer".to_string()),
            code: Some("RUS2".to_string()),
            ..state
        },
    ];
    app.process_command(UiCommand::SetChannels(channels));
    app.open_channel_by_id("c1");
    app
}

#[test]
fn a_starting_member_shows_its_step_and_for_how_long() {
    let since_ms = aura_core_types::time::now_ms() - 86_000;
    let mut app = channel_with(AgentSummary {
        starting: true,
        start_step: Some(StartStep {
            label: "Preparing project snapshot".to_string(),
            index: 5,
            total: 9,
            since_ms,
            ..StartStep::default()
        }),
        ..AgentSummary::default()
    });
    let rows = render_rows(&mut app, 200);
    let screen = rows.join("\n");
    assert!(
        screen.contains("Starting 5/9 · Preparing proje"),
        "{screen}"
    );
    assert!(!screen.contains("Failed"), "{screen}");
    let mut wide = channel_with(AgentSummary {
        starting: true,
        ..AgentSummary::default()
    });
    let plain = render_rows(&mut wide, 200).join("\n");
    assert!(
        plain.contains("Starting in the cloud…"),
        "no step yet: {plain}"
    );
}

/// A move of the pointer onto `column`, `row`.
fn moved(column: usize, row: usize) -> MouseEvent {
    MouseEvent {
        kind: MouseEventKind::Moved,
        column: u16::try_from(column).unwrap(),
        row: u16::try_from(row).unwrap(),
        modifiers: KeyModifiers::empty(),
    }
}

#[test]
fn a_failure_the_row_cuts_off_stays_cut_off_under_the_pointer() {
    let why = "Could not start on a cloud machine: `cargo test --workspace --no-run` on \
               aura-proj-575d-build-fa8472 exited with 101: error[E0063]: missing field \
               `run_started` in initializer of `TurnExtras`";
    let mut app = channel_with(AgentSummary {
        error: Some(why.to_string()),
        ..AgentSummary::default()
    });
    let rows = render_rows(&mut app, 140);
    assert!(
        !rows.join("\n").contains("TurnExtras"),
        "the row cuts it off"
    );
    let (row, column) = rows
        .iter()
        .enumerate()
        .find_map(|(y, text)| {
            text.find("Failed: ")
                .map(|x| (y, text[..x].chars().count()))
        })
        .unwrap_or_else(|| panic!("no failure in:\n{}", rows.join("\n")));
    app.handle_mouse(moved(column, row));

    let pointed = render_rows(&mut app, 140).join("\n");
    assert!(!pointed.contains("TurnExtras"), "still cut off: {pointed}");
    assert!(!pointed.contains("run_started"), "still cut off: {pointed}");
}

#[test]
fn a_starting_member_keeps_the_screen_moving_so_its_time_counts_up() {
    let idle = channel_with(AgentSummary::default());
    assert!(!idle.animating(), "nothing moves for an idle member");
    let mut starting = channel_with(AgentSummary {
        starting: true,
        start_step: Some(StartStep {
            label: "Preparing project snapshot".to_string(),
            index: 5,
            total: 9,
            since_ms: aura_core_types::time::now_ms(),
            ..StartStep::default()
        }),
        ..AgentSummary::default()
    });
    assert!(
        starting.animating(),
        "its spinner turns, so its time is drawn again"
    );
    let failed = channel_with(AgentSummary {
        error: Some("Could not start on a cloud machine: no boxd key".to_string()),
        ..AgentSummary::default()
    });
    assert!(!failed.animating(), "a failed member is still");
    // Its icon is the spinner, not the member's `@`.
    let rows = render_rows(&mut starting, 160);
    let row = rows
        .iter()
        .find(|row| row.contains("rust-engineer"))
        .unwrap();
    assert!(!row.contains("@  rust-engineer"), "{row}");
}

#[test]
fn a_member_waiting_for_sign_in_says_so_in_warning_not_failed() {
    let mut app = channel_with(AgentSummary {
        waiting_for_sign_in: true,
        held_account: Some("Claude Max, ann@example.com".to_string()),
        ..AgentSummary::default()
    });
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(200, 30)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, &mut app, &test_theme()))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    let screen: Vec<String> = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect();
    let (y, row) = screen
        .iter()
        .enumerate()
        .find(|(_, row)| row.contains("Waiting for sign-in"))
        .unwrap_or_else(|| panic!("{}", screen.join("\n")));
    assert!(!row.contains("Failed"), "{row}");
    assert!(
        row.contains("Claude Max"),
        "the row names its account: {row}"
    );
    let x = row[..row.find("Waiting").unwrap()].chars().count();
    let color = buffer[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())].fg;
    assert_eq!(color, test_theme().colors.warning);
}

#[test]
fn a_reconnecting_member_shows_its_stage_its_progress_and_its_time() {
    let step = StartStep {
        title: "Reconnecting".to_string(),
        percent: Some(40),
        label: "Uploading build".to_string(),
        index: 3,
        total: 9,
        since_ms: aura_core_types::time::now_ms() - 18_000,
    };
    assert_eq!(
        super::super::member_tooltip::step_status(&step),
        "Reconnecting 3/9 · Uploading build 40% · 18s"
    );
    let mut app = channel_with(AgentSummary {
        reconnecting: true,
        start_step: Some(step),
        ..AgentSummary::default()
    });
    let rows = render_rows(&mut app, 200);
    let screen = rows.join("\n");
    assert!(screen.contains("Reconnecting 3/9 · Uploading"), "{screen}");
    assert!(
        !screen.contains("Reconnecting…"),
        "the step, not the bare word: {screen}"
    );
    assert!(app.animating(), "its time counts up");
    // A turn whose node updates first shows its step too, working.
    let updating = channel_with(AgentSummary {
        running: true,
        start_step: Some(StartStep {
            title: "Updating".to_string(),
            label: "Restarting node".to_string(),
            index: 5,
            total: 6,
            since_ms: aura_core_types::time::now_ms(),
            ..StartStep::default()
        }),
        ..AgentSummary::default()
    });
    let mut updating = updating;
    let screen = render_rows(&mut updating, 200).join("\n");
    assert!(
        screen.contains("Updating 5/6 · Restarting node"),
        "{screen}"
    );
}
