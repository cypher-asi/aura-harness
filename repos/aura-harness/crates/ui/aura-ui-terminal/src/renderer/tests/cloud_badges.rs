//! A cloud agent shows its cloud in every list it is in, whatever it is
//! doing: idle, starting, working, waiting for its machine, failed, in
//! plan mode, with its machine asleep or just woken. A cloud member plans
//! first, so plan mode is the state the cloud went missing in.

use super::channels::channels_app;
use super::*;
use crate::events::{AgentSummary, UiCommand};
use crate::host::{PlacementState, PlacementView};

/// What a cloud agent can be doing, as its row is told.
#[derive(Debug, Clone, Copy)]
enum Doing {
    Idle,
    Starting,
    Working,
    Waiting,
    Failed,
    Planning,
    Asleep,
    Reconnecting,
}

const EVERY: [Doing; 8] = [
    Doing::Idle,
    Doing::Starting,
    Doing::Working,
    Doing::Waiting,
    Doing::Failed,
    Doing::Planning,
    Doing::Asleep,
    Doing::Reconnecting,
];

/// `row` as its list is told when the agent does `doing`.
fn doing(row: AgentSummary, doing: Doing) -> AgentSummary {
    match doing {
        Doing::Idle | Doing::Asleep => row,
        Doing::Starting => AgentSummary {
            starting: true,
            ..row
        },
        Doing::Working => AgentSummary {
            running: true,
            ..row
        },
        Doing::Waiting => AgentSummary {
            running: true,
            waiting: true,
            ..row
        },
        Doing::Failed => AgentSummary {
            error: Some("cloud turn failed".to_string()),
            ..row
        },
        Doing::Planning => AgentSummary {
            running: true,
            plan_mode: true,
            ..row
        },
        Doing::Reconnecting => AgentSummary {
            reconnecting: true,
            ..row
        },
    }
}

/// `agent_id` placed in the cloud, its machine asleep when `doing` is.
fn place(app: &mut crate::App, agent_id: &str, doing: Doing) {
    app.process_command(UiCommand::SetPlacement {
        agent_id: agent_id.to_string(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            asleep: matches!(doing, Doing::Asleep),
            ..PlacementState::default()
        },
    });
}

/// The first screen row holding `needle`.
fn row<'a>(rows: &'a [String], needle: &str) -> &'a str {
    rows.iter()
        .find(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
}

#[test]
fn a_cloud_agent_and_its_subagent_show_their_cloud_on_projects_whatever_they_do() {
    for state in EVERY {
        let mut app = crate::App::new();
        let agent = |id: &str, name: &str, depth| AgentSummary {
            id: id.to_string(),
            name: name.to_string(),
            depth,
            ..AgentSummary::default()
        };
        app.process_command(UiCommand::SetAgents(vec![
            agent("lead", "Lead", 0),
            doing(agent("rus", "Rustacean", 0), state),
            doing(agent("sub", "Subtask", 1), state),
            agent("here", "Local", 0),
        ]));
        app.process_command(UiCommand::SetActiveAgent("lead".to_string()));
        place(&mut app, "rus", state);
        place(&mut app, "sub", state);
        let rows = render_rows(&mut app, 140);
        for name in ["Rustacean", "Subtask"] {
            assert!(
                row(&rows, name).contains('☁'),
                "{state:?}: {}",
                row(&rows, name)
            );
        }
        assert!(!row(&rows, "Local").contains('☁'), "a local agent has none");
    }
}

#[test]
fn a_cloud_member_shows_its_cloud_whatever_it_does() {
    for state in EVERY {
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
            doing(
                AgentSummary {
                    id: "r1".to_string(),
                    name: "RUS2".to_string(),
                    definition: Some("rust-engineer".to_string()),
                    code: Some("RUS2".to_string()),
                    title: Some("Why members stall".to_string()),
                    ..AgentSummary::default()
                },
                state,
            ),
        ];
        app.process_command(UiCommand::SetChannels(channels));
        app.open_channel_by_id("c1");
        place(&mut app, "r1", state);
        let rows = render_rows(&mut app, 140);
        let member = row(&rows, "RUS2");
        assert!(member.contains("rust-engineer"), "{state:?}: {member}");
        assert!(member.contains('☁'), "{state:?}: {member}");
    }
}

#[test]
fn a_planning_cloud_agent_shows_its_plan_badge_then_its_cloud() {
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetAgents(vec![doing(
        AgentSummary {
            id: "rus".to_string(),
            name: "Rustacean".to_string(),
            ..AgentSummary::default()
        },
        Doing::Planning,
    )]));
    place(&mut app, "rus", Doing::Planning);
    let buffer = render_buffer(&mut app, 140);
    let at = row_of(&buffer, "Rustacean (P)");
    let colors = test_theme().colors;
    let (plan, _) = find_cell(&buffer, at, "(P)").expect("the plan badge");
    assert_eq!(buffer[(plan, at)].fg, colors.success);
    let cloud = (plan..buffer.area.width)
        .map(|x| &buffer[(x, at)])
        .find(|cell| cell.symbol() == "☁")
        .expect("the cloud after it");
    assert_eq!(cloud.fg, colors.success, "a planning turn is active: lit");
}

#[test]
fn every_cloud_on_projects_sits_in_one_column_whatever_its_name_and_time() {
    let now = aura_core_types::time::now_ms();
    let mut app = crate::App::new();
    let agent = |id: &str, name: &str, depth, ago_ms: Option<u64>| AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        depth,
        last_active_ms: ago_ms.map(|ago| now - ago),
        ..AgentSummary::default()
    };
    app.process_command(UiCommand::SetAgents(vec![
        agent("lead", "Lead", 0, None),
        agent("rus", "Rustacean", 0, Some(5 * 60 * 1000)),
        agent("sub", "Subtask", 1, None),
        agent(
            "long",
            "An agent named far too long for its row",
            0,
            Some(1000),
        ),
    ]));
    app.process_command(UiCommand::SetActiveAgent("lead".to_string()));
    for id in ["rus", "sub", "long"] {
        place(&mut app, id, Doing::Idle);
    }
    let rows = render_rows(&mut app, 140);
    let cloud_at = |name: &str| char_column(row(&rows, name), "☁");
    let column = cloud_at("Rustacean");
    assert_eq!(cloud_at("Subtask"), column, "a subagent's, with no time");
    assert_eq!(cloud_at("An agent"), column, "a long name's");
    let long = row(&rows, "An agent");
    let before_cloud = long[..long.find('☁').unwrap()].trim_end();
    assert!(before_cloud.ends_with('…'), "cut before it: {long}");
    assert!(long.contains("☁   now │"), "{long}");
    let rus = row(&rows, "Rustacean");
    assert!(rus.contains("☁    5m │"), "{rus}");
}

#[test]
fn a_cloud_agents_archive_button_is_where_the_pointer_finds_it_and_the_cloud_stays() {
    use crate::app::HoverTarget;
    use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
    let moved = |column: usize, row: usize| MouseEvent {
        kind: MouseEventKind::Moved,
        column: u16::try_from(column).unwrap(),
        row: u16::try_from(row).unwrap(),
        modifiers: KeyModifiers::empty(),
    };
    let mut app = projects_with_subagent();
    place(&mut app, "rus", Doing::Idle);
    let before = render_rows(&mut app, 140);
    let line = line_with(&before, "Rustacean");
    app.handle_mouse(moved(char_column(&before[line], "Rustacean"), line));
    let hovered = render_rows(&mut app, 140);
    let cloud = char_column(&hovered[line], "☁");
    assert_eq!(cloud, char_column(&before[line], "☁"), "it stays on hover");
    let button = char_column(&hovered[line], crate::Icon::Archive.fallback());
    assert!(button < cloud, "left of the cloud: {}", hovered[line]);
    app.handle_mouse(moved(button, line));
    assert!(
        matches!(app.hover(), Some(HoverTarget::ArchiveAgent(_))),
        "{:?}",
        app.hover()
    );
}

/// The placement the app sends a cloud agent: from the hub's saved
/// placements while the hub is down (`up` false: nothing known of its
/// machine), or from the hub once it is up.
fn placed_by_hub(app: &mut crate::App, agent_id: &str, up: bool) {
    app.process_command(UiCommand::SetPlacement {
        agent_id: agent_id.to_string(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            machine_state: up.then(|| "running".to_string()),
            cloud_ready: up,
            ..PlacementState::default()
        },
    });
}

/// The channels app with `#zode` open, its member `r1` (`RUS2`) a
/// rust-engineer.
fn channel_with_member() -> crate::App {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    let member = |id: &str, code: &str, definition: &str| AgentSummary {
        id: id.to_string(),
        name: code.to_string(),
        definition: Some(definition.to_string()),
        code: Some(code.to_string()),
        ..AgentSummary::default()
    };
    channels[0].members = vec![
        member("co", "CO", "coordinator"),
        member("r1", "RUS2", "rust-engineer"),
    ];
    app.process_command(UiCommand::SetChannels(channels));
    app.open_channel_by_id("c1");
    app
}

/// PROJECTS with `rus` and its subagent `sub`, and the local `here`.
fn projects_with_subagent() -> crate::App {
    let mut app = crate::App::new();
    let agent = |id: &str, name: &str, depth| AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        depth,
        ..AgentSummary::default()
    };
    app.process_command(UiCommand::SetAgents(vec![
        agent("rus", "Rustacean", 0),
        agent("sub", "Subtask", 1),
        agent("here", "Local", 0),
    ]));
    app.process_command(UiCommand::SetActiveAgent("here".to_string()));
    app
}

#[test]
fn saved_cloud_agents_show_their_cloud_with_the_hub_down_and_keep_it_when_it_comes_up() {
    let mut channel = channel_with_member();
    let mut projects = projects_with_subagent();
    for up in [false, true] {
        for id in ["rus", "sub"] {
            placed_by_hub(&mut projects, id, up);
        }
        placed_by_hub(&mut channel, "r1", up);
        let rows = render_rows(&mut projects, 140);
        for name in ["Rustacean", "Subtask"] {
            assert!(
                row(&rows, name).contains('☁'),
                "up {up}: {}",
                row(&rows, name)
            );
        }
        assert!(
            !row(&rows, "Local").contains('☁'),
            "up {up}: not saved, local"
        );
        let rows = render_rows(&mut channel, 140);
        assert!(
            row(&rows, "RUS2").contains('☁'),
            "up {up}: {}",
            row(&rows, "RUS2")
        );
    }
}

/// Whether `doing` is a state the cloud is lit in.
const fn lit(doing: Doing) -> bool {
    matches!(
        doing,
        Doing::Starting | Doing::Working | Doing::Waiting | Doing::Planning | Doing::Reconnecting
    )
}

/// The color of the cloud on the screen row holding `name`.
fn cloud_color(buffer: &ratatui::buffer::Buffer, name: &str) -> Option<ratatui::style::Color> {
    let at = row_of(buffer, name);
    let (from, _) = find_cell(buffer, at, name)?;
    (from..buffer.area.width)
        .map(|x| &buffer[(x, at)])
        .find(|cell| cell.symbol() == "☁")
        .map(|cell| cell.fg)
}

#[test]
fn the_cloud_is_lit_while_its_agent_is_active_on_every_row() {
    let colors = test_theme().colors;
    for state in EVERY {
        let want = if lit(state) {
            colors.success
        } else {
            colors.muted
        };
        // PROJECTS, an agent and its subagent.
        let mut app = crate::App::new();
        let agent = |id: &str, name: &str, depth| AgentSummary {
            id: id.to_string(),
            name: name.to_string(),
            depth,
            ..AgentSummary::default()
        };
        app.process_command(UiCommand::SetAgents(vec![
            agent("lead", "Lead", 0),
            doing(agent("rus", "Rustacean", 0), state),
            doing(agent("sub", "Subtask", 1), state),
        ]));
        app.process_command(UiCommand::SetActiveAgent("lead".to_string()));
        place(&mut app, "rus", state);
        place(&mut app, "sub", state);
        let buffer = render_buffer(&mut app, 140);
        for name in ["Rustacean", "Subtask"] {
            assert_eq!(cloud_color(&buffer, name), Some(want), "{state:?}: {name}");
        }

        // A channel's MEMBERS.
        let mut app = channels_app();
        let mut channels = app.channels().to_vec();
        let member = AgentSummary {
            id: "r1".to_string(),
            name: "RUS2".to_string(),
            definition: Some("rust-engineer".to_string()),
            code: Some("RUS2".to_string()),
            ..AgentSummary::default()
        };
        channels[0].members.push(doing(member, state));
        app.process_command(UiCommand::SetChannels(channels));
        app.open_channel_by_id("c1");
        place(&mut app, "r1", state);
        let buffer = render_buffer(&mut app, 140);
        let color = cloud_color(&buffer, "rust-engineer");
        assert_eq!(color, Some(want), "{state:?}: MEMBERS");
    }
}

#[test]
fn the_cloud_follows_its_agent_live_and_another_users_stays_dim() {
    let colors = test_theme().colors;
    let mut app = crate::App::new();
    let rows = |running| {
        let agent = |id: &str, name: &str| AgentSummary {
            id: id.to_string(),
            name: name.to_string(),
            running,
            ..AgentSummary::default()
        };
        vec![agent("rus", "Rustacean"), agent("far", "Faraway")]
    };
    app.process_command(UiCommand::SetAgents(rows(false)));
    place(&mut app, "rus", Doing::Idle);
    app.process_command(UiCommand::SetPlacement {
        agent_id: "far".to_string(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            owner: Some("Alice".to_string()),
            ..PlacementState::default()
        },
    });
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(
        cloud_color(&buffer, "Rustacean"),
        Some(colors.muted),
        "idle"
    );
    assert_eq!(cloud_color(&buffer, "Faraway"), Some(colors.faint));

    // Its turn starts: the next list lights it, with nothing else told.
    app.process_command(UiCommand::SetAgents(rows(true)));
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(
        cloud_color(&buffer, "Rustacean"),
        Some(colors.success),
        "working"
    );
    assert_eq!(
        cloud_color(&buffer, "Faraway"),
        Some(colors.faint),
        "still dim"
    );

    app.process_command(UiCommand::SetAgents(rows(false)));
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(
        cloud_color(&buffer, "Rustacean"),
        Some(colors.muted),
        "idle again"
    );
}
