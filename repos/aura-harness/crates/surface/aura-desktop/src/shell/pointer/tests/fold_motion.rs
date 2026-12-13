//! Every collapsible moves on screen with the one fold motion: as the
//! click lands nothing has moved yet, part way through `FOLD` the rows
//! are part way, and once it is over they rest where they now are. Each
//! check reads the painted pixels, not the fold's own numbers.

use super::support::{cell_of, cell_point, header_less, more_label, row_of};
use super::*;
use crate::scene::Fill;
use aura_ui::design::FOLD;
use aura_ui::events::{AgentSummary, ChannelSummary, QueuedItemView, TodoState, TodoView};
use aura_ui_terminal::{AgentsTab, SidePanelTab};
use ratatui::layout::Rect;

/// How far a fold is `since` it started, 0 to 1, on the fold's curve
/// (`design::FOLD_MOTION`).
pub(super) fn fold_progress(since: std::time::Duration) -> f32 {
    let motion = aura_ui::design::FOLD_MOTION;
    motion
        .easing
        .apply(since.as_secs_f32() / motion.duration.as_secs_f32())
}

/// What a probe saw at the four moments of a fold, and whether the one
/// fold motion was running a third of the way in and once `FOLD` was over.
#[derive(Debug)]
pub(super) struct Seen {
    before: Vec<i32>,
    landed: Vec<i32>,
    middle: Vec<i32>,
    after: Vec<i32>,
    pub(super) moving: [bool; 2],
}

impl Seen {
    /// Fails unless the rows moved smoothly: still as the click lands,
    /// part way after a third of `FOLD`, and settled somewhere new.
    pub(super) fn assert_smooth(&self, label: &str) {
        // A row painted at another height than it was centres its text to
        // the nearest pixel, so the text may sit a pixel off.
        let near = |a: &[i32], b: &[i32]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1)
        };
        assert!(
            near(&self.landed, &self.before),
            "{label}: jumped as the click landed\n{:?}\n{:?}",
            self.landed,
            self.before
        );
        assert_ne!(self.after, self.before, "{label}: nothing moved");
        assert_ne!(
            self.middle, self.before,
            "{label}: still at the start part way"
        );
        assert_ne!(self.middle, self.after, "{label}: already done part way");
    }
}

/// The top pixel row of every glyph painted in the first three columns
/// of the names and labels inside `area`'s columns and rows, `skip`
/// columns past where names start (past a tree's guides), sorted: where
/// the rows a fold moves are. The icon column and the buttons at a row's
/// end are left out, so a chevron turning or a button lit under the
/// pointer is no move.
#[allow(clippy::cast_precision_loss)]
pub(super) fn painted(stage: &Stage, area: Rect, skip: u16) -> Vec<i32> {
    let shell = &stage.shell;
    let metrics = shell.metrics;
    let origin = metrics.origin(shell.grid_area(), shell.cols);
    let bar = crate::tab_bar::height(&metrics);
    let name = area.x + 1 + u16::try_from(aura_ui::design::NAME_COLUMN).unwrap_or(4) + skip;
    let left = origin.x + f32::from(name) * metrics.cell.width;
    let right = left + 3.0 * metrics.cell.width;
    let top = bar + origin.y + f32::from(area.y) * metrics.cell.height;
    let bottom = bar + origin.y + f32::from(area.bottom()) * metrics.cell.height;
    let mut ys: Vec<i32> = (shell.painter.scene().quads.iter())
        .filter(|quad| quad.fill == Fill::Mask)
        .filter(|quad| {
            let middle = quad.x as f32 + quad.w as f32 / 2.0;
            let y = quad.y as f32;
            (left..right).contains(&middle) && (top..bottom).contains(&y)
        })
        .map(|quad| quad.y)
        .collect();
    ys.sort_unstable();
    ys.dedup();
    ys
}

/// Click grid cell `at`, then read `area` before the click, as it lands,
/// a third of `FOLD` on and once `FOLD` is over.
pub(super) fn fold_at(stage: &mut Stage, at: Position, area: Rect) -> Seen {
    fold_at_past(stage, at, area, 0)
}

/// [`fold_at`], reading the names `skip` columns past where they start.
pub(super) fn fold_at_past(stage: &mut Stage, at: Position, area: Rect, skip: u16) -> Seen {
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.draw();
    let before = painted(stage, area, skip);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let landed = painted(stage, area, skip);
    stage.now += FOLD / 3;
    stage.draw();
    let middle = painted(stage, area, skip);
    let moving_middle = stage.shell.pointer.turning.motion().is_some();
    stage.now += FOLD;
    stage.draw();
    let after = painted(stage, area, skip);
    let moving_after = stage.shell.pointer.turning.motion().is_some();
    Seen {
        before,
        landed,
        middle,
        after,
        moving: [moving_middle, moving_after],
    }
}

/// The columns of panel `pane`, from under its title bar to the grid's
/// last row: the drawers sit under the chat's body, in its column. The
/// title bar is the panel's chrome, which no fold moves.
pub(super) fn pane_area(stage: &Stage, pane: Pane) -> Rect {
    let tui = &stage.shell.tabs.front().tui;
    let chrome = tui.pane_chrome().iter().find(|c| c.pane == pane);
    let chrome = chrome.expect("the panel is drawn");
    let top = chrome.bar.bottom().max(chrome.area.y);
    Rect {
        y: top,
        height: stage.shell.rows.saturating_sub(top),
        ..chrome.area
    }
}

/// The cell `label` starts in, the last time it is on its row.
pub(super) fn label_cell(stage: &Stage, label: &str) -> Position {
    let row = row_of(stage, label);
    let text = stage.shell.text();
    let line = text.lines().nth(usize::from(row)).unwrap_or_default();
    let at = line.rfind(label).map(|byte| line[..byte].chars().count());
    Position::new(u16::try_from(at.expect(label)).unwrap(), row)
}

/// A member of the channel, at work or archived `archived_at_ms`.
fn member(id: &str, archived_at_ms: Option<u64>) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: format!("Agent {id}"),
        zns_id: format!("0://terminal/{id}"),
        title: Some(format!("Task of {id}")),
        archived_at_ms,
        ..AgentSummary::default()
    }
}

/// A channel with two members at work and `archived` archived, one a
/// day from today back.
pub(super) fn channel(archived: u64) -> ChannelSummary {
    let today = aura_core_types::time::now_ms();
    let day = 24 * 60 * 60 * 1000;
    ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "m1".into(),
        members: vec![member("m1", None), member("m2", None)],
        archived_members: (0..archived)
            .map(|n| member(&format!("x{n}"), Some(today.saturating_sub(n * day))))
            .collect(),
        ..ChannelSummary::default()
    }
}

/// `channel`, open, its side panel on `tab`.
pub(super) fn channel_stage(tab: SidePanelTab, channel: ChannelSummary) -> Stage {
    let mut stage = stage();
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![channel])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.draw();
    super::support::click_on(&mut stage, "zode");
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Side(tab));
    stage.draw();
    stage
}

/// Fold and open again each of `labels` on the side panel, checking
/// each moves smoothly.
fn side_folds(stage: &mut Stage, labels: &[&str]) {
    for label in labels {
        let area = pane_area(stage, Pane::Side);
        let at = label_cell(stage, label);
        fold_at(stage, at, area).assert_smooth(label);
    }
}

#[test]
fn members_sections_and_days_move_smoothly() {
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, channel(3));
    side_folds(
        &mut stage,
        &["ARCHIVED", "TODAY", "TODAY", "ACTIVE", "ACTIVE", "ARCHIVED"],
    );
}

#[test]
fn archived_longer_than_the_panel_moves_smoothly() {
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, channel(30));
    side_folds(&mut stage, &["ARCHIVED", "ARCHIVED"]);
}

#[test]
fn archived_on_cloud_machines_moves_smoothly() {
    let mut quirky = channel(3);
    for member in &mut quirky.archived_members {
        member.cloud_machine = true;
    }
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, quirky);
    side_folds(&mut stage, &["ARCHIVED", "ARCHIVED"]);
}

#[test]
fn info_sections_move_smoothly() {
    // COORDINATOR has sections under it to move; the last, AGENTS RUN,
    // has none.
    let mut stage = channel_stage(SidePanelTab::ChannelInfo, channel(2));
    side_folds(&mut stage, &["COORDINATOR", "COORDINATOR"]);
}

/// A chat with eight open to-dos, the first in progress.
fn eight_todos() -> Stage {
    let todos = (0..8)
        .map(|i| TodoView {
            id: None,
            content: format!("Item {i} "),
            state: if i == 0 {
                TodoState::InProgress
            } else {
                TodoState::Pending
            },
            assignee: None,
            task: None,
            blocked_by: None,
            ready: false,
            proof: None,
        })
        .collect();
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetTodos(todos)]);
    stage.draw();
    stage
}

/// The cell of the `nth` small icon button from the right on the row
/// of `label`.
pub(super) fn header_button(stage: &Stage, label: &str, from_right: usize) -> Position {
    let row = row_of(stage, label);
    let chat = pane_area(stage, Pane::Chat);
    let cells = stage.shell.shown_row(row);
    let buttons: Vec<u16> = (chat.x..chat.right())
        .filter(|&x| {
            let symbol = cells.get(usize::from(x)).map_or("", |cell| cell.symbol());
            symbol
                .chars()
                .any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c) || c >= '\u{F0000}')
                || matches!(symbol, "—" | "+" | "⤢" | "⤡")
        })
        .collect();
    let x = buttons.iter().rev().nth(from_right).copied();
    Position::new(
        x.unwrap_or_else(|| panic!("no button {from_right} on {label}")),
        row,
    )
}

#[test]
fn the_todo_drawers_controls_move_smoothly() {
    let mut stage = eight_todos();
    // Where the drawer moves, taken while the chat has its title bar: a
    // maximized drawer hides it, which is the chat's chrome, not the fold.
    let area = pane_area(&stage, Pane::Chat);
    let chat = |_: &Stage| area;
    // `—` folds the drawer to its header, `+` opens it again.
    for round in ["fold", "open"] {
        let at = header_button(&stage, "TO-DO", 0);
        let area = chat(&stage);
        fold_at(&mut stage, at, area).assert_smooth(&format!("to-do {round}"));
    }
    let more = more_label(&stage).expect("+N more");
    let at = cell_of(&stage, &more).expect("drawn");
    let area = chat(&stage);
    fold_at(&mut stage, at, area).assert_smooth("to-do +N more");
    let at = header_less(&stage).expect("less");
    let area = chat(&stage);
    fold_at(&mut stage, at, area).assert_smooth("to-do less");
    // Maximize, then restore.
    for round in ["maximize", "restore"] {
        let at = header_button(&stage, "TO-DO", 1);
        let area = chat(&stage);
        fold_at(&mut stage, at, area).assert_smooth(&format!("to-do {round}"));
    }
}

/// A chat with eight messages queued.
fn eight_queued() -> Stage {
    let queue = (1..=8)
        .map(|id| QueuedItemView {
            id,
            text: format!("m{id}"),
            editable: true,
            urgent: false,
        })
        .collect();
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetQueue(queue)]);
    stage.draw();
    stage
}

#[test]
fn the_queue_panels_controls_move_smoothly() {
    let mut stage = eight_queued();
    let chat = |stage: &Stage| pane_area(stage, Pane::Chat);
    for round in ["fold", "open"] {
        let at = header_button(&stage, "QUEUE", 0);
        let area = chat(&stage);
        fold_at(&mut stage, at, area).assert_smooth(&format!("queue {round}"));
    }
    let more = more_label(&stage).expect("+N more");
    let at = cell_of(&stage, &more).expect("drawn");
    let area = chat(&stage);
    fold_at(&mut stage, at, area).assert_smooth("queue +N more");
    let at = cell_of(&stage, "Show less").expect("drawn");
    let area = chat(&stage);
    fold_at(&mut stage, at, area).assert_smooth("queue Show less");
}

/// The to-do drawer and the queue under it share a border, each of their
/// bands reaching into its stroke: folding the drawer over the queue
/// still moves smoothly, its header ending on that stroke once folded.
#[test]
fn the_todo_drawer_folds_smoothly_over_the_queue() {
    let mut stage = eight_todos();
    let queued = QueuedItemView {
        id: 1,
        text: "m1".to_string(),
        editable: true,
        urgent: false,
    };
    stage.shell.commands([UiCommand::SetQueue(vec![queued])]);
    stage.draw();
    let area = pane_area(&stage, Pane::Chat);
    for round in ["fold", "open"] {
        let at = header_button(&stage, "TO-DO", 0);
        fold_at(&mut stage, at, area).assert_smooth(&format!("to-do over the queue {round}"));
    }
}

#[test]
fn an_agent_row_folding_its_subagents_moves_smoothly() {
    let agents = (0..6)
        .map(|n| AgentSummary {
            id: format!("a{n}"),
            name: format!("Agent a{n}"),
            zns_id: format!("0://terminal/a{n}"),
            depth: usize::from(n % 3 != 0),
            ..AgentSummary::default()
        })
        .collect();
    let mut stage = stage();
    stage.shell.commands([
        UiCommand::SetAgents(agents),
        UiCommand::SetActiveAgent("a0".to_string()),
    ]);
    stage.draw();
    for round in ["fold", "open"] {
        let row = row_of(&stage, "Agent a0");
        let cells = stage.shell.shown_row(row);
        let chevron = cells.iter().position(|cell| {
            let symbol = cell.symbol();
            symbol == aura_ui::icon::Icon::FoldOpen.hosted()
                || symbol == aura_ui::icon::Icon::FoldClosed.hosted()
        });
        let at = Position::new(u16::try_from(chevron.expect("a0's chevron")).unwrap(), row);
        let area = pane_area(&stage, Pane::Agents);
        fold_at(&mut stage, at, area).assert_smooth(&format!("a0 {round}"));
    }
}
