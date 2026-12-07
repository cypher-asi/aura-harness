//! A QUEUE entry's details on the desktop: a click on its branch opens
//! them in the app's standard dialog, centred on the window at the model
//! picker's width, whose close button or a click off it closes it; the
//! arrow at the end of the branch's row opens the entry's PR in the
//! browser, else its recorded commit.

use super::queue_menu::{channel_queue_stage, click_over_lists};
use super::support::{cell_of, click_at};
use super::*;
use aura_ui::events::{MergeEntryView, MergeQueueView, MergeStateView};

/// The page of the repo on GitHub.
const WEB: &str = "https://github.com/o/r";

/// A failed merge of `branch`, `id`, pushed by `RE37`, with a PR at `pr`.
fn merge(id: &str, branch: &str, pr: Option<&str>) -> MergeEntryView {
    MergeEntryView {
        id: id.into(),
        branch: branch.into(),
        head: "a1b2c3d".into(),
        agent: Some("RE37".into()),
        state: MergeStateView::Failed,
        queued_at: "2026-12-01T12:00:00Z".into(),
        detail: Some("cargo test failed".into()),
        pr_node: pr.map(|_| "P7".into()),
        commit_node: Some("C8".into()),
        pr: pr.map(str::to_string),
        ..MergeEntryView::default()
    }
}

/// `#zode`'s QUEUE with a merge with a PR and one without, in a repo on
/// GitHub, links held for the test instead of a browser opening.
fn two_merges() -> Stage {
    let mut stage = channel_queue_stage(MergeQueueView {
        target: "main".into(),
        web: Some(WEB.into()),
        entries: vec![
            merge("q9", "aura/with-pr", Some("https://github.com/o/r/pull/7")),
            merge("q8", "aura/no-pr", None),
        ],
        ..MergeQueueView::default()
    });
    stage.shell.tabs.front_mut().tui.hold_opened_links();
    stage.draw();
    stage
}

fn opened(stage: &Stage) -> Vec<String> {
    stage.shell.tabs.front().tui.opened_links().to_vec()
}

/// The arrow on the row of `branch`: the launch icon's cell.
fn arrow_by(stage: &Stage, branch: &str) -> Option<Position> {
    let row = cell_of(stage, branch)?.y;
    let glyph = aura_ui::icon::Icon::Launch.hosted();
    let col = (stage.shell.shown_row(row).iter()).position(|cell| cell.symbol() == glyph)?;
    Some(Position::new(u16::try_from(col).ok()?, row))
}

/// The left and right columns of the box whose top border holds the
/// cell at `title`: its `┌` and its `┐` on that row.
fn box_columns(stage: &Stage, title: Position) -> (u16, u16) {
    let row = stage.shell.shown_row(title.y);
    let at = usize::from(title.x);
    let left = (row.iter().take(at))
        .rposition(|cell| cell.symbol() == "┌")
        .expect("the box's left corner");
    let right = (row.iter().skip(at))
        .position(|cell| cell.symbol() == "┐")
        .expect("the box's right corner")
        + at;
    (u16::try_from(left).unwrap(), u16::try_from(right).unwrap())
}

#[test]
fn the_details_open_in_the_standard_centred_box_and_a_click_off_closes_them() {
    let mut stage = two_merges();
    let branch = cell_of(&stage, "aura/with-pr").expect("the branch is listed");
    click_at(&mut stage, branch);
    let title = cell_of(&stage, "MERGE Q9").expect("the details are open");
    let (left, right) = box_columns(&stage, title);
    let width = right - left + 1;
    assert_eq!(width, aura_ui_terminal::components::STANDARD_WIDTH);
    assert!(width < stage.shell.cols, "not the whole window");
    let gap_right = stage.shell.cols - 1 - right;
    assert!(left.abs_diff(gap_right) <= 1, "centred: {left} {gap_right}");

    click_over_lists(&mut stage, Position::new(0, title.y));
    assert!(!stage.shell.text().contains("MERGE Q9"), "closed");
}

#[test]
fn the_arrow_requests_the_recorded_pr_else_the_commit() {
    let mut stage = two_merges();
    let pr = arrow_by(&stage, "aura/with-pr").expect("an arrow by the PR");
    click_at(&mut stage, pr);
    assert_eq!(opened(&stage), ["aura-github:pr:P7"]);
    let branch = arrow_by(&stage, "aura/no-pr").expect("an arrow with no PR");
    click_at(&mut stage, branch);
    assert_eq!(
        opened(&stage).last().map(String::as_str),
        Some("aura-github:commit:C8")
    );
    assert!(!stage.shell.text().contains("MERGE Q"), "no details");
}

#[test]
fn a_click_on_the_branch_opens_the_details_and_the_x_closes_them() {
    let mut stage = two_merges();
    let branch = cell_of(&stage, "aura/no-pr").expect("the branch is listed");
    click_at(&mut stage, branch);
    let text = stage.shell.text();
    for fact in ["MERGE Q8", "Branch", "cargo test failed", "Open commit"] {
        assert!(text.contains(fact), "{fact}:\n{text}");
    }
    assert!(opened(&stage).is_empty(), "the branch opens no page");
    let title = cell_of(&stage, "MERGE Q8").expect("the title");
    let close = aura_ui::icon::Icon::Close.hosted();
    let col = (stage.shell.shown_row(title.y).iter())
        .position(|cell| cell.symbol() == close)
        .expect("the X on its border");
    click_over_lists(
        &mut stage,
        Position::new(u16::try_from(col).unwrap(), title.y),
    );
    assert!(!stage.shell.text().contains("MERGE Q8"), "closed");
}
