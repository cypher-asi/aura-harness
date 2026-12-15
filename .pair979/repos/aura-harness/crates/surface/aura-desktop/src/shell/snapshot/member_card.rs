//! The pointer on a member's code in a channel's MEMBERS underlines it
//! and opens the card of that member: drawn by the terminal UI over the
//! chat, painted from the grid, and gone once the pointer leaves the code
//! or the window. A click on the code opens the same card as a dialog
//! over the chat, which Esc closes; a click on the member's name (its
//! task's title) or the rest of its row opens the member.

use super::fixtures::{agent, seed};
use super::panels::{list_of, on_row, same_both_ways, view_of};
use crate::geom::Point;
use crate::shell::keys::Press;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{
    AgentSummary, CallStats, ChannelSummary, QueuedItemView, SessionTotals, TodoState, TodoView,
    UiCommand,
};
use aura_ui::host::{MachineCostView, PlacementState, PlacementView};
use aura_ui::member_card::MemberTaskView;
use aura_ui::popup::PopupEdge;
use aura_ui::workspace::WorkspaceView;
use aura_ui_terminal::{AgentsTab, AppState, PaneTab, SidePanelTab};
use ratatui::style::Modifier;
use winit::event::MouseButton;
use winit::keyboard::NamedKey;

const CHANNELS: PaneTab = PaneTab::Agents(AgentsTab::Channels);
const MEMBERS: PaneTab = PaneTab::Side(SidePanelTab::ChannelMembers);

/// `#zode`, coordinated by `a1`, with `REN3` at work on a task.
fn channel() -> ChannelSummary {
    let worker = AgentSummary {
        code: Some("REN3".into()),
        definition: Some("rust-engineer".into()),
        task: Some(MemberTaskView {
            title: "Member hover card".into(),
            description: "Show a member's work when its name is pointed at.".into(),
            done: false,
        }),
        ..agent("a2", "Worker", 0, None)
    };
    ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "a1".into(),
        members: vec![agent("a1", "Agent01", 0, None), worker],
        ..ChannelSummary::default()
    }
}

fn todo(content: &str, state: TodoState) -> TodoView {
    TodoView {
        id: None,
        content: content.into(),
        state,
        assignee: None,
        task: None,
        proof: None,
        blocked_by: None,
        ready: false,
    }
}

fn for_worker(command: UiCommand) -> UiCommand {
    UiCommand::ForAgent {
        agent_id: "a2".into(),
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

/// The channel open on MEMBERS, the worker holding two todos and two
/// queued messages.
fn open_channel(h: &mut Stage) {
    h.apply([UiCommand::SetChannels(vec![channel()])]);
    h.shell.tabs.front_mut().tui.select_pane_tab(CHANNELS);
    h.shell.frame(h.now);
    let row = list_of(h, CHANNELS)
        .rows
        .iter()
        .position(|row| row.item().is_some_and(|item| item.name.contains("zode")));
    h.shell.pointer_moved(on_row(
        h,
        CHANNELS,
        u16::try_from(row.unwrap_or(0)).unwrap_or(0),
    ));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.apply([
        for_worker(UiCommand::SetTodos(vec![
            todo("Read the channel card", TodoState::Completed),
            todo("Draw the member card", TodoState::InProgress),
        ])),
        for_worker(UiCommand::SetQueue(vec![queued(1), queued(2)])),
    ]);
    h.shell.tabs.front_mut().tui.select_pane_tab(MEMBERS);
    h.shell.frame(h.now);
}

/// The window point on the worker's name: its first row, under the
/// ACTIVE heading and the coordinator's two rows.
fn on_name(h: &Stage) -> Point {
    on_row(h, MEMBERS, 3)
}

/// The window point on the worker's code, at the right end of its row.
fn on_code(h: &Stage) -> Point {
    let view = view_of(h, MEMBERS);
    let name = on_name(h);
    let cell = h.shell.metrics.cell;
    let origin = h.shell.metrics.origin(h.shell.grid_area(), h.shell.cols);
    let x = origin.x + (f32::from(view.rows.right()) - 2.5) * cell.width;
    Point::new(x, name.y)
}

/// Whether the window shows `text` along a row of the grid.
fn grid_says(h: &Stage, text: &str) -> bool {
    (0..h.shell.rows).any(|y| {
        let line: String = h
            .shell
            .shown_row(y)
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        line.contains(text)
    })
}

fn card_open(h: &Stage) -> bool {
    grid_says(h, "messages queued")
}

/// Whether each cell of the worker's code, and of its name, on its first
/// row in MEMBERS is underlined as the window shows it.
fn underlines(h: &Stage) -> (Vec<bool>, Vec<bool>) {
    let view = view_of(h, MEMBERS);
    let row = h.shell.shown_row(view.rows.y + 3);
    let from = usize::from(view.rows.x);
    let text: Vec<&str> = row.iter().map(|cell| cell.symbol()).collect();
    let find = |word: &str| -> Vec<bool> {
        let letters: Vec<String> = word.chars().map(String::from).collect();
        let start = (from..text.len())
            .find(|&x| letters.iter().zip(&text[x..]).all(|(a, b)| a == b))
            .unwrap_or_else(|| panic!("no {word} on the worker's row"));
        (start..start + letters.len())
            .map(|x| row[x].modifier.contains(Modifier::UNDERLINED))
            .collect()
    };
    (find("REN3"), find("Member hover"))
}

#[test]
fn the_pointer_on_a_members_code_underlines_it_and_opens_its_card() {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    assert!(!card_open(&h), "closed at rest");
    let (code, _) = underlines(&h);
    assert!(code.iter().all(|lit| !lit), "plain at rest");

    h.shell.pointer_moved(on_code(&h));
    h.shell.frame(h.now);
    assert!(card_open(&h), "the card opened");
    for text in [
        "REN3 rust-engineer",
        "Member hover card",
        "Show a member's work",
        "Todos · 1 of 2 done",
        "✓ Read the channel card",
        "◐ Draw the member card",
        "2 messages queued",
    ] {
        assert!(grid_says(&h, text), "no {text:?} in the card");
    }
    let (code, name) = underlines(&h);
    assert!(
        code.iter().all(|&lit| lit),
        "the code is underlined: {code:?}"
    );
    assert!(name.iter().all(|lit| !lit), "the name is not: {name:?}");
    // Its frame is the popup's hosted edge, painted as one outer border.
    assert!(grid_says(&h, PopupEdge::TopLeft.hosted()));
    assert!(!grid_says(&h, "╭"), "no rounded box characters");
    same_both_ways("channel-member-card", &mut h);

    // Onto its name: the card closes and the code is plain again.
    h.shell.pointer_moved(on_name(&h));
    h.shell.frame(h.now);
    assert!(!card_open(&h));
    assert!(underlines(&h).0.iter().all(|lit| !lit));

    // Back on the code, then out of the window.
    h.shell.pointer_moved(on_code(&h));
    h.shell.frame(h.now);
    assert!(card_open(&h));
    h.shell.pointer_left();
    h.shell.frame(h.now);
    assert!(!card_open(&h), "leaving the window closes it");
}

/// The worker placed on `aura/member-card` with a session started five
/// minutes ago, and what it used.
fn worker_at_work(h: &mut Stage) {
    let mut placed = channel();
    placed.members[1].workspace = Some(WorkspaceView {
        repo: Some("cypher-asi/aura-harness".into()),
        branch: Some("aura/member-card".into()),
        folder: Some("/work/aura".into()),
    });
    let started_ms = aura_core_types::time::now_ms() - 5 * 60_000;
    h.apply([
        UiCommand::SetChannels(vec![placed]),
        for_worker(UiCommand::SetSessionTotals(SessionTotals {
            calls: 4,
            input_tokens: 12_400,
            output_tokens: 3_100,
            cache_read_tokens: 1_200_000,
            cache_write_tokens: 84_000,
            cost_usd: Some(1.24),
            models: vec!["claude-opus-4-1".into()],
            started_ms: Some(started_ms),
            ..SessionTotals::default()
        })),
    ]);
    h.shell.frame(h.now);
}

#[test]
fn the_card_shows_the_members_usage_and_branch_or_says_they_are_unknown() {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    h.shell.pointer_moved(on_code(&h));
    h.shell.frame(h.now);
    assert!(card_open(&h));
    for text in ["No model calls yet", "No repo or branch"] {
        assert!(grid_says(&h, text), "no {text:?} before it is known");
    }

    worker_at_work(&mut h);
    assert!(card_open(&h), "still open on the code");
    for text in [
        "Model    claude-opus-4-1",
        "Tokens   12.4k in · 3.1k out",
        "Cache    1.2M read · 84.0k write",
        "Cost     $1.24",
        "Session  5m 0",
        "Repo     cypher-asi/aura-harness",
        "Branch   aura/member-card",
    ] {
        assert!(grid_says(&h, text), "no {text:?} in the card");
    }
    assert!(!grid_says(&h, "No model calls yet"));
    same_both_ways("channel-member-card-facts", &mut h);
}

/// The worker placed on a cloud machine that cost €0.42 so far.
fn on_a_machine() -> UiCommand {
    UiCommand::SetPlacement {
        agent_id: "a2".into(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            machine_cost: Some(MachineCostView {
                total: "€0.4210".into(),
                per_hour: Some("€0.0510/h".into()),
            }),
            ..PlacementState::default()
        },
    }
}

#[test]
fn the_open_card_shows_the_machines_cost_and_keeps_up_with_new_calls() {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    worker_at_work(&mut h);
    h.shell.pointer_moved(on_code(&h));
    h.shell.frame(h.now);
    assert!(card_open(&h));

    // No pointer move: what the session sends asks for the frame.
    h.shell.commands([
        on_a_machine(),
        for_worker(UiCommand::CallStats(CallStats {
            model: "claude-opus-4-1".into(),
            input_tokens: 1_000,
            output_tokens: 900,
            cost_usd: Some(0.5),
            ..CallStats::default()
        })),
    ]);
    assert!(
        h.shell.dirty(),
        "the open card's new figures ask for a frame"
    );
    h.shell.frame(h.now);
    for text in [
        "Tokens   13.4k in · 4.0k out",
        "Cost     $1.74",
        "Machine  €0.4210 · €0.0510/h",
    ] {
        assert!(grid_says(&h, text), "no {text:?} in the card");
    }
}

/// The window point on the worker's second row, under its name.
fn on_status(h: &Stage) -> Point {
    on_row(h, MEMBERS, 4)
}

/// A title too long for one row of the card.
const LONG_TITLE: &str =
    "Release feed: classify landings with an LLM, group them by project and post one weekly digest";

/// The first screen row whose cells say `text`.
fn row_saying(h: &Stage, text: &str) -> u16 {
    (0..h.shell.rows)
        .find(|&y| {
            let line: String = h.shell.shown_row(y).iter().map(|c| c.symbol()).collect();
            line.contains(text)
        })
        .unwrap_or_else(|| panic!("no {text:?} on screen"))
}

#[test]
fn a_long_title_shows_whole_in_the_proportional_face_and_the_facts_stay_on_the_grid() {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    let mut long = channel();
    if let Some(task) = long.members[1].task.as_mut() {
        task.title = LONG_TITLE.into();
    }
    h.apply([UiCommand::SetChannels(vec![long])]);
    h.shell.frame(h.now);
    h.shell.pointer_moved(on_code(&h));
    h.shell.frame(h.now);
    assert!(card_open(&h));
    let screen: Vec<String> = (0..h.shell.rows)
        .map(|y| h.shell.shown_row(y).iter().map(|c| c.symbol()).collect())
        .collect();
    let screen = screen.join("\n");
    for text in ["Release feed: classify", "group them by project", "digest"] {
        assert!(grid_says(&h, text), "no {text:?} in the card:\n{screen}");
    }
    let runs = h.shell.tabs.front().tui.overlay().content_runs().to_vec();
    let prose = |text: &str| {
        let y = row_saying(&h, text);
        runs.iter().any(|run| run.y == y)
    };
    for text in [
        "group them by project",
        "digest",
        "Show a member's work",
        "Draw the member card",
    ] {
        assert!(prose(text), "{text:?} is set in the proportional face");
    }
    for text in [
        "Todos · 1 of 2 done",
        "2 messages queued",
        "No model calls yet",
    ] {
        assert!(!prose(text), "{text:?} stays on the grid");
    }
}

fn click(h: &mut Stage, at: Point) {
    h.shell.pointer_moved(at);
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.frame(h.now);
}

/// What a click at the point `at` picks gives on a fresh window: what
/// the app is doing, the agent on screen and what was asked of the
/// session.
fn clicked(at: fn(&Stage) -> Point) -> (AppState, String, Vec<String>) {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    h.asked();
    let point = at(&h);
    click(&mut h, point);
    let tui = &h.shell.tabs.front().tui;
    let (state, on_screen) = (tui.state(), tui.active_agent_id().to_string());
    (state, on_screen, h.asked())
}

/// The bug this guards: a member's first row is named by its task's
/// title, and a click on that title opened a modal instead of the agent.
#[test]
fn a_click_on_a_members_task_title_opens_the_member_as_its_row_does() {
    let by_title = clicked(on_name);
    assert_ne!(
        by_title.0,
        AppState::ShowingMemberCard,
        "no modal over the chat"
    );
    assert_eq!(by_title.1, "a2", "it opens the worker");
    assert!(
        by_title.2.iter().any(|event| event.contains("\"a2\"")),
        "{:?}",
        by_title.2
    );
    assert_eq!(
        by_title,
        clicked(on_status),
        "the same as a click on its row"
    );
}

#[test]
fn a_click_on_a_members_code_opens_its_card_over_the_chat_and_esc_closes_it() {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    let before = h.shell.tabs.front().tui.active_agent_id().to_string();
    let code = on_code(&h);
    click(&mut h, code);
    let tui = &h.shell.tabs.front().tui;
    assert_eq!(tui.state(), AppState::ShowingMemberCard);
    assert_eq!(tui.active_agent_id(), before, "the worker is not opened");
    for text in ["MEMBER", "REN3 rust-engineer", "Todos · 1 of 2 done"] {
        assert!(grid_says(&h, text), "no {text:?} in the dialog");
    }
    assert!(card_open(&h), "its queue too");

    h.shell.key_pressed(&Press::of(NamedKey::Escape), h.now);
    h.shell.frame(h.now);
    assert_eq!(h.shell.tabs.front().tui.dialog(), None, "Esc");
    h.shell.pointer_moved(on_status(&h));
    h.shell.frame(h.now);
    assert!(!card_open(&h), "Esc closed it");
}
