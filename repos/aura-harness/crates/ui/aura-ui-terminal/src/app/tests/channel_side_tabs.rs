//! The open channel's right panel: its five tabs, MEMBERS, QUEUE, TASKS,
//! INFO and HISTORY, in that order, and the tab picked last in a channel,
//! which every channel opens on from then while the app runs.

use super::channel_side_panel::app_in_two_channels;
use super::*;

/// Show `tab` in the side panel as a click on its cell does.
fn pick(app: &mut App, tab: SidePanelTab) {
    app.select_pane_tab(PaneTab::Side(tab));
}

#[test]
fn test_every_channel_tab_is_picked_in_the_bars_order() {
    let (_dir, mut app) = app_in_two_channels();
    let tabs = SidePanelTab::tabs(true);
    assert_eq!(
        tabs,
        [
            SidePanelTab::ChannelMembers,
            SidePanelTab::ChannelQueue,
            SidePanelTab::Tasks,
            SidePanelTab::ChannelInfo,
            SidePanelTab::ChannelHistory,
        ]
    );
    for &tab in tabs.iter().rev() {
        pick(&mut app, tab);
        assert_eq!(app.side_tab(), tab);
    }
    // The agent app's tabs are not the channel's: picking one is refused.
    pick(&mut app, SidePanelTab::Files);
    assert_eq!(app.side_tab(), SidePanelTab::ChannelMembers);
}

#[test]
fn test_a_channel_opens_on_members_until_another_tab_is_picked() {
    let (_dir, mut app) = app_in_two_channels();
    assert_eq!(app.side_tab(), SidePanelTab::ChannelMembers);
    app.open_channel_by_id("c2");
    assert_eq!(app.side_tab(), SidePanelTab::ChannelMembers);
}

#[test]
fn test_the_tab_picked_in_one_channel_shows_in_the_next() {
    let (_dir, mut app) = app_in_two_channels();
    pick(&mut app, SidePanelTab::ChannelQueue);
    app.open_channel_by_id("c2");
    assert_eq!(app.side_tab(), SidePanelTab::ChannelQueue);

    pick(&mut app, SidePanelTab::ChannelInfo);
    app.open_channel_by_id("c1");
    assert_eq!(app.side_tab(), SidePanelTab::ChannelInfo);
}

#[test]
fn test_leaving_channels_gives_back_the_agent_tab_and_coming_back_the_picked_one() {
    let (_dir, mut app) = app_in_two_channels();
    app.show_agents_tab(AgentsTab::Projects);
    pick(&mut app, SidePanelTab::Repo);
    app.show_agents_tab(AgentsTab::Channels);
    pick(&mut app, SidePanelTab::ChannelHistory);

    app.show_agents_tab(AgentsTab::Projects);
    assert!(!app.channel_open());
    assert_eq!(
        app.side_tab(),
        SidePanelTab::Repo,
        "the agent app's tab is back"
    );

    app.show_agents_tab(AgentsTab::Channels);
    assert!(app.channel_open());
    assert_eq!(app.side_tab(), SidePanelTab::ChannelHistory);
}

#[test]
fn test_a_tab_picked_outside_a_channel_leaves_the_channels_pick_alone() {
    let (_dir, mut app) = app_in_two_channels();
    pick(&mut app, SidePanelTab::ChannelQueue);
    app.show_agents_tab(AgentsTab::Projects);
    // TASKS is a channel's tab too, but picked among the agents it is
    // the agent app's.
    for tab in [SidePanelTab::Trace, SidePanelTab::Tasks] {
        pick(&mut app, tab);
        assert_eq!(app.side_tab(), tab);
    }
    app.show_agents_tab(AgentsTab::Channels);
    assert_eq!(app.side_tab(), SidePanelTab::ChannelQueue);
    app.show_agents_tab(AgentsTab::Projects);
    assert_eq!(app.side_tab(), SidePanelTab::Tasks);
}
