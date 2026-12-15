//! Programmed agents in AGENTS: each programmed definition with its
//! running instances under it, coded and showing how each stands; a
//! click opens the runner panel or the instance's own (the menu's Stop
//! is in `app::tests::programmed_roster`).

use super::*;
use crate::app::{AgentsTab, PaneTab};
use crate::events::{
    AgentDefinitionSummary, InstanceEvent, InstancePlace, InstanceState, ProgrammedAgent,
    ProgrammedInstance, UiCommand, UiEvent,
};
use crossterm::event::{MouseButton, MouseEventKind};

fn definition(
    name: &str,
    abbreviation: &str,
    programmed: Option<ProgrammedAgent>,
) -> AgentDefinitionSummary {
    AgentDefinitionSummary {
        name: name.to_string(),
        description: format!("What {name} does"),
        abbreviation: Some(abbreviation.to_string()),
        programmed,
    }
}

/// A stuck cloud runner serving `#zode` (c1), and a supervisor.
fn instances() -> Vec<ProgrammedInstance> {
    let mut runner =
        ProgrammedInstance::new(ProgrammedAgent::MergeRunner, "MRU1", "/r", "aura-harness");
    runner.state = InstanceState::Stuck;
    runner.place = InstancePlace::Cloud {
        machine: "aura-queue-8ca3".to_string(),
    };
    runner.title = "Merges wait".to_string();
    runner.error = Some("aura-queue-8ca3 can't be reached".to_string());
    runner.channels = vec!["c1".to_string()];
    runner.stoppable = true;
    let mut supervisor =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP1", "app", "desktop app");
    supervisor.state = InstanceState::Running;
    supervisor.title = "Watching the app".to_string();
    supervisor.started_ms = Some(1_700_000_000_000);
    supervisor.recent = vec![InstanceEvent {
        at_ms: 1_700_000_100_000,
        text: "Started the app again after it froze, 2 s later".to_string(),
    }];
    supervisor.log = Some("/home/me/.aura/logs/swarm.jsonl".to_string());
    vec![runner, supervisor]
}

/// AGENTS in front, listing `reviewer` and the two programmed agents with
/// their instances, and sending its events to the returned receiver.
fn programmed_app() -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let mut app = crate::App::new();
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    app.link.event_tx = Some(tx);
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        definition("reviewer", "REV", None),
        definition("merge-runner", "MRU", Some(ProgrammedAgent::MergeRunner)),
        definition("supervisor", "SUP", Some(ProgrammedAgent::Supervisor)),
    ]));
    app.process_command(UiCommand::SetProgrammedInstances(instances()));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Roster));
    (app, rx)
}

fn row_of(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
}

/// Press and release the left button on `needle`'s first cell, in the
/// agents panel's rows.
fn click(app: &mut crate::App, rows: &[String], needle: &str) {
    let y = row_of(rows, needle);
    let x = char_column(&rows[y], needle);
    let at = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

#[test]
fn programmed_agents_list_their_instances_under_them_with_codes_and_state() {
    let (mut app, _rx) = programmed_app();
    let rows = render_rows(&mut app, 140);
    let runner = row_of(&rows, "merge-runner");
    let instance = row_of(&rows, "aura-harness");
    let supervisor = row_of(&rows, "supervisor");
    let watching = row_of(&rows, "desktop app");
    assert!(row_of(&rows, "reviewer") < runner);
    assert_eq!(instance, runner + 1, "{}", rows.join("\n"));
    assert_eq!(supervisor, instance + 1);
    assert_eq!(watching, supervisor + 1);
    assert!(rows[runner].contains("MRU"), "{}", rows[runner]);
    assert!(rows[instance].contains("MRU1"), "{}", rows[instance]);
    assert!(rows[watching].contains("SUP1"), "{}", rows[watching]);
    // Wide enough, a row says what its instance does, a stuck one why,
    // and a cloud runner shows its cloud.
    let theme = test_theme();
    let list = super::super::agents::roster::roster_list(&app, (0, usize::MAX), &theme);
    let lines: Vec<String> = list
        .lines(100, &theme)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        })
        .collect();
    let stuck = row_of(&lines, "aura-harness");
    assert!(
        lines[stuck].contains("can't be reached"),
        "{}",
        lines[stuck]
    );
    assert!(lines[stuck].contains('☁'), "{}", lines[stuck]);
    let watching = row_of(&lines, "desktop app");
    assert!(
        lines[watching].contains("Watching the app"),
        "{}",
        lines[watching]
    );
    assert!(!lines[watching].contains('☁'));
}

#[test]
fn a_stuck_instance_is_named_in_red_and_a_running_one_has_a_lit_dot() {
    let (app, _rx) = programmed_app();
    let theme = test_theme();
    let list = super::super::agents::roster::roster_list(&app, (0, usize::MAX), &theme);
    let lines = list.lines(140, &theme);
    let span_of = |needle: &str| {
        lines
            .iter()
            .flat_map(|line| line.spans.iter())
            .find(|span| span.content.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?}"))
            .clone()
    };
    assert_eq!(
        span_of("aura-harness").style.fg,
        Some(crate::renderer::failure_color(&theme))
    );
    let running = lines
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.contains("desktop app"))
        })
        .unwrap();
    let dot = running
        .spans
        .iter()
        .find(|span| span.content.contains('●'))
        .expect("the running dot");
    assert_eq!(dot.style.fg, Some(theme.colors.success));
}

#[test]
fn clicking_a_runner_opens_its_runner_panel_and_the_supervisor_its_own() {
    let (mut app, _rx) = programmed_app();
    let rows = render_rows(&mut app, 140);
    click(&mut app, &rows, "aura-harness");
    let panel = app.runner_panel().expect("the runner's panel");
    assert_eq!(panel.channel_id, "c1");

    click(&mut app, &rows, "desktop app");
    assert_eq!(app.instance_panel(), Some("SUP1"));
    let rows = render_rows(&mut app, 140).join("\n");
    assert!(rows.contains("SUP1 · PROGRAMMED · THIS COMPUTER"), "{rows}");
    assert!(rows.contains("Watching the app"), "{rows}");
    assert!(
        rows.contains("Started the app again after it froze"),
        "{rows}"
    );
    assert!(rows.contains("/home/me/.aura/logs/swarm.jsonl"), "{rows}");

    // The definition's row opens its first instance.
    let rows = render_rows(&mut app, 140);
    let y = row_of(&rows, "merge-runner");
    let x = char_column(&rows[y], "merge-runner");
    let at = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    assert!(app.runner_panel().is_some());
}

#[test]
fn a_programmed_agents_panel_sits_in_the_chats_text_column() {
    let (mut app, _rx) = programmed_app();
    let rows = render_rows(&mut app, 200);
    let chat = app.areas.chat_text.expect("the chat is drawn");
    // The chat's text starts right of the avatars' gutter; a panel has
    // no avatars and starts at the gutter's left, as a plan does.
    let left = chat.x - crate::view::chat::AVATAR_GUTTER;
    for (needle, open) in [("desktop app", "SUP1"), ("aura-harness", "runner")] {
        click(&mut app, &rows, needle);
        render_rows(&mut app, 200);
        let panel = app.areas.chat_rows.expect("the panel's rows");
        assert_eq!(panel.x, left, "{open} starts where the chat's column does");
        assert_eq!(
            panel.right(),
            chat.right(),
            "{open} ends where the chat's text does"
        );
    }
    assert!(app.runner_panel().is_some());
}

#[test]
fn a_programmed_agent_with_no_instance_says_how_one_starts() {
    let (mut app, _rx) = programmed_app();
    app.process_command(UiCommand::SetProgrammedInstances(Vec::new()));
    let rows = render_rows(&mut app, 140);
    click(&mut app, &rows, "supervisor");
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(screen.contains("No supervisor runs."), "{screen}");
}

#[test]
fn a_runner_only_up_shows_its_dot_name_and_code_alone() {
    let (mut app, _rx) = programmed_app();
    let mut idle =
        ProgrammedInstance::new(ProgrammedAgent::MergeRunner, "MRU1", "/r", "aura-harness");
    idle.place = InstancePlace::Cloud {
        machine: "aura-queue-8ca3".to_string(),
    };
    let watching =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP1", "app", "desktop app");
    app.process_command(UiCommand::SetProgrammedInstances(vec![idle, watching]));
    let theme = test_theme();
    let list = super::super::agents::roster::roster_list(&app, (0, usize::MAX), &theme);
    let lines: Vec<String> = list
        .lines(100, &theme)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        })
        .collect();
    let runner = &lines[row_of(&lines, "aura-harness")];
    assert!(runner.contains("MRU1") && runner.contains('●'), "{runner}");
    assert!(
        !runner.contains('☁') && !runner.contains("Ready on"),
        "{runner}"
    );
    let supervisor = &lines[row_of(&lines, "desktop app")];
    assert!(supervisor.contains("SUP1"), "{supervisor}");
    assert!(!supervisor.contains("Watching"), "{supervisor}");
}
