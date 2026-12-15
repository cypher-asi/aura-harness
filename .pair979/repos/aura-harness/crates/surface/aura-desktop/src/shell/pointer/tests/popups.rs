//! The popups are a layer over the window: opening the right-click menu
//! or the card of a channel's agents at work changes no pixel outside its
//! boxes, the chat, the input, the lists drawn taller than their cells
//! and the drawers under the chat included, and closing it gives the
//! window as it was. The menu still takes the pointer where it is drawn
//! over the chat and over a taller list, and the context card keeps the
//! pointer and the wheel over it.

use super::support::{cell_of, cell_point};
use super::todo_rows_open_agent::channel_with_todos;
use super::*;
use aura_ui::events::{MessageData, MessageRole};

const REPLY: &str = "A reply long enough to wrap over several rows of the chat, so a \
                     menu opened anywhere over the conversation lies on words that the \
                     window sets in its own proportional face, one after another.";

/// The seeded stage with replies filling the chat down to the input.
pub(super) fn chatting() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    let replies =
        (0..8).map(|_| UiCommand::ShowMessage(MessageData::new(MessageRole::Assistant, REPLY)));
    stage.shell.commands(replies);
    // A FILES tab still reading its tree says so after a while of the
    // clock on the wall; one with no files says so at once.
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/no-such-folder");
    stage
        .shell
        .commands([UiCommand::SetSandboxRoot(root.into())]);
    stage.draw();
    stage.draw();
    stage
}

/// The frame at the stage's time, painted afresh.
fn frame(stage: &mut Stage) -> Vec<u8> {
    stage.shell.dirty = true;
    stage.pixels()
}

/// The window point at the middle of grid cell `(col, row)` as the grid
/// draws it, a cell tall: where the menu is painted.
pub(super) fn plain_point(stage: &Stage, col: u16, row: u16) -> Point {
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    Point::new(
        origin.x + (f32::from(col) + 0.5) * cell.width,
        origin.y + bar + (f32::from(row) + 0.5) * cell.height,
    )
}

/// The window point at the middle of a right-click menu's item painted
/// for grid cell `(col, row)`, else of the cell as the grid draws it.
pub(super) fn item_point(stage: &Stage, col: u16, row: u16) -> Point {
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    let at = ratatui::layout::Position::new(col, row);
    (stage.shell.painter.overlay())
        .menu_item_point(at, origin, cell, area.height)
        .map_or_else(
            || plain_point(stage, col, row),
            |p| Point::new(p.x, p.y + bar),
        )
}

/// The menu's boxes in window pixels, `[left, top, right, bottom]`, a
/// pixel wider each way for rounding.
#[allow(clippy::cast_possible_truncation)]
fn menu_boxes(stage: &Stage) -> Vec<[i64; 4]> {
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    let overlay = stage.shell.tabs.front().tui.overlay();
    // A right-click menu is painted as a card, taller than its cells.
    let cards = (stage.shell.painter.overlay()).menu_cards(origin, cell, area.height);
    overlay
        .areas()
        .map(|rect| {
            if let Some((_, [left, top, right, bottom])) =
                cards.iter().find(|(menu, _)| *menu == rect)
            {
                return [
                    *left as i64 - 1,
                    (top + bar) as i64 - 1,
                    *right as i64 + 2,
                    (bottom + bar) as i64 + 2,
                ];
            }
            let x = |col: u16| (origin.x + f32::from(col) * cell.width) as i64;
            let y = |row: u16| (origin.y + bar + f32::from(row) * cell.height) as i64;
            [
                x(rect.x) - 1,
                y(rect.y) - 1,
                x(rect.right()) + 2,
                y(rect.bottom()) + 2,
            ]
        })
        .collect()
}

/// The first pixel outside `boxes` that differs between two frames.
fn first_change(stage: &Stage, (a, b): (&[u8], &[u8]), boxes: &[[i64; 4]]) -> Option<(i64, i64)> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let width = stage.shell.window.width as usize;
    let inside = |x: i64, y: i64| {
        boxes
            .iter()
            .any(|b| b[0] <= x && x < b[2] && b[1] <= y && y < b[3])
    };
    a.chunks(4)
        .zip(b.chunks(4))
        .enumerate()
        .find_map(|(index, (p, q))| {
            let (x, y) = (
                i64::try_from(index % width).ok()?,
                i64::try_from(index / width).ok()?,
            );
            (p != q && !inside(x, y)).then_some((x, y))
        })
}

/// With the pointer resting on `at`, a right click there opens a menu
/// that changes no pixel outside its boxes, and closing it gives the
/// window as it was.
fn assert_menu_is_an_overlay(stage: &mut Stage, at: Point) {
    stage.shell.pointer_moved(at);
    let before = frame(stage);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    let open = frame(stage);
    let boxes = menu_boxes(stage);
    assert!(!boxes.is_empty(), "the right click opened a menu");
    assert!(open != before, "the menu shows");
    let moved = first_change(stage, (&before, &open), &boxes);
    assert_eq!(moved, None, "a pixel outside the menu changed");

    // Closed as a press elsewhere closes it: a key does more in the input.
    assert!(stage.shell.tabs.front_mut().tui.close_context_menu());
    let after = frame(stage);
    assert!(stage.shell.tabs.front().tui.overlay().is_empty(), "closed");
    assert_eq!(
        first_change(stage, (&before, &after), &[]),
        None,
        "closed, as before"
    );
}

#[test]
fn the_input_paste_menu_moves_nothing_under_it() {
    let mut stage = chatting();
    stage.type_text("some typed words");
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    let text = tui.hosted_input().expect("the window draws the input").text;
    let at = plain_point(&stage, text.x + 2, text.y);
    assert_menu_is_an_overlay(&mut stage, at);
}

#[test]
fn the_chat_text_menu_moves_nothing_under_it() {
    let mut stage = chatting();
    scroll_part_of_a_row(&mut stage);
    let tui = &stage.shell.tabs.front().tui;
    let body = tui.chat_view().expect("the window draws the chat").body;
    let at = plain_point(&stage, body.x + 6, body.y + body.height / 3);
    assert_menu_is_an_overlay(&mut stage, at);
}

#[test]
fn a_project_menu_moves_nothing_under_it() {
    let mut stage = chatting();
    let cell = cell_of(&stage, "AGENT01").expect("the project is listed");
    let at = cell_point(&stage, cell.x, cell.y);
    assert_menu_is_an_overlay(&mut stage, at);
}

#[test]
fn a_channel_menu_moves_nothing_under_it() {
    let mut stage = channel_with_todos();
    let cell = cell_of(&stage, "zode").expect("the channel is listed");
    let at = cell_point(&stage, cell.x, cell.y);
    assert_menu_is_an_overlay(&mut stage, at);
}

#[test]
fn the_menu_on_a_todo_row_moves_nothing_under_it() {
    let mut stage = channel_with_todos();
    let cell = cell_of(&stage, "Chore 1 ").expect("the to-do is drawn");
    let at = cell_point(&stage, cell.x + 2, cell.y);
    assert_menu_is_an_overlay(&mut stage, at);
}

/// Right-click at `at` and press the menu's item reading `label` where
/// the menu is painted.
fn pick(stage: &mut Stage, at: Point, label: &str) {
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
    let item = cell_of(stage, label).unwrap_or_else(|| panic!("{label} is drawn"));
    stage
        .shell
        .pointer_moved(item_point(stage, item.x + 1, item.y));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
}

#[test]
fn an_item_drawn_over_the_chat_takes_the_click() {
    let mut stage = chatting();
    stage.type_text("abc");
    stage.draw();
    let text = (stage.shell.tabs.front().tui)
        .hosted_input()
        .expect("the window draws the input")
        .text;
    let at = plain_point(&stage, text.x + 1, text.y);
    pick(&mut stage, at, " Select all ");
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.overlay().is_empty(), "the pick closed the menu");
    stage.type_text("x");
    assert_eq!(
        stage.shell.tabs.front().tui.input(),
        "x",
        "all was selected"
    );
}

#[test]
fn an_item_drawn_over_a_taller_list_takes_the_click() {
    let mut stage = chatting();
    let cell = cell_of(&stage, "AGENT01").expect("the project is listed");
    let at = cell_point(&stage, cell.x, cell.y);
    let _ = stage.asked();
    pick(&mut stage, at, "Add agent");
    let asked = stage.asked();
    assert!(
        asked
            .iter()
            .any(|event| event.contains("AddAgentToProject")),
        "{asked:?}"
    );
}

/// `#zode` open on CHANNELS, its coordinator's chat holding replies, and
/// two of its members at work, which its row's count says.
fn channel_at_work() -> Stage {
    use aura_ui::events::{AgentSummary, ChannelSummary};
    use aura_ui::workspace::WorkspaceView;
    use aura_ui_terminal::AgentsTab;

    let member = |id: &str, code: &str| AgentSummary {
        id: id.into(),
        name: format!("{code}: a long task title"),
        code: Some(code.into()),
        title: Some("A long task title".into()),
        running: true,
        workspace: Some(WorkspaceView {
            repo: Some("cypher-asi/aura-harness".into()),
            branch: Some(format!("aura/{id}-branch")),
            folder: Some("/srv/code/aura-harness".into()),
        }),
        ..AgentSummary::default()
    };
    let mut stage = chatting();
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            coordinator_id: "a1".into(),
            members: vec![member("m1", "RUS431"), member("m2", "RUS429")],
            ..ChannelSummary::default()
        }])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    tui.open_channel_by_id("c1");
    let replies =
        (0..4).map(|_| UiCommand::ShowMessage(MessageData::new(MessageRole::Assistant, REPLY)));
    stage.shell.commands(replies);
    stage.draw();
    stage.draw();
    stage
}

/// Scroll the chat up by part of a row, so the window draws its body
/// shifted from the grid's rows: what covers the body must not undo that.
fn scroll_part_of_a_row(stage: &mut Stage) {
    use winit::event::MouseScrollDelta;
    let body = (stage.shell.tabs.front().tui.chat_view())
        .expect("the window draws the chat")
        .body;
    stage
        .shell
        .pointer_moved(plain_point(stage, body.x + 4, body.y + 4));
    let nudge = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 7.0));
    stage.shell.wheel(nudge, stage.now);
    stage.pass(Duration::from_secs(1));
    stage.draw();
    let by = stage.shell.glide.by();
    assert!(by > 0.5, "the chat slid {by} pixels");
}

/// The card of a channel's agents at work, open while the pointer is on
/// the count its row ends in, is drawn over the chat and moves nothing
/// there, scrolled by part of a row as it is. The chat's column is what
/// is compared: the list's row is lit one way on its slug and another on
/// its count.
#[test]
fn the_card_of_agents_at_work_moves_nothing_in_the_chat_under_it() {
    let mut stage = channel_at_work();
    scroll_part_of_a_row(&mut stage);
    let slug = cell_of(&stage, "zode").expect("the channel is listed");
    let row = stage.shell.shown_row(slug.y);
    let count = (usize::from(slug.x)..row.len())
        .find(|&x| row[x].symbol() == "2")
        .expect("the row ends in its count");
    let count = u16::try_from(count).unwrap();
    let on_slug = cell_point(&stage, slug.x, slug.y);
    let on_count = cell_point(&stage, count, slug.y);

    stage.shell.pointer_moved(on_slug);
    let before = frame(&mut stage);
    stage.shell.pointer_moved(on_count);
    let open = frame(&mut stage);
    let mut boxes = menu_boxes(&stage);
    assert!(!boxes.is_empty(), "the card opened");
    assert!(open != before, "the card shows");
    // The chat's column: its members' spinners turn frame by frame.
    let body = (stage.shell.tabs.front().tui.chat_view())
        .expect("the window draws the chat")
        .body;
    let (left, right) = (
        plain_point(&stage, body.x.saturating_sub(1), 0).x,
        plain_point(&stage, body.right() + 1, 0).x,
    );
    #[allow(clippy::cast_possible_truncation)]
    let beside = [
        [0, 0, left as i64, i64::MAX],
        [right as i64, 0, i64::MAX, i64::MAX],
    ];
    boxes.extend(beside);
    let moved = first_change(&stage, (&before, &open), &boxes);
    assert_eq!(moved, None, "a pixel of the chat outside the card changed");

    stage.shell.pointer_moved(on_slug);
    let after = frame(&mut stage);
    assert!(stage.shell.tabs.front().tui.overlay().is_empty(), "closed");
    let changed = first_change(&stage, (&before, &after), &beside);
    assert_eq!(changed, None, "as before");
}

/// That `card` is the hover cards' popup as the window shows it: its
/// edges the hosted ones the window paints as one rounded border, the
/// `CONTEXT` heading on its first row inside.
fn assert_hover_card_frame(stage: &Stage, card: ratatui::layout::Rect) {
    let top = stage.shell.shown_row(card.y);
    assert_eq!(
        top[usize::from(card.x)].symbol(),
        aura_ui::popup::PopupEdge::TopLeft.hosted()
    );
    let heading: String = (stage.shell.shown_row(card.y + 1).iter())
        .skip(usize::from(card.x))
        .take(usize::from(card.width))
        .map(|cell| cell.symbol())
        .collect();
    assert!(heading.contains("CONTEXT"), "{heading:?}");
}

/// The card of what fills the context is the terminal UI's popup, the
/// CONTEXT panel's lines: it opens with the pointer on the ring, stays
/// with the pointer moved onto it, and the wheel over it leaves the chat
/// under it where it is.
#[test]
fn the_context_card_is_a_popup_that_keeps_the_pointer_and_the_wheel() {
    use aura_ui::events::{CallStats, ContextView};
    use winit::event::MouseScrollDelta;

    let mut stage = chatting();
    stage.shell.commands([
        UiCommand::CallStats(CallStats {
            input_tokens: 50_000,
            context_limit: Some(200_000),
            ..CallStats::default()
        }),
        UiCommand::SetContext(ContextView {
            system_tokens: 3_000,
            conversation_tokens: 47_000,
            total_tokens: 50_000,
            limit_tokens: Some(200_000),
            ..ContextView::default()
        }),
    ]);
    stage.draw();
    let ring = (stage.shell.tabs.front().tui.context_indicator())
        .expect("the ring")
        .area;
    let on_ring = plain_point(&stage, ring.x + 2, ring.y);
    stage.shell.pointer_moved(on_ring);
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    let card = tui.overlay().areas().next().expect("the card is a popup");
    assert!(tui.context_indicator().is_some_and(|ring| ring.hovered));
    assert_eq!(card.bottom(), ring.y, "it stands on the ring");
    assert_hover_card_frame(&stage, card);

    stage
        .shell
        .pointer_moved(plain_point(&stage, card.x + 4, card.y + 1));
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.overlay().areas().next(), Some(card), "it stays open");
    assert!(tui.on_context_card(card.x + 4, card.y + 1));

    let nudge = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 40.0));
    stage.shell.wheel(nudge, stage.now);
    stage.pass(Duration::from_secs(1));
    stage.draw();
    assert_eq!(stage.shell.glide.by(), 0.0, "the chat stays put");
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.overlay().areas().next(), Some(card), "still open");
}
