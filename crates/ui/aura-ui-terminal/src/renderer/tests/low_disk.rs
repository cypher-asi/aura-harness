//! A cloud agent whose machine is low on disk shows it: its cloud in the
//! warning color, and a channel member says what is free.

use super::channels::channels_app;
use super::*;
use crate::events::{AgentSummary, UiCommand};
use crate::host::{PlacementState, PlacementView};

const FREE: &str = "6.2 GiB free of 98.0 GiB";

fn place(app: &mut crate::App, agent_id: &str) {
    app.process_command(UiCommand::SetPlacement {
        agent_id: agent_id.to_string(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            ..PlacementState::default()
        },
    });
}

#[test]
fn a_machine_low_on_disk_colors_the_cloud_as_a_warning() {
    let mut app = crate::App::new();
    let rus = |low_disk: Option<&str>| AgentSummary {
        id: "rus".to_string(),
        name: "Rustacean".to_string(),
        low_disk: low_disk.map(str::to_string),
        ..AgentSummary::default()
    };
    app.process_command(UiCommand::SetAgents(vec![rus(Some(FREE))]));
    place(&mut app, "rus");
    let buffer = render_buffer(&mut app, 140);
    let at = row_of(&buffer, "Rustacean");
    let (cloud, _) = find_cell(&buffer, at, "☁").expect("the cloud");
    let warning = test_theme().colors.warning;
    assert_eq!(buffer[(cloud, at)].fg, warning);

    app.process_command(UiCommand::SetAgents(vec![rus(None)]));
    let buffer = render_buffer(&mut app, 140);
    let at = row_of(&buffer, "Rustacean");
    let (cloud, _) = find_cell(&buffer, at, "☁").expect("the cloud");
    assert_ne!(buffer[(cloud, at)].fg, warning, "room again");
}

#[test]
fn a_member_low_on_disk_says_what_is_free() {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels[0].members = vec![AgentSummary {
        id: "rus".to_string(),
        name: "RUS2".to_string(),
        definition: Some("rust-engineer".to_string()),
        code: Some("RUS2".to_string()),
        low_disk: Some(FREE.to_string()),
        ..AgentSummary::default()
    }];
    app.process_command(UiCommand::SetChannels(channels));
    app.open_channel_by_id("c1");
    place(&mut app, "rus");
    let screen = render_rows(&mut app, 200).join("\n");
    assert!(
        screen.contains("Low disk: 6.2 GiB free of 98.0 GiB"),
        "{screen}"
    );
}
