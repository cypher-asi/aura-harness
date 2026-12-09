//! The MEMBERS rows: each member's task title beside its code, else its
//! permanent agent, with what it is doing in gray below.

use super::channels::channels_app;
use super::*;

/// Two instances of `rust-engineer`, one on a title and one working
/// without one, and a subagent of the first on its subtask.
fn members_app() -> crate::App {
    use crate::events::{AgentSummary, UiCommand};
    let instance = |id: &str, code: &str, title: Option<&str>, running: bool| AgentSummary {
        id: id.to_string(),
        name: format!("{code}: {}", title.unwrap_or("rust-engineer")),
        definition: Some("rust-engineer".to_string()),
        code: Some(code.to_string()),
        title: title.map(str::to_string),
        running,
        ..AgentSummary::default()
    };
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels[0].members = vec![
        AgentSummary {
            id: "co".to_string(),
            name: "Coordinator".to_string(),
            definition: Some("coordinator".to_string()),
            code: Some("CO".to_string()),
            ..AgentSummary::default()
        },
        instance("r1", "REN3", Some("Fix parser escapes"), false),
        AgentSummary {
            id: "sb".to_string(),
            name: "SB12: Write the escape tests".to_string(),
            code: Some("SB12".to_string()),
            subtitle: Some("Write the escape tests".to_string()),
            depth: 1,
            ..AgentSummary::default()
        },
        instance("r2", "REN4", None, true),
    ];
    app.process_command(UiCommand::SetChannels(channels));
    app.unfold_channel_members();
    app.open_channel_by_id("c1");
    app
}

#[test]
fn test_members_show_their_task_else_their_agent_and_what_each_does_below() {
    let mut app = members_app();
    let rows = render_rows(&mut app, 140);
    let at = |needle: &str| {
        rows.iter()
            .position(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
    };
    let coordinator = at("CO");
    assert!(rows[coordinator].contains("coordinator"));
    assert!(rows[coordinator + 1].contains("Idle"));
    // A member is marked by the dot of an agent row one column in from
    // the border.
    assert!(
        rows[coordinator].contains("│ ●  coordinator"),
        "{}",
        rows[coordinator]
    );

    // An instance with a task is named by it, not by the agent it is of,
    // which its code already says; the row under it doesn't repeat it.
    let first = at("REN3");
    assert!(
        rows[first].contains("Fix parser escapes"),
        "{}",
        rows[first]
    );
    assert!(!rows[first].contains("rust-engineer"), "{}", rows[first]);
    assert!(rows[first + 1].contains("Idle"), "{}", rows[first + 1]);
    // One with no task yet falls back on its agent.
    let second = at("REN4");
    assert!(rows[second].contains("rust-engineer"));
    assert!(
        rows[second + 1].contains("Working…"),
        "{}",
        rows[second + 1]
    );
    // One with subagents shows `▾` over them, unfolded, in place of its
    // dot; one at work shows the spinner.
    assert!(
        rows[first].contains("▾  Fix parser escapes"),
        "{}",
        rows[first]
    );
    assert!(!rows[second].contains('●'), "{}", rows[second]);

    // A subagent nests under its member, named by its subtask, with the
    // line from its member where a member has its dot.
    let subagent = at("SB12");
    assert_eq!(subagent, first + 2);
    assert!(
        rows[subagent].contains("└── Write the escape"),
        "{}",
        rows[subagent]
    );
    assert!(!rows[subagent].contains('●'), "{}", rows[subagent]);
    let column = |row: &str, needle: &str| row.find(needle).map(|x| row[..x].chars().count());
    assert_eq!(
        column(&rows[subagent + 1], "Idle"),
        column(&rows[subagent], "Write the escape"),
        "what it does lines up under the name"
    );
}

#[test]
fn test_the_tree_guides_are_chrome_in_the_faint_gray() {
    let mut app = members_app();
    let buffer = render_buffer(&mut app, 140);
    let (_, elbow) = find_cell(&buffer, row_of(&buffer, "SB12"), "└──").unwrap();
    assert_eq!(elbow.fg, Some(test_theme().colors.faint));
}

/// [`members_app`] with the coordinator's chat on screen, so each member's
/// chat is held off screen as it is in a channel.
fn coordinator_app() -> crate::App {
    let mut app = members_app();
    app.process_command(crate::events::UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    app
}

/// `command` for the chat of `agent`, on screen or not.
fn to(agent: &str, command: crate::events::UiCommand) -> crate::events::UiCommand {
    crate::events::UiCommand::ForAgent {
        agent_id: agent.into(),
        command: Box::new(command),
    }
}

/// A live `name` call `id` with `args`.
fn tool(id: &str, name: &str, args: &str) -> crate::events::UiCommand {
    crate::events::UiCommand::ShowTool(crate::events::ToolData {
        id: id.into(),
        name: name.into(),
        args: args.into(),
    })
}

/// A live `read_file` on `r2`, whose row otherwise says `Working…`.
fn reading_parser(app: &mut crate::App) {
    app.process_command(to(
        "r2",
        tool("t1", "read_file", r#"{"path":"src/parser.rs"}"#),
    ));
}

fn row_with(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
}

/// `r2`'s second row.
fn r2_status(app: &mut crate::App) -> String {
    let rows = render_rows(app, 140);
    rows[row_with(&rows, "REN4") + 1].clone()
}

#[test]
fn a_working_member_names_the_file_it_is_reading() {
    let mut app = coordinator_app();
    // The first time the row is seen it just shows the line, no swipe.
    assert!(r2_status(&mut app).contains("Working…"));
    assert!(app.text_slides().is_empty());

    reading_parser(&mut app);
    let rows = render_rows(&mut app, 140);
    let status = row_with(&rows, "REN4") + 1;
    assert!(rows[status].contains("Read parser.rs"), "{}", rows[status]);
    // The titled member and the idle coordinator keep their rows.
    assert!(rows[row_with(&rows, "REN3")].contains("Fix parser escapes"));
    assert!(rows[row_with(&rows, "REN3") + 1].contains("Idle"));
    assert!(rows[row_with(&rows, "CO") + 1].contains("Idle"));

    let slides = app.text_slides();
    let [slide] = slides else {
        panic!("one swipe: {slides:?}");
    };
    assert_eq!(
        (slide.from.as_str(), slide.to.as_str()),
        ("Working…", "Read parser.rs")
    );
    // It runs where the row's text is drawn.
    assert_eq!(usize::from(slide.y), status);
    let at: String = rows[status].chars().skip(usize::from(slide.x)).collect();
    assert!(at.starts_with("Read parser.rs"), "{at:?}");
    assert!(usize::from(slide.width) >= "Read parser.rs".len());

    app.expire_status_slides();
    assert!(r2_status(&mut app).contains("Read parser.rs"));
    assert!(app.text_slides().is_empty());

    // Between steps the model is at work again.
    app.process_command(to(
        "r2",
        crate::events::UiCommand::CompleteTool {
            id: "t1".into(),
            result: String::new(),
            success: true,
        },
    ));
    assert!(r2_status(&mut app).contains("Thinking"));
}

#[test]
fn a_long_step_stays_until_its_own_short_line_arrives() {
    use crate::events::UiCommand;
    let mut app = coordinator_app();
    let command = "cargo test -p aura-ui-terminal UNIQUE_TAIL_TOKEN -- --exact a_long_step";
    let run = |id: &str, command: &str| {
        to(
            "r2",
            tool(id, "run_command", &format!(r#"{{"command":"{command}"}}"#)),
        )
    };
    let short_line = |step: &str, line: &str| {
        UiCommand::SetNowLine(crate::events::NowLine {
            agent_id: "r2".into(),
            step: step.into(),
            line: line.into(),
        })
    };
    app.process_command(run("t1", command));
    let status = r2_status(&mut app);
    assert!(status.contains("Ran"), "{status}");

    app.process_command(short_line("older", "Running member tests"));
    let status = r2_status(&mut app);
    assert!(status.contains("Ran"), "{status}");
    assert!(!status.contains("Running member tests"), "{status}");

    app.process_command(short_line("t1", "Running member tests"));
    let status = r2_status(&mut app);
    assert!(status.contains("Running member tests"), "{status}");
    assert!(!status.contains("UNIQUE_TAIL_TOKEN"), "{status}");

    // A late answer for a step that has ended stays out of the next one.
    app.process_command(to(
        "r2",
        UiCommand::CompleteTool {
            id: "t1".into(),
            result: String::new(),
            success: true,
        },
    ));
    app.process_command(run("t2", "cargo build --workspace"));
    app.process_command(short_line("t1", "Running member tests again"));
    let status = r2_status(&mut app);
    assert!(status.contains("Ran cargo build"), "{status}");
    assert!(!status.contains("member tests"), "{status}");
}

/// The steps the title model was asked to shorten since the last call,
/// drawing a frame first.
fn asked(
    app: &mut crate::App,
    events: &mut tokio::sync::mpsc::Receiver<crate::events::UiEvent>,
) -> Vec<(String, String, String)> {
    render_rows(app, 140);
    let mut asked = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let crate::events::UiEvent::CondenseNow(condense) = event {
            asked.push((condense.agent_id, condense.step, condense.text));
        }
    }
    asked
}

#[test]
fn a_line_too_wide_for_its_row_is_sent_to_be_shortened_once_the_tool_has_run_a_while() {
    use std::time::Duration;
    let (tx, mut events) = tokio::sync::mpsc::channel(64);
    let mut app = coordinator_app().with_event_sender(tx);
    let long =
        r#"{"command":"cargo test -p aura-ui-terminal --lib renderer::tests::channel_members"}"#;
    app.process_command(to("r2", tool("t1", "run_command", long)));
    // An agent no row shows runs one too.
    app.process_command(to("elsewhere", tool("t9", "run_command", long)));
    assert!(
        asked(&mut app, &mut events).is_empty(),
        "a quick call ends before an answer would come"
    );

    app.age_tools("r2", Duration::from_secs(2));
    app.age_tools("elsewhere", Duration::from_secs(2));
    let sent = asked(&mut app, &mut events);
    let [(agent, step, text)] = &sent[..] else {
        panic!("one long step: {sent:?}");
    };
    assert_eq!((agent.as_str(), step.as_str()), ("r2", "t1"));
    assert_eq!(
        text,
        "Ran cargo test -p aura-ui-terminal --lib renderer::tests::channel_members"
    );
    assert!(asked(&mut app, &mut events).is_empty(), "asked once");

    // A line that fits is already a few words.
    app.process_command(to(
        "r2",
        tool("t2", "read_file", r#"{"path":"src/lexer.rs"}"#),
    ));
    app.age_tools("r2", Duration::from_secs(2));
    assert!(asked(&mut app, &mut events).is_empty());
}

#[test]
fn a_line_is_not_sent_while_its_arguments_still_stream_in() {
    use std::time::Duration;
    let (tx, mut events) = tokio::sync::mpsc::channel(64);
    let mut app = coordinator_app().with_event_sender(tx);
    let long =
        r#"{"command":"cargo test -p aura-ui-terminal --lib renderer::tests::channel_members"}"#;
    let streaming = long.strip_suffix('}').expect("a JSON object");
    app.process_command(to("r2", tool("t1", "run_command", streaming)));
    app.age_tools("r2", Duration::from_secs(2));
    let status = r2_status(&mut app);
    assert!(status.contains("Ran cargo"), "{status}");
    assert!(asked(&mut app, &mut events).is_empty());

    app.process_command(to(
        "r2",
        crate::events::UiCommand::UpdateToolArgs {
            id: "t1".into(),
            args: long.into(),
        },
    ));
    let sent = asked(&mut app, &mut events);
    assert_eq!(sent.len(), 1, "{sent:?}");
}

#[test]
fn the_agent_on_screen_names_its_own_step() {
    use crate::events::UiCommand;
    let mut app = coordinator_app();
    let mut channels = app.channels().to_vec();
    let coordinator = channels[0].members.iter_mut().find(|m| m.id == "co");
    coordinator.expect("co is a member").running = true;
    app.process_command(UiCommand::SetChannels(channels));
    app.process_command(tool("t1", "read_file", r#"{"path":"src/lexer.rs"}"#));
    let rows = render_rows(&mut app, 140);
    let status = &rows[row_with(&rows, "CO") + 1];
    assert!(status.contains("Read lexer.rs"), "{status}");
}

#[test]
fn a_start_steps_clock_changes_its_row_without_a_swipe() {
    use crate::events::{StartStep, UiCommand};
    let mut app = coordinator_app();
    let at = |app: &mut crate::App, percent| {
        let mut channels = app.channels().to_vec();
        let member = channels[0].members.iter_mut().find(|m| m.id == "r2");
        member.expect("r2 is a member").start_step = Some(StartStep {
            title: "Waking".to_string(),
            percent: Some(percent),
            label: "Build".to_string(),
            index: 3,
            total: 9,
            since_ms: aura_core_types::time::now_ms(),
        });
        app.process_command(UiCommand::SetChannels(channels));
    };
    at(&mut app, 40);
    assert!(r2_status(&mut app).contains("40%"));
    at(&mut app, 60);
    assert!(r2_status(&mut app).contains("60%"));
    assert!(app.text_slides().is_empty(), "{:?}", app.text_slides());
}

#[test]
fn a_member_shown_again_starts_still() {
    use crate::app::{PaneTab, SidePanelTab};
    let mut app = coordinator_app();
    reading_parser(&mut app);
    render_rows(&mut app, 140);
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelInfo));
    render_rows(&mut app, 140);
    // It moves on while INFO is up.
    app.process_command(to(
        "r2",
        tool("t2", "read_file", r#"{"path":"src/lexer.rs"}"#),
    ));
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    assert!(r2_status(&mut app).contains("Read lexer.rs"));
    assert!(app.text_slides().is_empty(), "{:?}", app.text_slides());
}

/// The cell `needle` starts at, on the first row with it.
fn cell_at<'a>(buffer: &'a ratatui::buffer::Buffer, needle: &str) -> &'a ratatui::buffer::Cell {
    let y = row_of(buffer, needle);
    let row: String = (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect();
    let x = row[..row.find(needle).unwrap()].chars().count();
    &buffer[(u16::try_from(x).unwrap(), y)]
}

#[test]
fn test_a_members_status_row_is_drawn_in_gray() {
    let mut app = members_app();
    let buffer = render_buffer(&mut app, 140);
    let muted = test_theme().colors.muted;
    assert_eq!(
        cell_at(&buffer, "Working…").fg,
        test_theme().colors.list_secondary
    );
    assert_ne!(cell_at(&buffer, "Fix parser escapes").fg, muted);
}

/// Put `agent_id` in the cloud, placed by `owner` when it is another
/// user's agent.
fn place_in_cloud(app: &mut crate::App, agent_id: &str, owner: Option<&str>) {
    use crate::host::{PlacementState, PlacementView};
    app.process_command(crate::events::UiCommand::SetPlacement {
        agent_id: agent_id.to_string(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            owner: owner.map(str::to_string),
            ..PlacementState::default()
        },
    });
}

#[test]
fn test_a_cloud_member_shows_its_cloud_in_one_column_before_its_code() {
    let mut app = members_app();
    place_in_cloud(&mut app, "r1", None);
    place_in_cloud(&mut app, "r2", Some("Alice"));
    let rows = render_rows(&mut app, 140);
    let row = |needle: &str| {
        rows.iter()
            .find(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
    };
    let own = row("REN3");
    assert!(own.contains("Fix parser"), "{own}");
    assert!(own.contains("☁   REN3 │"), "{own}");
    let foreign = row("REN4");
    // The name is cut to keep the owner, who follows it, in a narrow column.
    assert!(
        foreign.contains("rust-eng") && foreign.contains("…  Alice"),
        "{foreign}"
    );
    assert!(foreign.contains("☁   REN4 │"), "{foreign}");
    assert_eq!(char_column(own, "☁"), char_column(foreign, "☁"));
    let coordinator = row("CO ");
    assert!(!coordinator.contains('☁'), "{coordinator}");
    assert!(!row("SB12").contains('☁'), "a local subagent has no cloud");
}

#[test]
fn test_a_member_in_plan_mode_shows_the_plan_badge_and_keeps_its_cloud() {
    use crate::events::UiCommand;
    use crate::PermissionMode;
    let set_mode = |mode| UiCommand::ForAgent {
        agent_id: "r1".to_string(),
        command: Box::new(UiCommand::SetMode(mode)),
    };
    let mut app = members_app();
    place_in_cloud(&mut app, "r1", None);

    // The member's task starts planning, off screen.
    app.process_command(set_mode(PermissionMode::Plan));
    let rows = render_rows(&mut app, 140);
    let planning = rows.iter().find(|row| row.contains("REN3")).unwrap();
    // A cloud member plans first: its (P) must not hide where it runs.
    assert!(
        planning.contains("Fix parser") && planning.contains("… (P)"),
        "{planning}"
    );
    assert!(planning.contains("☁   REN3"), "{planning}");
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(cell_at(&buffer, "(P)").fg, test_theme().colors.success);

    app.process_command(set_mode(PermissionMode::Agent));
    let rows = render_rows(&mut app, 140);
    let building = rows.iter().find(|row| row.contains("REN3")).unwrap();
    assert!(building.contains("☁   REN3"), "{building}");
    assert_eq!(char_column(building, "☁"), char_column(planning, "☁"));
    assert!(!rows.iter().any(|row| row.contains("(P)")));
}

#[test]
fn test_another_users_cloud_is_dimmer_than_your_own() {
    let mut app = members_app();
    place_in_cloud(&mut app, "r1", None);
    place_in_cloud(&mut app, "r2", Some("Alice"));
    let buffer = render_buffer(&mut app, 140);
    let colors = test_theme().colors;
    let cloud_on = |code: &str| {
        let at = row_of(&buffer, code);
        (0..buffer.area.width)
            .map(|x| &buffer[(x, at)])
            .find(|cell| cell.symbol() == "☁")
            .unwrap_or_else(|| panic!("{code}'s row has a cloud"))
            .fg
    };
    assert_eq!(cloud_on("REN4"), colors.faint);
    assert_eq!(cell_at(&buffer, "Alice").fg, colors.faint, "and its owner");
    assert_eq!(cloud_on("REN3"), colors.muted);
}
