//! Each tab coming back on what it had selected in the last run.

use super::support::*;
use crate::router::*;
use aura_ui_terminal::{AgentsTab, LastSelection, ProjectPick};

fn pick(project: &str, agent: &str) -> ProjectPick {
    ProjectPick {
        project: project.into(),
        agent: agent.into(),
    }
}

fn picks(picks: &[(&str, &str)]) -> LastSelection {
    LastSelection {
        projects: picks.iter().map(|(p, a)| pick(p, a)).collect(),
        ..LastSelection::default()
    }
}

/// `#zode`, coordinated by `kk`, in no project.
fn zode() -> UiCommand {
    UiCommand::SetChannels(vec![aura_ui::events::ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "kk".into(),
        members: vec![AgentSummary {
            id: "kk".into(),
            ..AgentSummary::default()
        }],
        ..aura_ui::events::ChannelSummary::default()
    }])
}

#[test]
fn the_tab_comes_back_on_the_agent_it_was_left_on() {
    let (mut tabs, mut events) = tabs();
    tabs.remember(picks(&[("a1", "a1.1")]));
    start(&mut tabs, ONE, "a1");
    tabs.forward_events();
    assert_eq!(tabs.front().agent(), "a1.1");
    assert!(
        sent(&mut events).contains(&r#"SelectAgent("a1.1")"#.to_string()),
        "the session is asked for its chat"
    );
}

#[test]
fn a_tab_brought_to_the_front_shows_the_agent_it_was_left_on() {
    let (mut tabs, mut events) = tabs_with(&[&["a3"], &["a1", "p2"]]);
    tabs.remember(picks(&[("a3", "a3"), ("p2", "p2")]));
    start(&mut tabs, TWO, "a3");
    tabs.forward_events();
    assert_eq!(shown(&tabs), ["a3", ""]);
    let _ = sent(&mut events);

    tabs.focus(1);
    assert_eq!(sent(&mut events), [r#"SelectAgent("p2")"#]);
    switch(&mut tabs, TWO, "p2");
    tabs.forward_events();
    assert_eq!(shown(&tabs), ["a3", "p2"]);
    assert!(sent(&mut events).is_empty(), "no second switch");
}

#[test]
fn the_tab_the_session_opens_on_brings_back_the_open_channel() {
    let (mut tabs, mut events) = tabs();
    tabs.remember(LastSelection {
        channels_in_front: true,
        channel: Some("c1".into()),
        projects: vec![pick("p2", "p2")],
        ..LastSelection::default()
    });
    tabs.apply(list(ONE, "kk"));
    tabs.apply(zode());
    tabs.apply(UiCommand::SetActiveAgent("kk".into()));
    tabs.forward_events();
    assert_eq!(tabs.front().tui.agents_tab(), AgentsTab::Channels);
    assert!(sent(&mut events).contains(&r#"OpenChannel("c1")"#.to_string()));

    let saved = tabs.last_selection();
    assert!(saved.channels_in_front);
    assert_eq!(saved.channel.as_deref(), Some("c1"));
}

#[test]
fn a_tab_opened_later_does_not_open_the_channel() {
    let (mut tabs, _events) = tabs_with(&[&["a1"], &["p2"]]);
    tabs.remember(LastSelection {
        channels_in_front: true,
        channel: Some("c1".into()),
        projects: Vec::new(),
        ..LastSelection::default()
    });
    tabs.apply(zode());
    tabs.apply(list(ONE, "kk"));
    tabs.apply(UiCommand::SetActiveAgent("kk".into()));
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs.front_index(), 0);
    tabs.focus(1);
    switch(&mut tabs, ONE, "p2");
    assert_eq!(
        tabs.iter()
            .map(|tab| tab.tui.agents_tab())
            .collect::<Vec<_>>(),
        [AgentsTab::Channels, AgentsTab::Projects]
    );
}

#[test]
fn saving_takes_each_project_s_pick_from_the_tab_holding_it() {
    let (mut tabs, _events) = tabs_with(&[&["a1", "p2"], &["a3"]]);
    tabs.remember(picks(&[("p9", "gone"), ("a1", "a1.1")]));
    start(&mut tabs, TWO, "a1");
    tabs.forward_events();
    switch(&mut tabs, TWO, "a1.1");
    tabs.focus(1);
    switch(&mut tabs, TWO, "a3");
    assert_eq!(tabs.front_index(), 1);
    assert_eq!(
        tabs.last_selection().projects,
        [pick("a3", "a3"), pick("a1", "a1.1"), pick("p9", "gone")]
    );
}

#[test]
fn without_a_saved_selection_the_tabs_open_as_they_always_did() {
    let (mut tabs, mut events) = tabs();
    tabs.remember(LastSelection::default());
    start(&mut tabs, ONE, "a1");
    tabs.forward_events();
    assert_eq!(shown(&tabs), ["a1"]);
    assert!(sent(&mut events).is_empty());
}

/// `#c1`, coordinated by `a1`, and `#c2`, coordinated by `p2`: both
/// coordinators are listed under their projects, in the same tab.
fn two_channels() -> UiCommand {
    let channel = |id: &str, coordinator: &str| aura_ui::events::ChannelSummary {
        id: id.into(),
        slug: id.into(),
        coordinator_id: coordinator.into(),
        members: vec![AgentSummary {
            id: coordinator.into(),
            ..AgentSummary::default()
        }],
        ..aura_ui::events::ChannelSummary::default()
    };
    UiCommand::SetChannels(vec![channel("c1", "a1"), channel("c2", "p2")])
}

/// The selection a run left on CHANNELS with `#c1` open, after PROJECTS
/// showed `p2`.
fn left_in_c1() -> LastSelection {
    LastSelection {
        channels_in_front: true,
        channel: Some("c1".into()),
        projects: vec![pick("p2", "p2")],
        ..LastSelection::default()
    }
}

/// The agents the window asked the session for since last asked, in
/// order.
fn asked(events: &mut mpsc::Receiver<UiEvent>) -> Vec<String> {
    std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::FocusAgent(agent) | UiEvent::SelectAgent(agent) => Some(agent),
            _ => None,
        })
        .collect()
}

/// Answer each agent asked for as the session does, in order and each in
/// a batch of its own, noting the agent in front after each. Returns how
/// many of at most `rounds` rounds asked for something.
fn answer(
    tabs: &mut Tabs,
    events: &mut mpsc::Receiver<UiEvent>,
    rounds: usize,
    on_screen: &mut Vec<String>,
) -> usize {
    for round in 0..rounds {
        let agents = asked(events);
        if agents.is_empty() {
            return round;
        }
        for agent in agents {
            switch(tabs, ONE, &agent);
            tabs.forward_events();
            on_screen.push(tabs.front().agent().to_string());
        }
    }
    rounds
}

#[test]
fn a_channel_brought_back_stays_while_the_session_opens() {
    let (mut tabs, mut events) = tabs();
    tabs.remember(left_in_c1());
    // The session lists its agents, then reads the channels before it
    // names the agent it opened on: a frame comes between.
    tabs.apply(list(ONE, "a1"));
    tabs.forward_events();
    let early = asked(&mut events);
    tabs.apply(two_channels());
    tabs.apply(UiCommand::SetActiveAgent("a1".into()));
    tabs.forward_events();

    // What was asked for early is answered first.
    let mut on_screen = Vec::new();
    for agent in &early {
        switch(&mut tabs, ONE, agent);
        tabs.forward_events();
        on_screen.push(tabs.front().agent().to_string());
    }
    let rounds = answer(&mut tabs, &mut events, 8, &mut on_screen);
    assert_eq!(rounds, 0, "the window kept asking: {on_screen:?}");
    assert!(
        early.is_empty(),
        "asked for {early:?} before the session showed its agent"
    );
    assert_eq!(tabs.front().agent(), "a1");
    assert_eq!(tabs.front().tui.agents_tab(), AgentsTab::Channels);
    assert_eq!(
        tabs.front().tui.last_selection().channel.as_deref(),
        Some("c1")
    );
}

#[test]
fn an_answer_to_an_earlier_ask_does_not_take_the_screen() {
    let (mut tabs, mut events) = tabs();
    tabs.remember(left_in_c1());
    tabs.apply(list(ONE, "a1"));
    tabs.apply(two_channels());
    tabs.apply(UiCommand::SetActiveAgent("a1".into()));
    tabs.forward_events();
    assert!(asked(&mut events).is_empty());

    // Asked for `p2`, then for `a1` again before the session answered.
    tabs.forward(0, UiEvent::FocusAgent("p2".into()));
    tabs.forward(0, UiEvent::FocusAgent("a1".into()));
    assert_eq!(asked(&mut events), ["p2", "a1"]);

    switch(&mut tabs, ONE, "p2");
    tabs.forward_events();
    assert_eq!(tabs.front().agent(), "a1", "the earlier answer stays off");
    assert_eq!(tabs.front().tui.agents_tab(), AgentsTab::Channels);
    assert!(asked(&mut events).is_empty(), "nor is it asked for again");

    let mut on_screen = Vec::new();
    switch(&mut tabs, ONE, "a1");
    tabs.forward_events();
    assert_eq!(answer(&mut tabs, &mut events, 8, &mut on_screen), 0);
    assert_eq!(
        tabs.front().tui.last_selection().channel.as_deref(),
        Some("c1")
    );
}

#[test]
fn a_full_session_pipe_keeps_switches_and_input_in_order() {
    let (mut tabs, mut events) = tabs();
    start(&mut tabs, ONE, "a1");
    for _ in 0..events.max_capacity() {
        tabs.send_unrouted(UiEvent::RefreshAgents);
    }
    tabs.forward(0, UiEvent::FocusAgent("p2".into()));
    tabs.forward(0, UiEvent::FocusAgent("a1".into()));
    tabs.forward(0, UiEvent::RefreshAgents);
    for _ in 0..events.max_capacity() {
        assert!(matches!(events.try_recv(), Ok(UiEvent::RefreshAgents)));
    }
    tabs.forward_events();
    assert_eq!(
        sent(&mut events),
        [
            r#"FocusAgent("p2")"#,
            r#"FocusAgent("a1")"#,
            "RefreshAgents"
        ]
    );
    tabs.forward_events();
    assert!(sent(&mut events).is_empty());
}

#[test]
fn revisiting_an_agent_keeps_input_there_until_the_last_answer() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let (mut tabs, mut events) = tabs();
    start(&mut tabs, ONE, "a1");
    // The tab has already switched locally, ending back on a1.
    let picks = ["p2", "a1", "p2", "a1"];
    for agent in picks {
        tabs.forward(0, UiEvent::FocusAgent(agent.into()));
    }
    assert_eq!(asked(&mut events), picks);
    for agent in picks {
        tabs.apply(UiCommand::SetActiveAgent(agent.into()));
        tabs.forward_events();
        assert_eq!(tabs.front().agent(), "a1");
        assert!(asked(&mut events).is_empty());
        let tui = &mut tabs.front_mut().tui;
        for key in [KeyCode::Char('x'), KeyCode::Enter] {
            tui.handle_key(KeyEvent::new(key, KeyModifiers::NONE));
        }
        tabs.forward_events();
        assert!(
            matches!(events.try_recv(), Ok(UiEvent::UserMessage { agent_id, .. }) if agent_id == "a1")
        );
    }
    // The next navigation is the session's own.
    tabs.apply(UiCommand::SetActiveAgent("p2".into()));
    assert_eq!(tabs.front().agent(), "p2");
}

#[test]
fn a_group_made_in_one_tab_shows_in_every_tab_and_is_saved() {
    let (mut tabs, _events) = tabs_with(&[&["a1"], &["p2"]]);
    start(&mut tabs, ONE, "p2");
    tabs.apply(two_channels());
    assert_eq!(tabs.len(), 2);
    let tui = &mut tabs.front_mut().tui;
    let id = tui.add_channel_group().expect("room for a group");
    assert!(tui.rename_channel_group(&id, "companies"));
    assert!(tui.move_channel_to_group("c1", Some(&id)));
    tabs.share_channel_layout();
    let made = tabs.front().tui.channel_groups().to_vec();
    for (index, tab) in tabs.iter().enumerate() {
        assert_eq!(tab.tui.channel_groups(), made.as_slice(), "tab {index}");
    }
    let saved = tabs.last_selection().channel_groups;
    assert_eq!(saved, made);
    assert_eq!(saved[0].name, "companies");
    assert_eq!(saved[0].channels, ["c1"]);
}

#[test]
fn swarms_view_picked_in_one_tab_is_every_tabs_and_is_saved() {
    use aura_ui_terminal::SwarmView;
    let (mut tabs, _events) = tabs_with(&[&["a1"], &["p2"]]);
    start(&mut tabs, ONE, "p2");
    tabs.apply(two_channels());
    tabs.front_mut().tui.set_swarm_view(SwarmView::Graph);
    tabs.share_channel_layout();
    for (index, tab) in tabs.iter().enumerate() {
        assert_eq!(tab.tui.swarm_view(), SwarmView::Graph, "tab {index}");
    }
    assert_eq!(tabs.last_selection().swarm_view, SwarmView::Graph);
}

#[test]
fn a_group_heading_is_renamed_in_place_from_its_menu_and_kept() {
    use crate::router::testing::{cell_of, click, screen};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton};
    let (mut tabs, _events) = tabs_with(&[&["a1"], &["p2"]]);
    start(&mut tabs, ONE, "p2");
    tabs.apply(two_channels());
    let tui = &mut tabs.front_mut().tui;
    tui.select_pane_tab(aura_ui_terminal::PaneTab::Agents(AgentsTab::Channels));
    let id = tui.add_channel_group().expect("room for a group");
    assert!(tui.move_channel_to_group("c2", Some(&id)));
    let at = cell_of(&screen(tui), "NEW GROUP");
    click(tui, MouseButton::Right, at);
    let at = cell_of(&screen(tui), "Rename");
    click(tui, MouseButton::Left, at);
    tui.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    for c in "Clients".chars() {
        tui.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert!(screen(tui).iter().any(|row| row.contains("Clients")));
    tui.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(screen(tui).iter().any(|row| row.contains(&format!(
        "{}  CLIENTS",
        aura_ui::icon::Icon::FoldOpen.hosted()
    ))));
    tabs.share_channel_layout();
    let saved = tabs.last_selection().channel_groups;
    assert_eq!(saved.len(), 1);
    assert_eq!(
        (saved[0].name.as_str(), saved[0].channels.as_slice()),
        ("Clients", ["c2".to_string()].as_slice())
    );
}
