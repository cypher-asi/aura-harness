use super::*;

#[test]
fn a_failed_switch_goes_back_to_the_agent_the_session_kept() {
    let (mut app, mut rx) = app_with_agents();
    app.handle_command("/agent 2");
    let _ = rx.try_recv();
    assert_eq!(app.active_agent_id(), "bb");

    app.process_command(UiCommand::SwitchFailed("bb".into()));
    assert_eq!(app.active_agent_id(), "aa");
    assert!(!app.chat_loading());

    // bb's history was never loaded, so it is asked for again.
    app.handle_command("/agent 2");
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(id)) if id == "bb"));
}

#[test]
fn chat_ready_ends_the_wait_for_a_live_chat() {
    let (mut app, mut rx) = app_with_agents();
    app.handle_command("/agent 2");
    let _ = rx.try_recv();
    app.process_command(UiCommand::SetActiveAgent("bb".into()));
    assert!(app.chat_loading());

    app.process_command(UiCommand::ForAgent {
        agent_id: "bb".into(),
        command: Box::new(UiCommand::ChatReady),
    });
    assert!(!app.chat_loading());
    assert!(
        app.chat_fading().is_none(),
        "a quick answer shows it at once"
    );
}

#[test]
fn an_unlisted_agent_waits_for_the_session() {
    let (mut app, mut rx) = app_with_agents();
    app.request_agent_switch("elsewhere".into());
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(id)) if id == "elsewhere"));
    assert_eq!(app.active_agent_id(), "aa");
    assert!(!app.chat_loading());
}

#[test]
fn a_loading_chat_draws_no_welcome_and_says_it_loads_after_a_moment() {
    let (mut app, mut rx) = app_with_agents();
    app.handle_command("/agent 2");
    let _ = rx.try_recv();

    let text = drawn_text(&mut app);
    assert!(!text.contains("Type a message"), "{text}");
    assert!(!text.contains("Loading"), "a quick load says nothing");

    app.switching.chat_loading_since =
        Instant::now().checked_sub(super::super::run_log::LOADING_DELAY);
    let text = drawn_text(&mut app);
    assert!(text.contains(crate::app::LOADING), "{text}");

    load_chat_of(&mut app, "bb", "bb's history");
    let text = drawn_text(&mut app);
    assert!(text.contains("bb's history"), "{text}");
}

#[test]
fn test_agents_tabs_put_channels_first_and_open_on_projects() {
    let labels = AgentsTab::ALL.map(AgentsTab::label);
    assert_eq!(
        labels,
        [
            "CHANNELS",
            "PROJECTS",
            "AGENTS",
            "BENCH",
            "ARCHIVE",
            "INTEGRATIONS",
            "WORKFLOWS"
        ]
    );
    assert_eq!(App::new().agents_tab(), AgentsTab::Projects);
}

#[test]
fn test_coming_to_channels_opens_one_and_leaving_the_tab_closes_it() {
    let (mut app, mut rx) = app_with_channel();

    app.handle_key(key(KeyCode::Enter));
    assert!(app.channel_open());
    assert!(rx.try_recv().is_err(), "an empty input sends nothing");
    assert_eq!(app.agents_tab(), AgentsTab::Channels, "the list stays");

    // Esc and Backspace leave the channel open: the tab is how to leave.
    app.handle_key(key(KeyCode::Esc));
    app.handle_key(key(KeyCode::Backspace));
    assert!(app.channel_open());

    app.show_agents_tab(AgentsTab::Projects);
    assert!(!app.channel_open());
    assert!(matches!(rx.try_recv(), Ok(UiEvent::CloseChannel)));
    assert!(
        rx.try_recv().is_err(),
        "the coordinator was on screen before"
    );

    // Coming back opens the channel it was left on.
    app.show_agents_tab(AgentsTab::Channels);
    assert!(app.channel_open());
    assert!(matches!(rx.try_recv(), Ok(UiEvent::OpenChannel(id)) if id == "c1"));
}

/// The app with `#zode` listed, coordinated by `bb`, so `aa`, on screen,
/// is not a member; the agents panel on PROJECTS.
fn app_with_others_channel() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app_with_agents();
    app.process_command(UiCommand::SetChannels(vec![zode("bb")]));
    (app, rx)
}

#[test]
fn test_leaving_channels_gives_back_the_agent_there_was_before() {
    let (mut app, mut rx) = app_with_others_channel();
    app.show_agents_tab(AgentsTab::Channels);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(id)) if id == "bb"));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::OpenChannel(_))));
    // The session confirms the coordinator on screen.
    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    assert!(app.channel_open());

    app.show_agents_tab(AgentsTab::Projects);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::CloseChannel)));
    assert!(
        matches!(
            rx.try_recv(),
            Ok(UiEvent::SelectAgent(id) | UiEvent::FocusAgent(id)) if id == "aa"
        ),
        "aa, on screen before the channel, comes back"
    );
}

#[test]
fn test_opening_a_channel_shows_its_coordinator_at_once_not_the_agent_before() {
    let (mut app, mut rx) = app_with_others_channel();
    load_chat_of(&mut app, "aa", "aa's history");
    assert!(app.messages().iter().any(|m| m.content() == "aa's history"));

    app.show_agents_tab(AgentsTab::Channels);
    // Asked for before the channel, so the session has it active by then
    // and does not load it twice.
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(id)) if id == "bb"));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::OpenChannel(id)) if id == "c1"));
    assert_eq!(app.active_agent_id(), "bb", "before the session answers");
    assert!(app.chat_loading(), "waits blank for its history");
    let text = drawn_text(&mut app);
    assert!(!text.contains("aa's history"), "{text}");

    // An answer the session gave for aa before it got the request is old.
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    assert_eq!(app.active_agent_id(), "bb");
    assert!(app.channel_open());

    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    load_chat_of(&mut app, "bb", "coordinator history");
    assert!(!app.chat_loading());
    assert!(drawn_text(&mut app).contains("coordinator history"));
}

#[test]
fn test_reopening_a_channel_shows_the_coordinators_held_chat_at_once() {
    let (mut app, mut rx) = app_with_others_channel();
    app.show_agents_tab(AgentsTab::Channels);
    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    load_chat_of(&mut app, "bb", "coordinator history");
    app.show_agents_tab(AgentsTab::Projects);
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    while rx.try_recv().is_ok() {}

    app.show_agents_tab(AgentsTab::Channels);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::FocusAgent(id)) if id == "bb"));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::OpenChannel(id)) if id == "c1"));
    assert!(!app.chat_loading(), "the held chat needs no reload");
    assert!(drawn_text(&mut app).contains("coordinator history"));
}

#[test]
fn test_a_non_member_on_screen_takes_the_user_back_to_projects() {
    let (mut app, mut rx) = app_with_others_channel();
    app.show_agents_tab(AgentsTab::Channels);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(_))));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::OpenChannel(_))));
    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    assert!(app.channel_open());

    // Once the coordinator came, another agent put on screen is the user
    // going to it.
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    assert!(!app.channel_open());
    assert_eq!(app.agents_tab(), AgentsTab::Projects);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::CloseChannel)));
    assert!(rx.try_recv().is_err(), "nothing is asked for in its place");
}

/// [`app_with_others_channel`] come to its channel from a layout of the
/// user's own: Record shown, the side panel hidden and not maximized, on
/// TRACE.
fn channel_over_own_layout() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app_with_others_channel();
    app.panels.record_visible = true;
    app.panels.side_expanded = false;
    app.panels.sandbox_visible = false;
    app.side.tab = SidePanelTab::Trace;
    app.show_agents_tab(AgentsTab::Channels);
    assert!(app.channel_open());
    (app, rx)
}

#[test]
fn test_an_open_channel_fills_the_right_column_with_its_tabs() {
    let (app, _rx) = channel_over_own_layout();
    assert!(!app.record_panel_visible(), "no Kernel panel in a channel");
    assert!(
        app.sandbox_panel_visible(),
        "shown though the agent's side panel is hidden"
    );
    assert!(app.side_maximized());
    assert_eq!(app.side_tab(), SidePanelTab::ChannelMembers);
    assert_eq!(
        SidePanelTab::tabs(true),
        [
            SidePanelTab::ChannelMembers,
            SidePanelTab::ChannelInfo,
            SidePanelTab::ChannelQueue,
            SidePanelTab::Tasks,
            SidePanelTab::ChannelHistory,
        ]
    );
}

#[test]
fn test_an_open_channel_keeps_the_agent_panels_away_and_gives_back_the_users() {
    let (mut app, _rx) = channel_over_own_layout();
    // The agent panels stay away, and the user's flags are untouched.
    for command in ["/kernel", "/files", "/inbox", "/members", "/policies"] {
        app.handle_command(command);
        assert!(!app.record_panel_visible(), "{command}");
        assert!(app.sandbox_panel_visible(), "{command}");
    }
    app.toggle_side_expanded();
    app.show_side_tab(SidePanelTab::Trace);
    assert_eq!(app.side_tab(), SidePanelTab::ChannelMembers);
    assert!(
        (
            app.panels.record_visible,
            app.panels.sandbox_visible,
            app.panels.side_expanded
        ) == (true, false, false),
        "the user's flags are untouched"
    );

    // TASKS is the agent app's tab too, yet leaving from it gives back
    // the tab there was before the channel.
    app.show_side_tab(SidePanelTab::Tasks);
    assert_eq!(app.side_tab(), SidePanelTab::Tasks);
    app.show_agents_tab(AgentsTab::Projects);
    assert!(!app.channel_open());
    assert!(app.record_panel_visible());
    assert!(!app.sandbox_panel_visible());
    assert!(!app.side_expanded());
    assert!(!app.side_maximized());
    assert_eq!(app.side_tab(), SidePanelTab::Trace);
}

#[test]
fn test_a_channel_dropped_from_the_list_gives_back_the_side_tab() {
    let (mut app, _rx) = app_with_others_channel();
    app.side.tab = SidePanelTab::Tasks;
    app.show_agents_tab(AgentsTab::Channels);
    assert_eq!(app.side_tab(), SidePanelTab::ChannelMembers);

    app.process_command(UiCommand::SetChannels(Vec::new()));
    assert!(!app.channel_open());
    assert_eq!(app.side_tab(), SidePanelTab::Tasks);
    assert_eq!(app.agents_tab(), AgentsTab::Channels);
    assert!(
        !app.sandbox_panel_visible(),
        "nothing to show beside the list"
    );
}

#[test]
fn test_channel_side_tabs_are_listed_and_reached_only_in_a_channel() {
    let channel_tabs = [
        SidePanelTab::ChannelMembers,
        SidePanelTab::ChannelInfo,
        SidePanelTab::ChannelQueue,
        SidePanelTab::ChannelHistory,
    ];
    for tab in channel_tabs {
        assert!(!SidePanelTab::tabs(false).contains(&tab));
        assert!(SidePanelTab::tabs(true).contains(&tab));
    }

    let mut app = App::new();
    app.show_side_tab(SidePanelTab::Trace);
    for tab in channel_tabs {
        app.show_side_tab(tab);
    }
    assert_eq!(app.side_tab(), SidePanelTab::Trace, "no channel is open");
}

#[test]
fn test_a_channel_runs_commands_and_keeps_the_other_chat_tabs_away() {
    let (mut app, mut rx) = app_with_channel();
    assert_eq!(app.chat_tab(), ChatTab::Chat);
    let tabs: Vec<_> = app
        .chat_tab_layout(80)
        .cells
        .iter()
        .map(|cell| cell.tab)
        .collect();
    assert_eq!(tabs, [ChatTab::Chat, ChatTab::Terminal, ChatTab::Swarm]);

    app.handle_key(KeyEvent::new(KeyCode::Char('$'), KeyModifiers::empty()));
    assert_eq!(app.chat_tab(), ChatTab::Terminal);
    while rx.try_recv().is_ok() {}
    submit(&mut app, "echo hi");
    let command = std::iter::from_fn(|| rx.try_recv().ok()).find_map(|event| match event {
        UiEvent::RunCommand { command, .. } => Some(command),
        _ => None,
    });
    assert_eq!(command.as_deref(), Some("echo hi"));

    for tab in [ChatTab::Graph, ChatTab::Time, ChatTab::Log] {
        app.show_chat_tab(tab);
        assert_eq!(app.chat_tab(), ChatTab::Terminal, "{tab:?} stays away");
        app.restore_chat_tab(tab);
        assert_eq!(app.chat_tab(), ChatTab::Terminal, "{tab:?} put back");
    }
    app.show_chat_tab(ChatTab::Chat);
    app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
    assert_eq!(app.chat_tab(), ChatTab::Terminal);
    app.handle_command("/log");
    assert_eq!(app.chat_tab(), ChatTab::Terminal);

    let (_dir, mut member) = app_in_channel("re");
    assert!(member.member_chat().is_some());
    member.show_chat_tab(ChatTab::Terminal);
    assert_eq!(member.chat_tab(), ChatTab::Terminal);
    member.show_chat_tab(ChatTab::Graph);
    assert_eq!(member.chat_tab(), ChatTab::Terminal);

    // Back among the agents the other tabs come back.
    app.show_agents_tab(AgentsTab::Projects);
    app.show_chat_tab(ChatTab::Graph);
    assert_eq!(app.chat_tab(), ChatTab::Graph);
    assert_eq!(app.chat_tab_layout(80).cells.len(), ChatTab::ALL.len());
}

#[test]
fn test_opening_a_channel_puts_the_chat_on_chat() {
    let (mut app, _rx) = app_with_agents();
    app.show_chat_tab(ChatTab::Terminal);
    app.process_command(UiCommand::SetChannels(vec![
        crate::events::ChannelSummary {
            id: "c1".to_string(),
            slug: "zode".to_string(),
            coordinator_id: "aa".to_string(),
            members: vec![agent("aa", "Coordinator")],
            ..crate::events::ChannelSummary::default()
        },
    ]));
    app.show_agents_tab(AgentsTab::Channels);
    assert_eq!(
        app.chat_tab(),
        ChatTab::Chat,
        "opening a channel starts on CHAT"
    );
}

#[test]
fn test_channels_with_nothing_open_hide_the_right_column_and_refuse_to_send() {
    let (mut app, mut rx) = app_with_agents();
    app.show_agents_tab(AgentsTab::Channels);
    assert_eq!(app.agents_tab(), AgentsTab::Channels);
    assert!(app.app_empty(), "no channel to open");
    assert!(!app.record_panel_visible());
    assert!(!app.sandbox_panel_visible());
    assert_eq!(app.app_placeholder().as_deref(), Some("Pick a channel"));

    app.input.text = "hello".to_string();
    app.input.cursor_pos = app.input.text.len();
    app.submit_input();
    assert_eq!(app.input(), "hello", "the draft is kept");
    assert!(rx.try_recv().is_err(), "nothing is sent");
    assert!(app
        .notifications
        .current()
        .is_some_and(|(text, _)| text.contains("Pick a channel")));

    // The first channel listed opens as it comes.
    app.process_command(UiCommand::SetChannels(vec![
        crate::events::ChannelSummary {
            id: "c1".to_string(),
            slug: "zode".to_string(),
            coordinator_id: "aa".to_string(),
            members: vec![agent("aa", "Coordinator")],
            ..crate::events::ChannelSummary::default()
        },
    ]));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::OpenChannel(id)) if id == "c1"));
    assert_eq!(app.app_placeholder().as_deref(), Some("Message #zode"));
    assert!(app.sandbox_panel_visible());
}
