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
fn test_a_hidden_channel_panel_stays_hidden_across_channels_and_apps() {
    let (_dir, mut app) = app_in_two_channels();
    let agent_layout = (app.panels.record_visible, app.panels.sandbox_visible);
    app.toggle_side_column();

    app.open_channel_by_id("c2");
    assert!(app.channel_open());
    assert!(
        !app.sandbox_panel_visible(),
        "another channel keeps it hidden"
    );

    // Among the agents the agent's own layout shows, untouched.
    app.show_agents_tab(AgentsTab::Projects);
    assert!(!app.channel_app());
    assert_eq!(
        (app.panels.record_visible, app.panels.sandbox_visible),
        agent_layout
    );
    assert_eq!(app.sandbox_panel_visible(), agent_layout.1);

    // Back in CHANNELS, the channel it was left on is still without it.
    app.show_agents_tab(AgentsTab::Channels);
    assert!(app.channel_app());
    assert!(app.channel_open());
    assert!(!app.sandbox_panel_visible(), "still hidden on coming back");

    app.toggle_side_column();
    assert!(app.sandbox_panel_visible());
}
