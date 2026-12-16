//! A cloud agent whose node the hub couldn't update shows it: a red `!`
//! after its cloud in the failure color, and a channel member says why;
//! once an update works, both go.

use super::channels::channels_app;
use super::*;
use crate::events::{AgentSummary, UiCommand};
use crate::host::{PlacementState, PlacementView};

const WHY: &str = "the update failed: disk full";

fn place(app: &mut crate::App, agent_id: &str) {
    app.process_command(UiCommand::SetPlacement {
        agent_id: agent_id.to_string(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            ..PlacementState::default()
        },
    });
}

fn rus(failed: Option<&str>) -> AgentSummary {
    AgentSummary {
        id: "rus".to_string(),
        name: "Rustacean".to_string(),
        update_failed: failed.map(str::to_string),
        ..AgentSummary::default()
    }
}

#[test]
fn a_failed_update_marks_the_row_in_red_and_a_later_success_clears_it() {
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetAgents(vec![rus(Some(WHY))]));
    place(&mut app, "rus");
    let buffer = render_buffer(&mut app, 140);
    let at = row_of(&buffer, "Rustacean");
    let (cloud, _) = find_cell(&buffer, at, "☁").expect("the cloud");
    let bang = (cloud..buffer.area.width)
        .find(|&x| buffer[(x, at)].symbol() == "!")
        .expect("a ! after the cloud");
    assert!(bang <= cloud + 3, "right after it");
    let red = crate::renderer::failure_color(&test_theme());
    assert_eq!(
        buffer[(cloud, at)].fg,
        red,
        "the cloud in the failure color"
    );
    assert_eq!(buffer[(bang, at)].fg, red, "and its !");

    // The next update works: the row is told so.
    app.process_command(UiCommand::SetAgents(vec![rus(None)]));
    let buffer = render_buffer(&mut app, 140);
    let at = row_of(&buffer, "Rustacean");
    let (cloud, _) = find_cell(&buffer, at, "☁").unwrap();
    let bang = (cloud..cloud + 4).find(|&x| buffer[(x, at)].symbol() == "!");
    assert_eq!(bang, None, "the ! went");
    assert_ne!(buffer[(cloud, at)].fg, red);
}

#[test]
fn a_member_whose_update_failed_says_why() {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels[0].members = vec![AgentSummary {
        id: "rus".to_string(),
        name: "RUS2".to_string(),
        definition: Some("rust-engineer".to_string()),
        code: Some("RUS2".to_string()),
        update_failed: Some(WHY.to_string()),
        ..AgentSummary::default()
    }];
    app.process_command(UiCommand::SetChannels(channels));
    app.open_channel_by_id("c1");
    place(&mut app, "rus");
    let screen = render_rows(&mut app, 200).join("\n");
    let member = screen
        .lines()
        .find(|l| l.contains("rust-engineer"))
        .expect("its row");
    assert!(member.contains('!'), "{member}");
    assert!(
        screen.contains("Node not updated: the update failed"),
        "{screen}"
    );
}
