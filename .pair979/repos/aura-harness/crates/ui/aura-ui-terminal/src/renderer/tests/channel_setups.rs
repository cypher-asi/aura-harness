//! CHANNELS while the session sets up a new channel's repo
//! (`ChannelCommand::RepoSetups`): a spinning row where the channel will
//! be listed, gone once the channel takes its place.

use super::channels::channels_app;
use super::*;
use crate::events::{ChannelCommand, ChannelSetupView, ChannelSummary, UiCommand};

/// `RepoSetups` listing `slugs` as under way.
fn setups(slugs: &[&str]) -> UiCommand {
    UiCommand::Channel(ChannelCommand::RepoSetups(
        (slugs.iter())
            .map(|slug| ChannelSetupView {
                slug: (*slug).to_string(),
                folder: format!("/work/{slug}"),
            })
            .collect(),
    ))
}

/// The row of `rows` that reads `slug` and `setting up`.
fn setup_row(rows: &[String], slug: &str) -> Option<usize> {
    rows.iter()
        .position(|row| row.contains(slug) && row.contains("setting up"))
}

#[test]
fn a_repo_being_set_up_has_a_spinning_row_after_the_channels() {
    let mut app = channels_app();
    assert!(!app.animating(), "nothing turns before");
    app.process_command(setups(&["site"]));
    let rows = render_rows(&mut app, 120);
    let screen = rows.join("\n");
    let setup = setup_row(&rows, "site").unwrap_or_else(|| panic!("no row in:\n{screen}"));
    let channel = (rows.iter())
        .position(|row| row.contains("#  zode"))
        .unwrap_or_else(|| panic!("no #zode in:\n{screen}"));
    assert_eq!(channel + 1, setup, "{screen}");
    assert!(!rows[setup].contains("#  site"), "a spinner, not a `#`");
    assert!(app.animating(), "its spinner turns");
}

#[test]
fn the_row_goes_once_the_channel_is_listed_or_the_set_up_ends() {
    let mut app = channels_app();
    app.process_command(setups(&["site"]));
    let mut channels = app.channels().to_vec();
    channels.push(ChannelSummary {
        id: "c2".to_string(),
        slug: "site".to_string(),
        ..ChannelSummary::default()
    });
    // The channel comes before the set-up's end: it takes the row's place.
    app.process_command(UiCommand::SetChannels(channels));
    let rows = render_rows(&mut app, 120);
    assert_eq!(setup_row(&rows, "site"), None, "{}", rows.join("\n"));
    assert!(rows.iter().any(|row| row.contains("#  site")));

    app.process_command(setups(&[]));
    let rows = render_rows(&mut app, 120);
    assert_eq!(setup_row(&rows, "site"), None);
    assert!(app.channel_setups().is_empty());
}

#[test]
fn a_set_up_with_no_channels_yet_is_listed_alone() {
    use crate::app::{AgentsTab, PaneTab};
    let mut app = crate::App::new();
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    app.process_command(setups(&["site"]));
    let rows = render_rows(&mut app, 120);
    let screen = rows.join("\n");
    assert!(setup_row(&rows, "site").is_some(), "{screen}");
    let list: Vec<String> = rows
        .iter()
        .map(|row| row.chars().take(30).collect())
        .collect();
    assert!(
        !list.iter().any(|row| row.contains("No channels")),
        "{screen}"
    );
}
