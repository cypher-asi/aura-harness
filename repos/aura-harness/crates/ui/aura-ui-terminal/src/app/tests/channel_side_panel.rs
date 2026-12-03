use super::*;

/// [`app_in_channel`] on `co`, with `#docs` (`c2`) listed after `#zode`.
pub(super) fn app_in_two_channels() -> (tempfile::TempDir, App) {
    let (dir, mut app) = app_in_channel("co");
    let mut channels = app.channels().to_vec();
    channels.push(crate::events::ChannelSummary {
        id: "c2".to_string(),
        slug: "docs".to_string(),
        coordinator_id: "dc".to_string(),
        members: vec![agent("dc", "Docs lead")],
        ..crate::events::ChannelSummary::default()
    });
    app.process_command(UiCommand::SetChannels(channels));
    (dir, app)
}

#[test]
fn test_the_hamburger_hides_the_right_column_across_channels_and_apps() {
    let (_dir, mut app) = app_in_two_channels();
    let agent_layout = (app.panels.record_visible, app.panels.sandbox_visible);
    app.toggle_side_column();
    assert!(!app.side_column_open());

    app.open_channel_by_id("c2");
    assert!(app.channel_open());
    assert!(
        !app.sandbox_panel_visible(),
        "another channel keeps it hidden"
    );

    // Among the agents the column is closed too, the agent's own panels
    // untouched for when it opens.
    app.show_agents_tab(AgentsTab::Projects);
    assert!(!app.channel_app());
    assert!(!app.side_column_shown(), "one button, one state");
    assert_eq!(
        (app.panels.record_visible, app.panels.sandbox_visible),
        agent_layout
    );

    // Opened there, it is open on coming back to the channel.
    app.toggle_side_column();
    assert!(app.side_column_shown());
    app.show_agents_tab(AgentsTab::Channels);
    assert!(app.channel_app());
    assert!(app.channel_open());
    assert!(app.sandbox_panel_visible(), "open on coming back");

    app.toggle_side_column();
    assert!(!app.sandbox_panel_visible());
}
