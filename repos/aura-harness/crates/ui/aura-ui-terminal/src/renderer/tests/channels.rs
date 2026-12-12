use super::*;
use crate::events::ChannelCommand;

/// An app showing the CHANNELS tab with `#zode`, whose coordinator spawned
/// a worker.
pub(super) fn channels_app() -> crate::App {
    use crate::app::{AgentsTab, PaneTab};
    use crate::events::{AgentSummary, ChannelSummary, UiCommand};
    let member = |id: &str, name: &str, depth: usize| AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        depth,
        ..AgentSummary::default()
    };
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".to_string(),
        slug: "zode".to_string(),
        title: "Zode release".to_string(),
        description: "Ship it".to_string(),
        coordinator_id: "co".to_string(),
        members: vec![member("co", "Coordinator", 0), member("wk", "Worker", 1)],
        ..ChannelSummary::default()
    }]));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    app
}

#[test]
fn test_channels_tab_lists_channels_under_its_search_row() {
    let mut app = channels_app();
    let rows = render_rows(&mut app, 120);
    let row_with = |needle: &str| {
        rows.iter()
            .position(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
    };
    // The channel opened, so the chat's bar names it too, with its title.
    let bar = row_with("Zode release");
    let channel = (0..rows.len())
        .find(|&row| row != bar && rows[row].contains("#  zode"))
        .unwrap_or_else(|| panic!("no #zode row in:\n{}", rows.join("\n")));
    let search = row_with("Search channels");
    assert_eq!(search + 1, channel, "the search row is right over the list");
    // The `#` is the row's icon, under the search row's icon, and the
    // slug its name, where the placeholder starts.
    let column = |row: usize, text: &str| {
        rows[row]
            .find(text)
            .map(|at| rows[row][..at].chars().count())
    };
    assert_eq!(
        column(channel, "#"),
        column(search, "⌕"),
        "{}",
        rows[channel]
    );
    assert_eq!(
        column(channel, "zode"),
        column(search, "Search channels"),
        "{}",
        rows[channel]
    );
    assert!(rows[search].contains('+'), "its + makes a channel");
    // The row is the slug and nothing else: no description.
    assert!(!rows[channel].contains("Ship it"), "{}", rows[channel]);
    assert!(!rows.join("\n").contains("New channel"), "no bottom row");
}

#[test]
fn test_channels_tab_says_when_there_are_none() {
    use crate::app::{AgentsTab, PaneTab};
    let mut app = crate::App::new();
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    let screen = render_rows(&mut app, 120).join("\n");
    assert!(screen.contains("No channels yet."), "{screen}");
    assert!(screen.contains("Search channels"), "{screen}");
}

#[test]
fn test_an_open_channel_keeps_the_list_and_lists_its_members_on_the_right() {
    use crate::events::{ChannelSummary, UiCommand};
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels.push(ChannelSummary {
        id: "c2".to_string(),
        slug: "docs".to_string(),
        ..ChannelSummary::default()
    });
    app.process_command(UiCommand::SetChannels(channels));
    app.open_channel_by_id("c1");
    let rows = render_rows(&mut app, 140);
    let screen = rows.join("\n");
    let at = |needle: &str| {
        rows.iter()
            .enumerate()
            .find_map(|(y, row)| row.find(needle).map(|x| (y, row[..x].chars().count())))
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{screen}"))
    };
    // The left panel is still the list.
    at("#  docs");
    at("Search channels");
    assert!(!screen.contains("‹ #zode"), "{screen}");
    // The members are in the right column, two rows each: the worker, a
    // subagent of no permanent agent, under its parent, and each one's
    // status in gray under its name.
    let coordinator = at("Coordinator");
    let worker = at("subagent");
    assert_eq!(worker.0, coordinator.0 + 2);
    assert!(worker.1 > coordinator.1, "the worker is indented");
    assert!(coordinator.1 > 100, "in the right column: {screen}");
    for (y, x) in [coordinator, worker] {
        let status = &rows[y + 1];
        let at = status.find("Idle").map(|i| status[..i].chars().count());
        assert_eq!(at, Some(x), "the status under the name: {status:?}");
    }
    // Only the channel's own tabs, and none of the agent panels.
    for tab in ["MBR", "INFO", "QUEUE", "TASKS", "HIS"] {
        assert!(screen.contains(tab), "{tab}: {screen}");
    }
    for agent_feature in ["FILES", "PROCESSES", "TRACE", "KERNEL", "POLICIES", "INBOX"] {
        assert!(
            !screen.contains(agent_feature),
            "{agent_feature}:\n{screen}"
        );
    }
    assert!(screen.contains("TERMINAL"), "{screen}");
    assert!(!screen.contains("GRAPH"), "{screen}");
}

/// `channels_app` with `#zode` open on its INFO tab, `#zode` working in
/// `project` when given.
pub(super) fn channel_info_app(project: Option<crate::events::ChannelProjectView>) -> crate::App {
    use crate::app::{PaneTab, SidePanelTab};
    use crate::events::UiCommand;
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels[0].project = project;
    app.process_command(UiCommand::SetChannels(channels));
    app.open_channel_by_id("c1");
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelInfo));
    assert_eq!(app.side_tab(), SidePanelTab::ChannelInfo);
    app
}

/// The first of `rows` containing `needle` right of the left panel,
/// whose tab bar may say `PROJECTS` or `CHANNELS`.
pub(super) fn info_row(rows: &[String], needle: &str) -> usize {
    let past_left = |row: &String| {
        row.split_once("│ │")
            .map_or(row.clone(), |(_, rest)| rest.to_string())
    };
    rows.iter()
        .position(|row| past_left(row).contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
}

/// `channels_app` listing projects `alpha` and `beta`.
fn channels_app_with_projects() -> crate::App {
    use crate::events::{ProjectSummary, UiCommand};
    let project = |id: &str, name: &str| ProjectSummary {
        id: id.to_string(),
        name: name.to_string(),
        folder: format!("/src/{name}"),
        ..ProjectSummary::default()
    };
    let mut app = channels_app();
    app.process_command(UiCommand::SetProjects(vec![
        project("p1", "alpha"),
        project("p2", "beta"),
    ]));
    app
}

#[test]
fn test_the_new_channel_form_draws_the_project_chooser() {
    let mut app = channels_app_with_projects();
    app.start_new_channel();
    let rows = render_rows(&mut app, 140);
    let screen = rows.join("\n");
    assert!(screen.contains("┌ NEW CHANNEL ─"), "{screen}");
    let label = info_row(&rows, "Folder");
    let chooser = info_row(&rows, "‹ Choose a folder ›");
    assert!(label < chooser, "{label} {chooser}");
    let repo = info_row(&rows, "‹ None ›");
    assert!(chooser < repo, "{chooser} {repo}");
    let placement = info_row(&rows, "‹ In the cloud ›");
    assert!(repo < placement, "{repo} {placement}");
    assert!(
        rows[placement + 1].contains("on a cloud machine of its own"),
        "{}",
        rows[placement + 1]
    );
    for hint in ["agents work in", "choose project", "Ctrl+Enter", "Esc"] {
        assert!(!screen.contains(hint), "no hints, {hint}:\n{screen}");
    }
}

#[test]
fn test_the_form_shows_a_chosen_project_and_its_folder() {
    use crossterm::event::{KeyCode, KeyEvent};
    let mut app = channels_app_with_projects();
    app.start_new_channel();
    for _ in 0..3 {
        app.handle_key(KeyEvent::from(KeyCode::Tab));
    }
    app.handle_key(KeyEvent::from(KeyCode::Right));
    let rows = render_rows(&mut app, 140);
    let chooser = info_row(&rows, "‹ alpha ›");
    assert!(rows[chooser - 1].contains("› Folder"), "focused");
    assert!(
        rows[chooser + 1].contains("/src/alpha"),
        "{}",
        rows[chooser + 1]
    );
}

#[test]
fn test_the_edit_form_is_titled_by_the_slug_and_shows_the_channels_project() {
    use crate::events::ChannelProjectView;
    let mut app = channel_info_app(Some(ChannelProjectView {
        id: "p9".to_string(),
        name: "zodeproj".to_string(),
        folder: "/src/zodeproj".to_string(),
        github: None,
    }));
    app.start_edit_channel("c1");
    let rows = render_rows(&mut app, 140);
    let screen = rows.join("\n");
    assert!(screen.contains("┌ EDIT #zode ─"), "{screen}");
    assert!(!screen.contains("NEW CHANNEL"), "{screen}");
    assert!(screen.contains("‹ zodeproj ›"), "{screen}");
    assert!(
        !screen.contains(crate::app::channel_form::SLUG_HINT),
        "{screen}"
    );
}

#[test]
fn test_channels_with_nothing_open_say_so_and_hide_the_right_column() {
    use crate::app::{AgentsTab, PaneTab};
    let mut app = crate::App::new();
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(
        screen.contains("Start one with the + in the search row"),
        "{screen}"
    );
    for agent_feature in ["FILES", "KERNEL", "TERMINAL", "GRAPH"] {
        assert!(
            !screen.contains(agent_feature),
            "{agent_feature}:\n{screen}"
        );
    }
}

#[test]
fn test_agents_app_without_an_instance_says_so_and_hides_the_right_column() {
    use crate::app::{AgentsTab, PaneTab};
    use crate::events::{AgentDefinitionSummary, UiCommand};
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        AgentDefinitionSummary {
            name: "explorer".to_string(),
            description: "Reads code".to_string(),
            abbreviation: None,
            programmed: None,
        },
    ]));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Roster));
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(screen.contains("No explorer agent has run yet"), "{screen}");
    for agent_feature in ["FILES", "KERNEL", "GRAPH"] {
        assert!(
            !screen.contains(agent_feature),
            "{agent_feature}:\n{screen}"
        );
    }
}

/// [`channels_app`] with the chat on `active` and `#zode` open.
fn channel_chat_app(active: &str) -> crate::App {
    use crate::events::UiCommand;
    let mut app = channels_app();
    app.process_command(UiCommand::SetActiveAgent(active.to_string()));
    app.open_channel_by_id("c1");
    app
}

#[test]
fn channel_posts_render_between_history_messages_by_time() {
    use crate::components::MessageRole;
    use crate::events::{ChannelPostAuthor, ChannelPostView, MessageData, UiCommand};

    let mut app = channel_chat_app("co");
    let at = |role, text: &str, ms| MessageData {
        timestamp_ms: Some(ms),
        ..MessageData::new(role, text)
    };
    app.process_command(UiCommand::LoadConversation(vec![
        at(MessageRole::User, "kickoff question", 1000),
        at(MessageRole::Assistant, "coordinator answer", 3000),
    ]));
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![ChannelPostView {
            seq: 2,
            author: ChannelPostAuthor::Agent {
                id: "wk".to_string(),
                code: Some("RE36".to_string()),
                name: "Worker".to_string(),
            },
            text: "zebra crossing report".to_string(),
            reply_to: Some(1),
            at_ms: 2000,
            ..ChannelPostView::default()
        }],
    }));

    let rows = render_rows(&mut app, 120);
    let screen = rows.join("\n");
    let row_with = |needle: &str| {
        rows.iter()
            .position(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{screen}"))
    };
    let first = row_with("kickoff question");
    let post = row_with("zebra crossing report");
    let second = row_with("coordinator answer");
    assert!(
        first < post && post < second,
        "{first} {post} {second}:\n{screen}"
    );
    // The label sits above the post's text, after the first message.
    let label = (first + 1..post)
        .rev()
        .find(|&y| rows[y].contains("RE36"))
        .unwrap_or_else(|| panic!("no RE36 label above the post:\n{screen}"));
    assert!(rows[label].contains('↩'), "{}", rows[label]);
}

#[test]
fn a_runner_answer_for_the_coordinator_shows_in_the_channel_chat() {
    use crate::components::MessageRole;
    use crate::events::{MessageData, UiCommand};
    let mut app = channel_chat_app("co");
    let for_co = |command| UiCommand::ForAgent {
        agent_id: "co".into(),
        command: Box::new(command),
    };
    app.process_command(for_co(UiCommand::ShowMessage(MessageData::new(
        MessageRole::System,
        "Merge runner of #zode: Requested: local; effective: local; handoff: confirmed",
    ))));
    app.process_command(for_co(UiCommand::ShowWarning(
        "Merge runner of #zode: Requested: cloud; effective: local; handoff: not completed".into(),
    )));
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(screen.contains("handoff: confirmed"), "status:\n{screen}");
    assert!(
        screen.contains("warning: Merge runner"),
        "warning:\n{screen}"
    );
}

#[test]
fn channel_chat_header_shows_its_tabs_without_a_channel_tag() {
    use crate::app::ChatTab;
    use crossterm::event::MouseButton;
    let mut app = channel_chat_app("co");
    let rows = render_rows(&mut app, 140);
    let screen = rows.join("\n");
    // The chat bar: CHAT and TERMINAL from its left border, the channel's
    // title in the info cell, and no `#ZODE` tag before the tabs.
    let bar = rows
        .iter()
        .find(|row| row.contains("Zode release") && row.contains("TERMINAL"))
        .unwrap_or_else(|| panic!("no chat bar with the channel's title:\n{screen}"));
    assert!(!bar.contains("#ZODE"), "{bar}");
    let tabs = app.areas.chat_tabs.expect("the chat bar's tabs");
    let after_border: String = bar.chars().skip(usize::from(tabs.x) + 1).collect();
    assert!(after_border.trim_start().starts_with("CHAT"), "{bar}");
    assert!(!bar.contains("LOG"), "{bar}");
    assert!(screen.contains("Message #zode"), "{screen}");

    let row = rows
        .iter()
        .position(|text| std::ptr::eq(text.as_str(), bar.as_str()))
        .unwrap();
    let column = bar.find("TERMINAL").unwrap();
    let column = bar[..column].chars().count();
    mouse_at(
        &mut app,
        crossterm::event::MouseEventKind::Down(MouseButton::Left),
        (u16::try_from(column).unwrap(), u16::try_from(row).unwrap()),
    );
    assert_eq!(app.chat_tab(), ChatTab::Terminal);

    // Back among the agents, the tabs come back.
    app.select_pane_tab(crate::app::PaneTab::Agents(crate::app::AgentsTab::Projects));
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(
        screen.contains("TERMINAL") || screen.contains("TRM"),
        "{screen}"
    );
}

#[test]
fn a_leading_plan_command_is_drawn_in_the_accent() {
    let theme = test_theme();
    let accent = theme.colors.success;
    let spans = super::super::input::chat_spans("/plan add @src/a.rs", &theme, &[]);
    assert_eq!(spans[0].content, "/plan");
    assert_eq!(spans[0].style.fg, Some(accent));
    assert!(!spans[0].style.add_modifier.contains(Modifier::BOLD));
    assert!(spans[1..].iter().all(|s| s.style.fg != Some(accent)));
    assert!(spans
        .iter()
        .any(|s| s.content == "@src/a.rs" && s.style.add_modifier.contains(Modifier::UNDERLINED)));

    for plain in ["/planner", "/pla", "src/plan", "/build x /plan"] {
        let spans = super::super::input::chat_spans(plain, &theme, &[]);
        assert!(spans.iter().all(|s| s.style.fg != Some(accent)), "{plain}");
    }

    // Anywhere in the draft, each `/plan` word takes the accent.
    let spans = super::super::input::chat_spans("fix it /plan then /PLAN", &theme, &[]);
    let lit: Vec<&str> = spans
        .iter()
        .filter(|s| s.style.fg == Some(accent))
        .map(|s| s.content.as_ref())
        .collect();
    assert_eq!(lit, ["/plan", "/PLAN"]);

    // On screen, the typed `/plan` takes the accent.
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = crate::App::new();
    for c in "fix it /plan".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::empty()));
    }
    let buffer = render_buffer(&mut app, 120);
    let row = row_of(&buffer, "fix it /plan");
    let (_, slash) = find_cell(&buffer, row, "/plan").unwrap();
    assert_eq!(slash.fg, Some(accent));
}

#[test]
fn test_a_channel_groups_heading_ends_in_its_channel_count_folded_or_not() {
    use crate::events::{ChannelSummary, UiCommand};
    let mut app = channels_app();
    let channel = |id: &str| ChannelSummary {
        id: id.to_string(),
        slug: id.to_string(),
        coordinator_id: format!("co-{id}"),
        ..ChannelSummary::default()
    };
    let channels = ["zode", "acme", "globex", "solo"].map(channel).to_vec();
    app.process_command(UiCommand::SetChannels(channels));
    let id = app.add_channel_group().expect("room for a group");
    assert!(app.rename_channel_group(&id, "companies"));
    for member in ["acme", "globex"] {
        assert!(app.move_channel_to_group(member, Some(&id)));
    }
    let heading = |app: &mut crate::App| {
        let rows = render_rows(app, 120);
        let row = rows.iter().find(|row| row.contains("COMPANIES")).cloned();
        let row = row.unwrap_or_else(|| panic!("no group in:\n{}", rows.join("\n")));
        let from = &row[row.find("COMPANIES").unwrap_or(0)..];
        from.split('│').next().unwrap_or("").trim_end().to_string()
    };
    assert!(heading(&mut app).ends_with(" 2"), "{:?}", heading(&mut app));
    app.toggle_channel_group(&id);
    assert!(
        heading(&mut app).ends_with(" 2"),
        "folded, it says what it hides"
    );
}
