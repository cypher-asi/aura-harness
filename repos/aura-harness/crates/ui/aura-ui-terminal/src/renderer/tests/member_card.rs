//! The card of a channel member that the pointer on its code in MEMBERS
//! opens, underlining the code: its task, its todos with their states and
//! how many messages wait for it, left of the panel, and gone once the
//! pointer leaves the code or the window, a modal opens or the member
//! leaves the list.

use super::*;
use crate::app::HoverTarget;
use crate::events::{AgentSummary, ChannelSummary, QueuedItemView, TodoState, UiCommand};
use crate::member_card::MemberTaskView;
use crossterm::event::MouseEventKind;

const WIDTH: u16 = 160;

fn member(id: &str, code: &str, definition: &str) -> AgentSummary {
    AgentSummary {
        id: id.into(),
        name: format!("{definition} {code}"),
        code: Some(code.into()),
        definition: Some(definition.into()),
        ..AgentSummary::default()
    }
}

/// `#zode` open on its coordinator, with `RUS433` at work on a task and
/// `REV1`, idle, then `others` after them.
pub(super) fn zode(others: Vec<AgentSummary>) -> UiCommand {
    let busy = AgentSummary {
        task: Some(MemberTaskView {
            title: "Member hover card".into(),
            description: "Hovering a member's name in the Members panel shows a card of its work."
                .into(),
            done: false,
        }),
        ..member("m1", "RUS433", "rust-engineer")
    };
    let mut members = vec![
        member("co", "COO2", "coordinator"),
        busy,
        member("m2", "REV1", "reviewer"),
    ];
    members.extend(others);
    UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "co".into(),
        members,
        ..ChannelSummary::default()
    }])
}

pub(super) fn for_agent(agent: &str, command: UiCommand) -> UiCommand {
    UiCommand::ForAgent {
        agent_id: agent.into(),
        command: Box::new(command),
    }
}

fn queued(id: u64) -> QueuedItemView {
    QueuedItemView {
        id,
        text: format!("message {id}"),
        editable: true,
        urgent: false,
    }
}

/// CHANNELS with `#zode` open, `RUS433` holding three todos and two
/// queued messages while the coordinator is on screen.
pub(super) fn app() -> crate::App {
    use crate::app::{AgentsTab, PaneTab};
    let mut app = crate::App::new();
    app.process_command(zode(Vec::new()));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    app.process_command(UiCommand::SetActiveAgent("co".into()));
    let todos = vec![
        todo("Read the channel card", TodoState::Completed),
        todo("Draw the member card", TodoState::InProgress),
        todo("Ship it", TodoState::Pending),
    ];
    app.process_command(for_agent("m1", UiCommand::SetTodos(todos)));
    app.process_command(for_agent(
        "m1",
        UiCommand::SetQueue(vec![queued(1), queued(2)]),
    ));
    app
}

/// The first cell of `needle` inside the right column, from the top.
pub(super) fn cell_of(app: &mut crate::App, needle: &str) -> (u16, u16) {
    let buffer = render_buffer(app, WIDTH);
    let side = app.areas.sandbox.expect("the channel's panel");
    let chars: Vec<String> = needle.chars().map(String::from).collect();
    for y in side.y..side.y + side.height {
        for x in side.x..side.x + side.width {
            let fits = chars
                .iter()
                .zip(x..)
                .all(|(c, cx)| cx < buffer.area.width && buffer[(cx, y)].symbol() == c.as_str());
            if fits {
                return (x, y);
            }
        }
    }
    panic!("no {needle:?} in the right column");
}

/// The card's top-left and top-right corners, when one is drawn.
fn card_corners(rows: &[String]) -> Option<(usize, usize, usize)> {
    let top = rows.iter().position(|row| row.contains('╭'))?;
    let chars: Vec<char> = rows[top].chars().collect();
    let left = chars.iter().position(|&c| c == '╭')?;
    let right = chars.iter().position(|&c| c == '╮')?;
    Some((top, left, right))
}

fn open(app: &mut crate::App) -> bool {
    card_corners(&render_rows(app, WIDTH)).is_some()
}

#[test]
fn the_pointer_on_a_members_code_opens_its_card() {
    let mut app = app();
    assert!(!open(&mut app), "closed at rest");
    let code = cell_of(&mut app, "RUS433");
    mouse_at(&mut app, MouseEventKind::Moved, code);
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberCode(1)));
    let rows = render_rows(&mut app, WIDTH);
    let screen = rows.join("\n");
    for text in [
        "RUS433 rust-engineer",
        "Member hover card",
        "Hovering a member's name",
        "Todos · 1 of 3 done",
        "✓ Read the channel card",
        "◐ Draw the member card",
        "☐ Ship it",
        "2 messages queued",
    ] {
        assert!(screen.contains(text), "no {text:?} in:\n{screen}");
    }
    // Left of the panel, its top on the member's row.
    let (top, _, right) = card_corners(&rows).expect("the card");
    assert_eq!(top, usize::from(code.1), "{screen}");
    let side = app.areas.sandbox.unwrap();
    assert!(right < usize::from(side.x), "{screen}");
}

#[test]
fn the_code_under_the_pointer_is_underlined_and_its_name_is_not() {
    let underlined = |buffer: &ratatui::buffer::Buffer, (x, y): (u16, u16)| {
        buffer[(x, y)].modifier.contains(Modifier::UNDERLINED)
    };
    let mut app = app();
    let code = cell_of(&mut app, "RUS433");
    let name = cell_of(&mut app, "Member hover card");
    let rest = render_buffer(&mut app, WIDTH);
    assert!(!underlined(&rest, code), "plain at rest");

    mouse_at(&mut app, MouseEventKind::Moved, (code.0 + 3, code.1));
    let lit = render_buffer(&mut app, WIDTH);
    for x in code.0..code.0 + 6 {
        assert!(underlined(&lit, (x, code.1)), "RUS433 at column {x}");
    }
    assert!(
        !underlined(&lit, (code.0 + 6, code.1)),
        "not the space after it"
    );
    assert!(!underlined(&lit, name), "nor the name");
    let other = cell_of(&mut app, "REV1");
    assert!(!underlined(&lit, other), "nor another member's code");

    mouse_at(&mut app, MouseEventKind::Moved, name);
    let off = render_buffer(&mut app, WIDTH);
    assert!(!underlined(&off, code), "the name leaves it plain");
}

#[test]
fn an_idle_member_with_nothing_says_so() {
    let mut app = app();
    let code = cell_of(&mut app, "REV1");
    mouse_at(&mut app, MouseEventKind::Moved, code);
    let screen = render_rows(&mut app, WIDTH).join("\n");
    for text in ["REV1 reviewer", "No task", "No todos", "Nothing queued"] {
        assert!(screen.contains(text), "no {text:?} in:\n{screen}");
    }
    assert!(!screen.contains("Todos ·"), "{screen}");
}

#[test]
fn the_card_closes_off_the_code_out_of_the_window_and_under_a_modal() {
    let mut app = app();
    let code = cell_of(&mut app, "RUS433");
    let on_code = |app: &mut crate::App| {
        mouse_at(app, MouseEventKind::Moved, code);
        assert!(open(app), "open on the code");
    };
    on_code(&mut app);
    // On its name, at the row's other end: the row is lit, the card shut.
    let name = cell_of(&mut app, "Member hover card");
    mouse_at(&mut app, MouseEventKind::Moved, name);
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberName(1)));
    assert!(!open(&mut app));
    // On the row under the code, what it does.
    mouse_at(&mut app, MouseEventKind::Moved, (code.0, code.1 + 1));
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberRow(1)));
    assert!(!open(&mut app));

    on_code(&mut app);
    assert!(app.clear_hover(), "the pointer left the window");
    assert!(!open(&mut app));

    on_code(&mut app);
    app.start_new_channel();
    assert!(app.modal().is_some());
    assert!(!open(&mut app), "a modal hides it");
}

#[test]
fn the_card_closes_when_its_member_leaves_the_list() {
    let mut app = app();
    let code = cell_of(&mut app, "REV1");
    mouse_at(&mut app, MouseEventKind::Moved, code);
    assert!(open(&mut app));
    let mut gone = zode(Vec::new());
    if let UiCommand::SetChannels(channels) = &mut gone {
        channels[0].members.pop();
    }
    app.process_command(gone);
    assert!(!open(&mut app), "no member at that index any more");
}

#[test]
fn programmed_rows_have_no_card() {
    let mut app = crate::App::new();
    let runner = AgentSummary {
        id: "merge-runner:c1".into(),
        name: "merge-runner".into(),
        system: Some(crate::events::ProgrammedAgent::MergeRunner),
        ..AgentSummary::default()
    };
    app.process_command(zode(vec![runner]));
    app.select_pane_tab(crate::app::PaneTab::Agents(crate::app::AgentsTab::Channels));
    let name = cell_of(&mut app, "merge-runner");
    mouse_at(&mut app, MouseEventKind::Moved, name);
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberRow(3)));
    assert!(!open(&mut app));
}

#[test]
fn on_a_short_screen_the_card_moves_up_to_stay_on_it() {
    let mut app = app();
    let height = 18;
    render_rows_sized(&mut app, WIDTH, height);
    let code = cell_of(&mut app, "REV1");
    mouse_at(&mut app, MouseEventKind::Moved, code);
    let rows = render_rows_sized(&mut app, WIDTH, height);
    let screen = rows.join("\n");
    let (top, left, _) = card_corners(&rows).unwrap_or_else(|| panic!("{screen}"));
    let bottom = rows
        .iter()
        .rposition(|row| row.contains('╰'))
        .unwrap_or_else(|| panic!("{screen}"));
    assert!(
        top <= usize::from(code.1) && bottom < rows.len(),
        "{screen}"
    );
    assert!(left < usize::from(app.areas.sandbox.unwrap().x), "{screen}");
    assert!(screen.contains("Nothing queued"), "{screen}");
}

/// `#zode` with `FIN1`, done with its task and reporting back, and
/// `TTL1`, titled after its work but owing no task.
fn finished_and_titled() -> crate::App {
    let finished = AgentSummary {
        title: Some("Footer links".into()),
        task: Some(MemberTaskView {
            title: "Footer links".into(),
            description: "Fix the footer's links.".into(),
            done: true,
        }),
        ..member("m3", "FIN1", "finisher")
    };
    let titled = AgentSummary {
        title: Some("Parser escapes".into()),
        ..member("m4", "TTL1", "titled")
    };
    let mut app = crate::App::new();
    app.process_command(zode(vec![finished, titled]));
    app.select_pane_tab(crate::app::PaneTab::Agents(crate::app::AgentsTab::Channels));
    app
}

/// The screen with the pointer on the code `code`, and the rows of it
/// left of the channel's panel, where the card stands.
pub(super) fn hovering(app: &mut crate::App, code: &str) -> (String, String) {
    let at = cell_of(app, code);
    mouse_at(app, MouseEventKind::Moved, at);
    let rows = render_rows(app, WIDTH);
    let side = usize::from(app.areas.sandbox.expect("the channel's panel").x);
    let left: Vec<String> = rows
        .iter()
        .map(|row| row.chars().take(side).collect())
        .collect();
    (rows.join("\n"), left.join("\n"))
}

#[test]
fn a_member_that_reported_keeps_its_task_marked_done_on_its_row_and_card() {
    let mut app = finished_and_titled();
    let title = cell_of(&mut app, "Footer links");
    let done = cell_of(&mut app, "✓ Done");
    assert_eq!(done.1, title.1 + 1, "marked done under its title");
    assert_eq!(done.0, title.0, "lined up under its title");
    let (screen, card) = hovering(&mut app, "FIN1");
    assert!(card.contains("✓ Footer links"), "on the card:\n{screen}");
    assert!(card.contains("Fix the footer's links."), "{screen}");
    assert!(!screen.contains("No task"), "{screen}");
}

#[test]
fn a_member_with_a_title_and_no_task_shows_it_on_its_row_and_card() {
    let mut app = finished_and_titled();
    cell_of(&mut app, "Parser escapes");
    let (screen, card) = hovering(&mut app, "TTL1");
    assert!(card.contains("Parser escapes"), "on the card:\n{screen}");
    assert!(!card.contains("✓"), "not done:\n{screen}");
    assert!(!screen.contains("No task"), "{screen}");

    let mut app = finished_and_titled();
    cell_of(&mut app, "Member hover card");
    let (screen, card) = hovering(&mut app, "RUS433");
    assert!(card.contains("Member hover card"), "{screen}");
}
