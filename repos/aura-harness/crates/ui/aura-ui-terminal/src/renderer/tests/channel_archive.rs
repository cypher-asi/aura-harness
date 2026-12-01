//! The ARCHIVE section at the bottom of MEMBERS: the members archived
//! once their task was done, under a header below the others, each on
//! two rows, lit while its chat is on screen.

use super::channels::channels_app;
use super::*;
use crate::events::{AgentSummary, UiCommand};

/// [`channels_app`] with `REN9`, an instance of `rust-engineer` that fixed
/// the parser's escapes, archived.
fn archive_app() -> crate::App {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels[0].archived_members = vec![AgentSummary {
        id: "r9".to_string(),
        name: "REN9: Fix parser escapes".to_string(),
        definition: Some("rust-engineer".to_string()),
        code: Some("REN9".to_string()),
        title: Some("Fix parser escapes".to_string()),
        cloud_machine: true,
        ..AgentSummary::default()
    }];
    app.process_command(UiCommand::SetChannels(channels));
    app
}

#[test]
fn test_archived_members_show_under_their_header_below_the_members() {
    let mut app = archive_app();
    app.toggle_members_section(true);
    let rows = render_rows(&mut app, 140);
    let at = |needle: &str| {
        rows.iter()
            .position(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
    };
    let archived = at("REN9");
    let header = archived - 1;
    let column = rows[header].find("ARCHIVED").map_or_else(
        || panic!("no header over REN9 in:\n{}", rows.join("\n")),
        |at| rows[header][..at].chars().count(),
    );
    assert!(at("Coordinator") < header, "below the members");
    let above: String = rows[header - 1].chars().skip(column).take(7).collect();
    assert_eq!(above.trim(), "", "a blank row over the header");
    assert!(rows[header].contains('▸') || rows[header].contains('▾'));
    assert!(
        rows[archived].contains('@'),
        "the @ stays: {}",
        rows[archived]
    );
    assert!(
        rows[archived].contains('☁'),
        "a cloud machine keeps its cloud: {}",
        rows[archived]
    );
    assert!(
        rows[archived].contains("rust-engineer"),
        "{}",
        rows[archived]
    );
    assert!(
        rows[archived + 1].contains("Fix parser escapes"),
        "what it did, below: {}",
        rows[archived + 1]
    );
}

#[test]
fn test_an_archived_members_row_is_lit_while_its_chat_is_on_screen() {
    let mut app = archive_app();
    let colors = test_theme().colors;
    // Under the header: the chat's bar names REN9 too once it is shown.
    let name_bg = |buffer: &ratatui::buffer::Buffer| {
        let row = row_of(buffer, "ARCHIVED") + 1;
        let (x, _) = find_cell(buffer, row, "rust-engineer").unwrap();
        buffer[(x, row)].bg
    };
    app.toggle_members_section(true);
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    assert_ne!(name_bg(&render_buffer(&mut app, 140)), colors.selection);

    app.process_command(UiCommand::SetActiveAgent("r9".to_string()));
    assert!(app.channel_open(), "its chat keeps the channel open");
    assert_eq!(name_bg(&render_buffer(&mut app, 140)), colors.selection);
}
