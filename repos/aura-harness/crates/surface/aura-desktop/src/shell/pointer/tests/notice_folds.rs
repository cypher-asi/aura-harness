//! A notice under the side panel stays exactly where it is while the
//! panel's rows fold and unfold above it: the fold motion moves the
//! rows, never the notice's raised border or its box.

use super::fold_motion::{channel, channel_stage, label_cell};
use super::support::{cell_point, row_of};
use super::*;
use crate::scene::{Fill, Quad};
use aura_ui::design::FOLD;
use aura_ui_terminal::SidePanelTab;
use ratatui::layout::Rect;
use std::collections::BTreeMap;

/// What is painted in the notice's area: every quad wholly inside it, in
/// a fixed order, and the pixel rows each upright line covers there. The
/// panel's side borders run its whole length in pieces cut at the rows
/// of the list beside them, so a line is compared by what it covers,
/// not by how it is cut.
#[derive(Debug, PartialEq)]
struct Painted {
    quads: Vec<Quad>,
    /// For each upright line's left pixel, the spans it covers
    lines: BTreeMap<i32, Vec<(i32, i32)>>,
}

/// A solid upright stroke, as a border's side line is drawn.
const fn upright(quad: &Quad) -> bool {
    matches!(quad.fill, Fill::Solid) && quad.w <= 2 && quad.h > quad.w
}

/// What is painted in `notice`'s cells, in window pixels.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn painted(stage: &Stage, notice: Rect) -> Painted {
    let shell = &stage.shell;
    let metrics = shell.metrics;
    let origin = metrics.origin(shell.grid_area(), shell.cols);
    let bar = crate::tab_bar::height(&metrics);
    let (cell_w, cell_h) = (metrics.cell.width, metrics.cell.height);
    let left = origin.x + f32::from(notice.x) * cell_w;
    let right = origin.x + f32::from(notice.right()) * cell_w;
    let top = (bar + origin.y + f32::from(notice.y) * cell_h).round() as i32;
    let bottom = (bar + origin.y + f32::from(notice.bottom()) * cell_h).round() as i32;
    let inside = shell.painter.scene().quads.iter().filter(|quad| {
        let x = quad.x as f32 + quad.w as f32 / 2.0;
        (left..right).contains(&x)
    });
    let mut quads = Vec::new();
    let mut spans: BTreeMap<i32, Vec<(i32, i32)>> = BTreeMap::new();
    for quad in inside {
        let (y0, y1) = (quad.y, quad.y.saturating_add_unsigned(quad.h));
        if upright(quad) {
            let (y0, y1) = (y0.max(top), y1.min(bottom));
            if y0 < y1 {
                spans.entry(quad.x).or_default().push((y0, y1));
            }
        } else if top <= y0 && y1 <= bottom {
            quads.push(*quad);
        }
    }
    quads.sort_by_key(|quad| (quad.y, quad.x, quad.w, quad.h, quad.color));
    let lines = spans
        .into_iter()
        .map(|(x, spans)| (x, merged(spans)))
        .collect();
    Painted { quads, lines }
}

/// `spans` joined where they touch or overlap, in order.
fn merged(mut spans: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    spans.sort_unstable();
    let mut out: Vec<(i32, i32)> = Vec::with_capacity(spans.len());
    for (start, end) in spans {
        match out.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

/// The notice's area this frame, which has to be open.
fn notice_area(stage: &Stage) -> Rect {
    let tui = &stage.shell.tabs.front().tui;
    tui.notice_area().expect("the notice is up")
}

/// Click `label` and check the notice is painted the same before the
/// click, as it lands, part way through the fold and once it is over,
/// while the rows above it did move.
fn notice_holds_through(stage: &mut Stage, label: &str) {
    let at = label_cell(stage, label);
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.draw();
    let notice = notice_area(stage);
    let before = painted(stage, notice);
    assert!(!before.quads.is_empty(), "{label}: the notice is painted");
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let landed = painted(stage, notice);
    stage.now += FOLD / 3;
    stage.draw();
    let moving = stage.shell.pointer.turning.motion().is_some();
    let middle = painted(stage, notice);
    stage.now += FOLD;
    stage.draw();
    assert_eq!(notice_area(stage), notice, "{label}: the band stayed");
    let after = painted(stage, notice);
    assert!(moving, "{label}: the rows above moved with the fold motion");
    let moments = [
        ("as the click landed", landed),
        ("part way", middle),
        ("once settled", after),
    ];
    for (moment, seen) in moments {
        unchanged(label, moment, &before, &seen);
    }
}

/// Fails, naming the first quad that differs, unless the notice was
/// painted `now` as it was `before`.
fn unchanged(label: &str, moment: &str, before: &Painted, now: &Painted) {
    let differs = (before.quads.iter())
        .zip(&now.quads)
        .find(|(was, is)| was != is);
    assert!(
        before.quads.len() == now.quads.len() && differs.is_none(),
        "{label}: the notice moved {moment}: {} quads then {}, first change {differs:?}",
        before.quads.len(),
        now.quads.len()
    );
    assert_eq!(
        before.lines, now.lines,
        "{label}: the notice's side lines moved {moment}"
    );
}

#[test]
fn a_notice_under_the_side_panel_stays_put_through_a_fold_and_an_unfold() {
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, channel(3));
    stage.shell.copied(0, Err("the clipboard is busy".into()));
    stage.shell.tabs.front_mut().tui.settle_notification();
    stage.draw();
    let notice = notice_area(&stage);
    let side = {
        let tui = &stage.shell.tabs.front().tui;
        let pane = tui.pane_chrome().iter().find(|c| c.pane == Pane::Side);
        pane.expect("the side panel is drawn").area
    };
    assert_eq!(
        (notice.x, notice.width),
        (side.x, side.width),
        "under MEMBERS"
    );
    assert!(notice.y > row_of(&stage, "ARCHIVED"), "below the rows");
    // ARCHIVED opens, then folds again.
    notice_holds_through(&mut stage, "ARCHIVED");
    notice_holds_through(&mut stage, "ARCHIVED");
}
