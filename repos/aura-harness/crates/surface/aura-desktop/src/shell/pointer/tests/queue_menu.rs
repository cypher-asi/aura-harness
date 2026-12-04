//! QUEUE's entries on the desktop: the pointer only lights an entry, its
//! agent's code staying in the top right with no actions over it; a right
//! click opens the entry's menu, whose Run next sends the action; and a
//! click on the code puts its agent in the main panel.

use super::support::{cell_of, cell_point, click_at};
use super::*;

/// The entry's title, its branch's last segment.
const TITLE: &str = "fix-lexer-rus37";

/// `#zode` open on its QUEUE tab, coordinated by the seeded `a1`, with
/// the member `RE37` (`re37`, named `rust-engineer #37`) and one waiting
/// merge it pushed, labelled by its name as the hub labels a local
/// agent's merges.
fn queue_with_a_waiting_merge() -> Stage {
    use aura_ui::events::{MergeEntryView, MergeQueueView, MergeStateView};
    channel_queue_stage(MergeQueueView {
        target: "main".into(),
        entries: vec![MergeEntryView {
            id: "q7".into(),
            branch: format!("aura/{TITLE}"),
            head: "a1b2c3d".into(),
            agent: Some("rust-engineer #37".into()),
            state: MergeStateView::Queued,
            queued_at: "2026-12-01T12:00:00Z".into(),
            ..MergeEntryView::default()
        }],
        ..MergeQueueView::default()
    })
}

/// `#zode` open on its QUEUE tab, coordinated by the seeded `a1`, with
/// the member `RE37` (`re37`, named `rust-engineer #37`), and `queue` as
/// its repo's queue.
pub(super) fn channel_queue_stage(queue: aura_ui::events::MergeQueueView) -> Stage {
    use aura_ui::events::{AgentSummary, ChannelCommand, ChannelSummary};
    use aura_ui_terminal::{AgentsTab, SidePanelTab};

    let member = |id: &str, number: u32, code: &str| AgentSummary {
        id: id.into(),
        name: format!("rust-engineer #{number}"),
        code: Some(code.into()),
        definition: Some("rust-engineer".into()),
        ..AgentSummary::default()
    };
    let mut stage = stage();
    stage.seed(false);
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            coordinator_id: "a1".into(),
            members: vec![member("a1", 1, "CO1"), member("re37", 37, "RE37")],
            ..ChannelSummary::default()
        }])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage
        .shell
        .commands([UiCommand::Channel(ChannelCommand::SetMergeQueue {
            channel_id: "c1".into(),
            queue,
        })]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelQueue));
    stage.draw();
    stage
}

/// The grid row the entry's title is on.
fn title_row(stage: &Stage) -> u16 {
    cell_of(stage, TITLE).expect("the entry is listed").y
}

/// The text of grid row `row` as it is shown.
fn row_text(stage: &Stage, row: u16) -> String {
    stage
        .shell
        .shown_row(row)
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

/// Put the pointer on the entry's third row, its state and timing.
fn point_at_the_entry(stage: &mut Stage) -> Position {
    let title = cell_of(stage, TITLE).expect("the entry is listed");
    let at = Position::new(title.x, title.y + 2);
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.draw();
    at
}

/// A left click on the menu item reading `label`. The menu is drawn over
/// the list on the grid's own rows, so it is pointed at by them, not by
/// the taller rows of the list under it.
fn click_menu_item(stage: &mut Stage, label: &str) {
    let at = cell_of(stage, label).unwrap_or_else(|| panic!("{label} is drawn"));
    click_over_lists(stage, at);
}

/// A left click on the cell at `at` of something drawn over the lists (a
/// menu, a modal), pointed at by the grid's own rows, then a frame.
pub(super) fn click_over_lists(stage: &mut Stage, at: Position) {
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    stage.shell.pointer_moved(Point::new(
        origin.x + (f32::from(at.x) + 0.5) * cell.width,
        origin.y + (f32::from(at.y) + 0.5) * cell.height + bar,
    ));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
}

#[test]
fn a_lit_entry_keeps_its_code_and_shows_no_actions() {
    let mut stage = queue_with_a_waiting_merge();
    let row = row_text(&stage, title_row(&stage));
    assert!(row.contains("RE37"), "the code, not the name: {row}");
    assert!(!row.contains("rust-engineer"), "{row}");

    point_at_the_entry(&mut stage);
    let row = row_text(&stage, title_row(&stage));
    assert!(row.contains("RE37"), "still there when lit: {row}");
    for word in ["run next", "cancel"] {
        assert!(!row.contains(word), "no {word} over it: {row}");
    }
}

#[test]
fn a_right_click_on_an_entry_opens_its_menu_and_run_next_sends_it() {
    let mut stage = queue_with_a_waiting_merge();
    point_at_the_entry(&mut stage);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
    let text = stage.shell.text();
    for item in ["Run next", "Cancel", "Open agent"] {
        assert!(text.contains(item), "{item}:\n{text}");
    }
    let _ = stage.asked();
    click_menu_item(&mut stage, "Run next");
    let asked = stage.asked();
    assert!(
        asked
            .iter()
            .any(|event| event.contains("QueueAction") && event.contains("prioritize")),
        "{asked:?}"
    );
    assert!(
        !stage.shell.text().contains("Run next"),
        "the pick closes it"
    );
}

#[test]
fn a_click_on_the_code_puts_its_agent_in_the_main_panel() {
    let mut stage = queue_with_a_waiting_merge();
    assert_eq!(stage.shell.tabs.front().tui.active_agent_id(), "a1");
    let code = cell_of(&stage, "RE37").expect("the code is drawn");
    stage
        .shell
        .pointer_moved(cell_point(&stage, code.x, code.y));
    stage.draw();
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer, "a hand");
    click_at(&mut stage, code);
    assert_eq!(stage.shell.tabs.front().tui.active_agent_id(), "re37");
}
