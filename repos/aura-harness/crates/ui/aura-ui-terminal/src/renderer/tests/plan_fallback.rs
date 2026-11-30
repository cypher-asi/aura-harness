//! An agent whose Claude plan hit its limit and whose calls continue on
//! zOS credits says so on its rows: a member's second row, and ` zOS`
//! after its name in the projects list.

use super::channels::channels_app;
use super::*;
use crate::events::{AgentSummary, UiCommand};

const ON_ZOS: &str = "Claude plan limit reached; continuing on zOS credits";

#[test]
fn a_member_on_zos_credits_says_so() {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels[0].members = vec![AgentSummary {
        id: "rus".to_string(),
        name: "RUS2".to_string(),
        definition: Some("rust-engineer".to_string()),
        code: Some("RUS2".to_string()),
        plan_fallback: Some(ON_ZOS.to_string()),
        ..AgentSummary::default()
    }];
    app.process_command(UiCommand::SetChannels(channels));
    app.open_channel_by_id("c1");
    let screen = render_rows(&mut app, 200).join("\n");
    // Cut to the column; the tooltip holds the rest.
    assert!(screen.contains("Claude plan limit reached"), "{screen}");
}

#[test]
fn an_agent_on_zos_credits_is_marked_in_its_row() {
    let mut app = crate::App::new();
    let rus = |on_zos: bool| AgentSummary {
        id: "rus".to_string(),
        name: "Rustacean".to_string(),
        plan_fallback: on_zos.then(|| ON_ZOS.to_string()),
        ..AgentSummary::default()
    };
    app.process_command(UiCommand::SetAgents(vec![rus(true)]));
    let buffer = render_buffer(&mut app, 140);
    let at = row_of(&buffer, "Rustacean");
    let (mark, _) = find_cell(&buffer, at, "zOS").expect("the zOS mark");
    assert_eq!(buffer[(mark, at)].fg, test_theme().colors.warning);

    app.process_command(UiCommand::SetAgents(vec![rus(false)]));
    let buffer = render_buffer(&mut app, 140);
    let at = row_of(&buffer, "Rustacean");
    assert!(find_cell(&buffer, at, "zOS").is_none(), "back on the plan");
}
