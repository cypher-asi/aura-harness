//! The count of a channel's agents at work at the right end of its
//! CHANNELS row, and the card of them the pointer on it opens.

use super::*;
use crate::app::{AgentsTab, HoverTarget, PaneTab};
use crate::events::{AgentSummary, ChannelSummary, UiCommand};
use crate::host::{PlacementState, PlacementView};
use crate::workspace::WorkspaceView;
use crossterm::event::MouseEventKind;

const WIDTH: u16 = 140;

fn member(id: &str, code: &str, title: &str, running: bool) -> AgentSummary {
    let home = dirs::home_dir().unwrap_or_else(|| "/home/user".into());
    AgentSummary {
        id: id.into(),
        name: format!("{code}: {title}"),
        code: Some(code.into()),
        title: Some(title.into()),
        running,
        workspace: Some(WorkspaceView {
            repo: Some("cypher-asi/aura-harness".into()),
            branch: Some(format!("aura/{id}-branch")),
            folder: Some(home.join("code/aura-harness").display().to_string()),
        }),
        ..AgentSummary::default()
    }
}

/// `#zode` with its coordinator and three members, those `running` says
/// at work, and `#docs`, idle.
fn channels(running: [bool; 3]) -> Vec<ChannelSummary> {
    let coordinator = AgentSummary {
        id: "co".into(),
        name: "Coordinator".into(),
        ..AgentSummary::default()
    };
    vec![
        ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            coordinator_id: "co".into(),
            members: vec![
                coordinator,
                member("a1", "RUS431", "VM login token issue", running[0]),
                member("a2", "RUS429", "Open chats by name", running[1]),
                member("a3", "RUS422", "HISTORY flash", running[2]),
            ],
            ..ChannelSummary::default()
        },
        ChannelSummary {
            id: "c2".into(),
            slug: "docs".into(),
            coordinator_id: "dc".into(),
            ..ChannelSummary::default()
        },
    ]
}

fn app(running: [bool; 3]) -> crate::App {
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetChannels(channels(running)));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    app
}

/// The row of the list naming `slug`, as drawn inside the list's rows.
fn row_of_slug(app: &crate::App, rows: &[String], slug: &str) -> usize {
    let area = app.channel_rows_area().expect("the list was drawn");
    let (left, right) = (usize::from(area.x), usize::from(area.x + area.width));
    (usize::from(area.y)..usize::from(area.y + area.height))
        .find(|&y| {
            let row: String = rows[y].chars().skip(left).take(right - left).collect();
            row.split_whitespace().any(|word| word == slug)
        })
        .unwrap_or_else(|| panic!("no {slug} row in:\n{}", rows.join("\n")))
}

/// What `slug`'s row ends in inside the list's rows: the text before the
/// panel's right edge, trimmed.
fn row_end(app: &crate::App, rows: &[String], slug: &str) -> String {
    let area = app.channel_rows_area().expect("the list was drawn");
    let row: Vec<char> = rows[row_of_slug(app, rows, slug)].chars().collect();
    let right = usize::from(area.x + area.width);
    let from = right.saturating_sub(4);
    row[from..right]
        .iter()
        .collect::<String>()
        .trim()
        .to_owned()
}

/// The cell of `slug`'s count.
fn count_cell(app: &crate::App, rows: &[String], slug: &str) -> (u16, u16) {
    let area = app.channel_rows_area().expect("the list was drawn");
    let y = u16::try_from(row_of_slug(app, rows, slug)).unwrap();
    (area.x + area.width - 2, y)
}

#[test]
fn a_channel_row_ends_in_its_count_of_agents_at_work_only_above_zero() {
    let mut app = app([true, true, false]);
    let rows = render_rows(&mut app, WIDTH);
    assert_eq!(row_end(&app, &rows, "zode"), "2", "{}", rows.join("\n"));
    assert_eq!(
        row_end(&app, &rows, "docs"),
        "",
        "an idle channel has no count"
    );

    app.process_command(UiCommand::SetChannels(channels([false; 3])));
    let rows = render_rows(&mut app, WIDTH);
    assert_eq!(row_end(&app, &rows, "zode"), "", "hidden at 0");
}

#[test]
fn the_count_follows_agents_as_they_start_and_stop() {
    let mut app = app([true, false, false]);
    let rows = render_rows(&mut app, WIDTH);
    assert_eq!(row_end(&app, &rows, "zode"), "1");
    app.process_command(UiCommand::SetChannels(channels([true, true, true])));
    let rows = render_rows(&mut app, WIDTH);
    assert_eq!(row_end(&app, &rows, "zode"), "3");
    app.process_command(UiCommand::SetChannels(channels([false, false, true])));
    let rows = render_rows(&mut app, WIDTH);
    assert_eq!(row_end(&app, &rows, "zode"), "1");

    // The agent on screen counts while its own turn runs.
    app.process_command(UiCommand::SetActiveAgent("co".into()));
    submit_message(&mut app, "go");
    assert!(app.is_processing());
    let rows = render_rows(&mut app, WIDTH);
    assert_eq!(row_end(&app, &rows, "zode"), "2");
}

#[test]
fn programmed_rows_never_count() {
    let mut list = channels([true, false, false]);
    list[0].members.push(AgentSummary {
        id: "merge-runner:1".into(),
        name: "merge-runner".into(),
        running: true,
        system: Some(crate::events::ProgrammedAgent::MergeRunner),
        ..AgentSummary::default()
    });
    let mut app = app([false; 3]);
    app.process_command(UiCommand::SetChannels(list));
    let rows = render_rows(&mut app, WIDTH);
    assert_eq!(row_end(&app, &rows, "zode"), "1");
}

#[test]
fn the_pointer_on_the_count_opens_the_card_of_the_agents_at_work() {
    let mut app = app([true, false, true]);
    app.process_command(UiCommand::SetPlacement {
        agent_id: "a3".into(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            ..PlacementState::default()
        },
    });
    let rows = render_rows(&mut app, WIDTH);
    let screen = rows.join("\n");
    assert!(!screen.contains("~/code/aura-harness"), "closed at rest");

    let cell = count_cell(&app, &rows, "zode");
    mouse_at(&mut app, MouseEventKind::Moved, cell);
    assert!(matches!(app.hover(), Some(HoverTarget::ChannelActive(_))));
    let rows = render_rows(&mut app, WIDTH);
    let screen = rows.join("\n");
    for text in [
        "RUS431 VM login token issue",
        "RUS422 HISTORY flash",
        "cypher-asi/aura-harness",
        "aura/a1-branch",
        "aura/a3-branch",
        "~/code/aura-harness",
        "Local",
        "Cloud",
        crate::icon::Icon::Branch.fallback(),
        "╭",
    ] {
        assert!(screen.contains(text), "no {text:?} in:\n{screen}");
    }
    assert!(
        !screen.contains("aura/a2-branch"),
        "an idle member is left out"
    );
    // a1 works here and a3 in the cloud: a group for each place.
    assert_eq!(screen.matches("~/code/aura-harness").count(), 2, "{screen}");
    assert_eq!(screen.matches("1 agent").count(), 2, "{screen}");
    // The card stands right of the count, its top on the row.
    let top = rows.iter().position(|row| row.contains('╭')).unwrap();
    assert_eq!(top, usize::from(cell.1), "{screen}");
    let left = rows[top].chars().position(|c| c == '╭').unwrap();
    assert!(left > usize::from(cell.0), "{screen}");
}

#[test]
fn agents_in_one_place_show_it_once_and_each_their_own_branch() {
    let mut app = app([true, true, true]);
    let rows = render_rows(&mut app, WIDTH);
    let cell = count_cell(&app, &rows, "zode");
    mouse_at(&mut app, MouseEventKind::Moved, cell);
    let screen = render_rows(&mut app, WIDTH).join("\n");
    for (text, times) in [
        ("cypher-asi/aura-harness", 1),
        ("~/code/aura-harness", 1),
        ("Local", 1),
        ("3 agents", 1),
        ("aura/a1-branch", 1),
        ("aura/a2-branch", 1),
        ("aura/a3-branch", 1),
    ] {
        assert_eq!(
            screen.matches(text).count(),
            times,
            "{text:?} in:\n{screen}"
        );
    }
    let place = screen.find("~/code/aura-harness").unwrap();
    let first = screen.find("RUS431 VM login token issue").unwrap();
    assert!(place < first, "the place heads the card:\n{screen}");
}

#[test]
fn the_card_closes_when_the_pointer_leaves_the_count_or_the_window() {
    let mut app = app([true, true, false]);
    let rows = render_rows(&mut app, WIDTH);
    let (x, y) = count_cell(&app, &rows, "zode");
    let open = |app: &mut crate::App| {
        render_rows(app, WIDTH)
            .join("\n")
            .contains("~/code/aura-harness")
    };
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    assert!(open(&mut app));

    // On the slug: the row is still lit, but the card is closed.
    let area = app.channel_rows_area().unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (area.x + 4, y));
    assert!(matches!(app.hover(), Some(HoverTarget::ChannelRow(_))));
    assert!(!open(&mut app));

    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    assert!(open(&mut app));
    assert!(app.clear_hover(), "the pointer left the window");
    assert!(!open(&mut app));

    // The count dropping to 0 closes it under a still pointer.
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    app.process_command(UiCommand::SetChannels(channels([false; 3])));
    assert!(!open(&mut app));
}

#[test]
fn the_pointer_on_the_count_lights_its_row_as_on_the_slug() {
    // `#docs` first, so it is the open channel and `#zode` is at rest.
    let mut list = channels([true, false, false]);
    list.reverse();
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetChannels(list));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    let rows = render_rows(&mut app, WIDTH);
    let (x, y) = count_cell(&app, &rows, "zode");
    let area = app.channel_rows_area().unwrap();
    let fill = |app: &mut crate::App| {
        let buffer = render_buffer(app, WIDTH);
        buffer[(area.x + 4, y)].style().bg
    };
    let rest = fill(&mut app);
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    let on_count = fill(&mut app);
    mouse_at(&mut app, MouseEventKind::Moved, (area.x + 4, y));
    let on_slug = fill(&mut app);
    assert_ne!(on_count, rest, "the row lights");
    assert_eq!(on_count, on_slug);
}
