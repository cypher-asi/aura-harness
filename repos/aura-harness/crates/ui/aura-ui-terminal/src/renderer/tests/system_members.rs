//! The programmed agents' instances on MEMBERS: the merge runner and the
//! supervisor, listed after the agents with how each stands, opening no
//! chat; the merge runner's opens its runner panel over the chat instead,
//! the supervisor's its instance's panel.

use super::channels::channels_app;
use super::*;
use crate::events::{AgentSummary, ProgrammedAgent, ProgrammedInstance, UiCommand};

/// `#zode` with a merge runner whose cloud runner can't be reached, and a
/// supervisor that watches, after its agents.
fn system_app() -> crate::App {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    let row = |member: ProgrammedAgent, title: &str, error: Option<&str>| AgentSummary {
        id: member.row_id("c1"),
        name: member.name().to_string(),
        definition: Some(member.name().to_string()),
        code: Some(format!("{}1", member.preferred_abbreviation())),
        title: Some(title.to_string()),
        error: error.map(str::to_string),
        system: Some(member),
        ..AgentSummary::default()
    };
    channels[0].members.extend([
        row(
            ProgrammedAgent::MergeLeader,
            "Merges wait · 3 queued",
            Some("aura-queue-1 can't be reached; merges wait"),
        ),
        row(ProgrammedAgent::Supervisor, "Watching the app", None),
    ]);
    app.process_command(UiCommand::SetChannels(channels));
    app.unfold_channel_members();
    app.open_channel_by_id("c1");
    app
}

fn row_of(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
}

#[test]
fn system_members_follow_the_agents_saying_how_each_stands() {
    let mut app = system_app();
    let rows = render_rows(&mut app, 140);
    let runner = row_of(&rows, "merge-leader");
    let supervisor = row_of(&rows, "supervisor");
    assert!(runner > row_of(&rows, "Coordinator"));
    assert_eq!(supervisor, runner + 2);
    assert!(rows[runner].contains("MLE1"), "{}", rows[runner]);
    // Why merges wait, as it is: not as a failed agent's work.
    assert!(
        rows[runner + 1].contains("aura-queue-1 can't be"),
        "{}",
        rows[runner + 1]
    );
    assert!(!rows[runner + 1].contains("Failed"), "{}", rows[runner + 1]);
    assert!(rows[supervisor].contains("SUP1"));
    assert!(rows[supervisor + 1].contains("Watching the app"));
}

#[test]
fn each_rows_panel_opens_over_the_chat_and_neither_opens_a_chat() {
    use crate::app::{PaneTab, SidePanelTab};
    use crate::events::UiEvent;
    use crossterm::event::{MouseButton, MouseEventKind};
    let mut app = system_app();
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    app.link.event_tx = Some(tx);
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    let active = app.active_agent_id().to_string();
    let rows = render_rows(&mut app, 140);
    let side = usize::from(app.areas.sandbox.expect("the side panel").x);
    let click = |app: &mut crate::App, name: &str| {
        let y = row_of(&rows, name);
        let tail: String = rows[y].chars().skip(side).collect();
        let x = side + char_column(&tail, name);
        let at = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
        mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    };
    let supervisor =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP1", "app", "desktop app");
    app.process_command(UiCommand::SetProgrammedInstances(vec![supervisor]));
    click(&mut app, "supervisor");
    assert_eq!(app.side_tab(), SidePanelTab::ChannelMembers);
    assert_eq!(app.active_agent_id(), active);
    assert!(app.runner_panel().is_none());
    assert_eq!(app.instance_panel(), Some("SUP1"), "its instance's panel");
    click(&mut app, "merge-leader");
    assert_eq!(app.side_tab(), SidePanelTab::ChannelMembers);
    assert_eq!(app.active_agent_id(), active);
    let panel = app.runner_panel().expect("the merge runner's panel");
    assert_eq!(panel.channel_id, "c1");
    let watches = |rx: &mut tokio::sync::mpsc::Receiver<UiEvent>| -> Vec<bool> {
        std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|event| match event {
                UiEvent::WatchMergeRunner { channel_id, on, .. } if channel_id == "c1" => Some(on),
                _ => None,
            })
            .collect()
    };
    assert_eq!(watches(&mut rx), [true]);

    let _ = app.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(app.runner_panel().is_none());
    assert_eq!(watches(&mut rx), [false]);
}
