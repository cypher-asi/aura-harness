//! Each top-level panel's borders follow its own toggle, and the
//! sections inline in the main panel (the to-do drawer and the queue)
//! keep the rule on their top whatever the toggles say.

use super::*;
use crate::events::{AgentSummary, QueuedItemView, TodoState, UiCommand};
use crate::{BorderPanel, PanelBorders};

/// What drawing a line can leave in a cell.
const LINES: &str = "│─┌┐└┘├┤┬┴┼╭╮╰╯";

fn screen(app: &mut crate::App, borders: PanelBorders) -> Vec<Vec<String>> {
    // On a held clock: frames compared whole show the same FILES tab
    // wait, however long the machine takes between them.
    app.hold_frame_time();
    let theme = Theme::cyber().with_borders(borders);
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 44)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, &theme))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect()
        })
        .collect()
}

fn joined(rows: &[Vec<String>]) -> String {
    rows.iter()
        .map(|row| row.concat())
        .collect::<Vec<_>>()
        .join("\n")
}

/// An agent on screen with an open to-do list and two queued messages.
fn app_with_sections() -> crate::App {
    let mut app = crate::App::new();
    let agent = AgentSummary {
        id: "aa".to_string(),
        name: "AA".to_string(),
        ..Default::default()
    };
    app.process_command(UiCommand::SetAgents(vec![agent]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    app.process_command(UiCommand::SetTodos(vec![
        todo("Write the lexer", TodoState::InProgress),
        todo("Run the tests", TodoState::Pending),
    ]));
    let queued = |id, text: &str| QueuedItemView {
        id,
        text: text.to_string(),
        editable: true,
        urgent: false,
    };
    app.process_command(UiCommand::SetQueue(vec![
        queued(1, "first"),
        queued(2, "second"),
    ]));
    app
}

/// Every combination of the four panels' toggles.
fn every_combination() -> impl Iterator<Item = PanelBorders> {
    (0u8..16).map(|bits| {
        BorderPanel::ALL
            .into_iter()
            .enumerate()
            .fold(PanelBorders::all(true), |borders, (i, panel)| {
                borders.with(panel, bits & (1 << i) != 0)
            })
    })
}

/// The row a section's header is drawn on: the to-do drawer's, found by
/// its label, or the queue's, as the panel recorded it.
fn todo_header(rows: &[Vec<String>]) -> usize {
    rows.iter()
        .position(|row| row.concat().contains("TO-DO"))
        .unwrap_or_else(|| panic!("no to-do drawer:\n{}", joined(rows)))
}

/// Whether the row above `y` is a rule across the chat column's inside,
/// from `left` to `right` (its border columns left out).
fn ruled_above(rows: &[Vec<String>], y: usize, (left, right): (usize, usize)) -> bool {
    rows[y - 1][left + 1..right - 1]
        .iter()
        .all(|cell| cell == "─")
}

#[test]
fn inline_sections_keep_their_top_rule_with_every_combination() {
    let mut app = app_with_sections();
    for borders in every_combination() {
        let rows = screen(&mut app, borders);
        let chat = app.areas.chat.expect("the chat panel");
        let columns = (usize::from(chat.x), usize::from(chat.right()));
        let todo = todo_header(&rows);
        let queue = app
            .queue_areas()
            .header
            .unwrap_or_else(|| panic!("no queue:\n{}", joined(&rows)));
        let queue = usize::from(queue.y);
        assert!(todo < queue, "{borders:?}\n{}", joined(&rows));
        for (name, y) in [("to-do", todo), ("queue", queue)] {
            assert!(
                ruled_above(&rows, y, columns),
                "{name}'s top rule with {borders:?}\n{}",
                joined(&rows)
            );
            // The sides follow the main panel's choice.
            let side = &rows[y][columns.0];
            assert_eq!(
                side == "│",
                borders.main,
                "{name}'s side {side:?} with {borders:?}\n{}",
                joined(&rows)
            );
        }
    }
}

#[test]
fn each_panels_toggle_changes_only_its_own_lines() {
    let mut app = app_with_model(None);
    let on = screen(&mut app, PanelBorders::all(true));
    let areas = app.areas;
    let panels = [
        (BorderPanel::Left, areas.swarm),
        (BorderPanel::Main, areas.chat),
        (BorderPanel::Kernel, areas.records),
        (BorderPanel::Side, areas.sandbox),
    ];
    for (panel, area) in panels {
        let area = area.unwrap_or_else(|| panic!("{panel:?} on screen:\n{}", joined(&on)));
        let off = screen(&mut app, PanelBorders::all(true).with(panel, false));
        let corner = |rows: &[Vec<String>]| {
            rows[usize::from(area.bottom() - 1)][usize::from(area.x)].clone()
        };
        assert!(LINES.contains(corner(&on).as_str()), "{panel:?} on");
        assert_eq!(corner(&off), " ", "{panel:?} off\n{}", joined(&off));
        for (y, (was, now)) in on.iter().zip(&off).enumerate() {
            for (x, (was, now)) in was.iter().zip(now).enumerate() {
                if was == now {
                    continue;
                }
                // A panel's column holds nothing of another's: the main
                // panel's runs on under the chat through the input.
                let inside = (area.x..area.right()).contains(&u16::try_from(x).unwrap());
                assert!(
                    inside && LINES.contains(was.as_str()),
                    "{panel:?} off changed ({x}, {y}): {was:?} to {now:?}\n{}",
                    joined(&off)
                );
            }
        }
    }
}
