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
            ProgrammedAgent::MergeRunner,
            "Merges wait · 3 queued",
            Some("aura-queue-1 can't be reached; merges wait"),
        ),
        row(ProgrammedAgent::Supervisor, "Watching the app", None),
    ]);
    app.process_command(UiCommand::SetChannels(channels));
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
    let runner = row_of(&rows, "merge-runner");
    let supervisor = row_of(&rows, "supervisor");
    assert!(runner > row_of(&rows, "Coordinator"));
    assert_eq!(supervisor, runner + 2);
    assert!(rows[runner].contains("MRU1"), "{}", rows[runner]);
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
fn a_runner_on_its_cloud_machine_has_the_cloud_and_the_supervisor_none() {
    use crate::events::InstancePlace;
    let mut app = system_app();
    let cloud = crate::host::PlacementView::Cloud.mark(app.host_icons());
    let mut runner = ProgrammedInstance::new(ProgrammedAgent::MergeRunner, "MRU1", "/r", "zode");
    runner.channels = vec!["c1".to_string()];
    let supervisor =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP1", "app", "desktop app");
    app.process_command(UiCommand::SetProgrammedInstances(vec![
        runner.clone(),
        supervisor.clone(),
    ]));
    let rows = render_rows(&mut app, 140);
    let at = row_of(&rows, "merge-runner");
    assert!(!rows[at].contains(&cloud), "local: {}", rows[at]);

    runner.place = InstancePlace::Cloud {
        machine: "aura-queue-1".to_string(),
    };
    app.process_command(UiCommand::SetProgrammedInstances(vec![runner, supervisor]));
    let rows = render_rows(&mut app, 140);
    let at = row_of(&rows, "merge-runner");
    assert!(rows[at].contains(&cloud), "on its machine: {}", rows[at]);
    let at = row_of(&rows, "supervisor");
    assert!(!rows[at].contains(&cloud), "{}", rows[at]);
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
        mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
    };
    let supervisor =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP1", "app", "desktop app");
    app.process_command(UiCommand::SetProgrammedInstances(vec![supervisor]));
    click(&mut app, "supervisor");
    assert_eq!(app.side_tab(), SidePanelTab::ChannelMembers);
    assert_eq!(app.active_agent_id(), active);
    assert!(app.runner_panel().is_none());
    assert_eq!(app.instance_panel(), Some("SUP1"), "its instance's panel");
    click(&mut app, "merge-runner");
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

/// The merge runner's menu, in the order it lists its items.
const RUNNER_MENU: [crate::app::MenuItem; 5] = [
    crate::app::MenuItem::Open,
    crate::app::MenuItem::RunnerStatus,
    crate::app::MenuItem::RunCloud,
    crate::app::MenuItem::RunLocal,
    crate::app::MenuItem::Stop,
];

/// Right-click the merge runner's MEMBERS row, under its name.
fn right_click_runner(app: &mut crate::App) {
    use crate::app::{PaneTab, SidePanelTab};
    use crossterm::event::{MouseButton, MouseEventKind};
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    let rows = render_rows(app, 140);
    let side = usize::from(app.areas.sandbox.expect("the side panel").x);
    let y = row_of(&rows, "merge-runner");
    let tail: String = rows[y].chars().skip(side).collect();
    let x = side + char_column(&tail, "merge-runner");
    let at = (u16::try_from(x).unwrap(), u16::try_from(y + 1).unwrap());
    mouse_at(app, MouseEventKind::Down(MouseButton::Right), at);
}

/// Pick `item` of the runner's open menu with the keys.
fn pick_runner_item(app: &mut crate::App, item: crate::app::MenuItem) {
    use crossterm::event::{KeyCode, KeyEvent};
    let at = RUNNER_MENU.iter().position(|&i| i == item).unwrap();
    for _ in 0..at {
        let _ = app.handle_key(KeyEvent::from(KeyCode::Down));
    }
    let _ = app.handle_key(KeyEvent::from(KeyCode::Enter));
}

#[test]
fn the_runners_menu_asks_its_status_and_moves_it_marking_where_it_lands() {
    use crate::app::MenuItem;
    use crate::events::{InstancePlace, UiEvent};
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    let mut app = system_app().with_event_sender(tx);
    let mut runner = ProgrammedInstance::new(ProgrammedAgent::MergeRunner, "MRU1", "/r", "zode");
    runner.channels = vec!["c1".to_string()];
    runner.stoppable = true;
    runner.place = InstancePlace::Cloud {
        machine: "aura-queue-1".to_string(),
    };
    app.process_command(UiCommand::SetProgrammedInstances(vec![runner]));
    right_click_runner(&mut app);
    let menu = app.context_menu().expect("the runner's menu").clone();
    assert_eq!(menu.items, RUNNER_MENU);
    assert_eq!(app.menu_detail(&menu, MenuItem::RunCloud), "  current");
    assert_eq!(app.menu_detail(&menu, MenuItem::RunLocal), "");

    for (item, expected) in [
        (MenuItem::RunnerStatus, None),
        (MenuItem::RunLocal, Some(false)),
        (MenuItem::RunCloud, Some(true)),
    ] {
        right_click_runner(&mut app);
        pick_runner_item(&mut app, item);
        assert!(app.context_menu().is_none(), "picking closes the menu");
        assert!(
            matches!(
                rx.try_recv(),
                Ok(UiEvent::SwitchMergeRunner { channel_id, requested, .. })
                    if channel_id == "c1" && requested == expected
            ),
            "{item:?}"
        );
    }
    let toast = app.notifications.current().map(|(text, _)| text.clone());
    assert!(
        toast.is_some_and(|text| text.contains("channel's chat")),
        "the ask is acknowledged at once"
    );
}

/// Click the MEMBERS row named `name`, the side panel drawn by the
/// terminal: its second row, under the name, which opens it as the rest
/// of the row does; a click on an agent's name opens its card instead.
fn click_member(app: &mut crate::App, name: &str) {
    use crate::app::{PaneTab, SidePanelTab};
    use crossterm::event::{MouseButton, MouseEventKind};
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    let rows = render_rows(app, 140);
    let side = usize::from(app.areas.sandbox.expect("the side panel").x);
    let y = row_of(&rows, name);
    let tail: String = rows[y].chars().skip(side).collect();
    let x = side + char_column(&tail, name);
    let at = (u16::try_from(x).unwrap(), u16::try_from(y + 1).unwrap());
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

/// The names of the MEMBERS rows drawn lit.
fn lit_rows(app: &mut crate::App) -> Vec<String> {
    use crate::app::{PaneTab, SidePanelTab};
    use crate::components::CellState;
    let tab = PaneTab::Side(SidePanelTab::ChannelMembers);
    app.set_host_panels(true);
    app.select_pane_tab(tab);
    render_rows_sized(app, 160, 50);
    app.set_host_panels(false);
    let list = app
        .pane_views()
        .iter()
        .rev()
        .filter(|view| view.tab == tab)
        .find_map(|view| view.list().cloned())
        .expect("MEMBERS drew a list");
    list.rows
        .iter()
        .filter_map(|row| row.item())
        .filter(|item| item.state == CellState::Selected)
        .map(|item| item.name.clone())
        .collect()
}

#[test]
fn a_programmed_row_is_lit_while_its_panel_is_open() {
    let mut app = system_app();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    let supervisor =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP1", "app", "desktop app");
    app.process_command(UiCommand::SetProgrammedInstances(vec![supervisor]));
    let in_chat = lit_rows(&mut app);
    assert_eq!(in_chat, ["Coordinator"], "the agent in the chat");

    click_member(&mut app, "supervisor");
    assert_eq!(app.instance_panel(), Some("SUP1"));
    assert_eq!(lit_rows(&mut app), ["supervisor"]);

    click_member(&mut app, "merge-runner");
    assert!(app.runner_panel().is_some());
    assert_eq!(lit_rows(&mut app), ["merge-runner"]);

    let _ = app.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(app.runner_panel().is_none());
    assert_eq!(lit_rows(&mut app), in_chat, "back to the agent in the chat");
}

#[test]
fn another_channels_runner_panel_lights_no_row_here() {
    let mut app = system_app();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    let in_chat = app.lit_channel_member();
    app.open_runner_panel_of("c2".to_string());
    assert!(app.runner_panel().is_some());
    assert_eq!(app.lit_channel_member(), in_chat);
    assert_eq!(in_chat, Some(0), "the coordinator, in the chat");
}

/// Whether the input box is drawn under the chat: its rule recorded and
/// its `+` prompt on the input's row.
fn box_shown(app: &mut crate::App) -> bool {
    let rows = render_rows(app, 140);
    let input = rows.len() - INPUT_FROM_BOTTOM;
    let rule = app.input_slot().and_then(|slot| slot.rule).is_some();
    let drawn = app.areas.input.is_some_and(|area| area.height > 0);
    assert_eq!(rule, drawn, "the slot and the input agree");
    assert_eq!(rule, rows[input].contains("+  "), "{}", rows.join("\n"));
    rule
}

/// Open `name`'s panel from MEMBERS, check the box goes, then switch to
/// the worker and check it comes back.
fn panel_puts_the_box_away(name: &str) {
    let (tx, _rx) = tokio::sync::mpsc::channel(64);
    let mut app = system_app().with_event_sender(tx);
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    let supervisor =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP1", "app", "desktop app");
    app.process_command(UiCommand::SetProgrammedInstances(vec![supervisor]));
    assert!(box_shown(&mut app), "the coordinator's chat has the box");

    click_member(&mut app, name);
    assert!(app.programmed_panel_open(), "{name}'s panel");
    assert!(!box_shown(&mut app), "no box under {name}'s panel");

    click_member(&mut app, "subagent");
    assert!(!app.programmed_panel_open(), "the worker's chat");
    assert!(box_shown(&mut app), "the box is back for the worker");
}

#[test]
fn the_merge_runner_puts_the_input_box_away_until_another_agent() {
    panel_puts_the_box_away("merge-runner");
}

#[test]
fn the_supervisor_puts_the_input_box_away_until_another_agent() {
    panel_puts_the_box_away("supervisor");
}

#[test]
fn esc_out_of_a_programmed_panel_brings_the_box_back() {
    let mut app = system_app();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    click_member(&mut app, "merge-runner");
    assert!(!box_shown(&mut app));
    let _ = app.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(box_shown(&mut app), "back on the coordinator's chat");
}
