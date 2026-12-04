//! QUEUE's first row, `Merges into main`: a list item lined up with the
//! merges' titles, with the lines under it right after it, and nothing
//! said under it about the repo's folder or its cloud runner.

use super::channel_queue::{queue_app, queue_buffer, send_queue, zode_queue};
use super::*;
use crate::app::ListPitch;
use crate::events::MergeQueueView;

#[test]
fn test_the_target_row_names_in_the_column_of_the_merges_titles() {
    let theme = test_theme();
    let mut app = queue_app();
    send_queue(&mut app, zode_queue());
    let buffer = queue_buffer(&mut app, &theme);
    let target = row_of(&buffer, "Merges into main");
    let (name_x, name) = find_cell(&buffer, target, "Merges into main").unwrap();
    let lexer = row_of(&buffer, "lexer");
    let (title_x, _) = find_cell(&buffer, lexer, "lexer").unwrap();
    assert_eq!(name_x, title_x, "the name in the items' text column");
    assert_eq!(
        name.fg,
        Some(theme.colors.list_primary),
        "a list's first tier"
    );
    assert_eq!(
        row_of(&buffer, "Hold the queue"),
        target + 1,
        "the lines under it right after it"
    );
}

#[test]
fn test_nothing_is_said_under_the_target_about_the_repo_or_its_runner() {
    let mut app = queue_app();
    let runner = "The cloud runner aura-queue-1a2b can't be reached; merges wait for it.";
    send_queue(
        &mut app,
        MergeQueueView {
            runner: Some(runner.to_string()),
            ..zode_queue()
        },
    );
    let screen = render_rows_sized(&mut app, 200, channel_queue::TALL).join("\n");
    assert!(screen.contains("Merges into main"), "{screen}");
    assert!(!screen.contains("aura-queue-1a2b"), "{screen}");
    assert!(!screen.contains("/src/zode"), "{screen}");
    let queue = app.open_channel_queue().cloned();
    let lines = super::super::channel_queue::queue_lines(queue.as_ref(), 400, &test_theme());
    let text: String = lines.iter().map(ToString::to_string).collect();
    assert!(!text.contains("cloud runner"), "{text}");
}

#[test]
fn test_at_a_taller_pitch_the_target_row_keeps_clear_of_the_lines_under_it() {
    let mut app = queue_app();
    send_queue(&mut app, zode_queue());
    app.set_list_pitch(ListPitch { cell: 18, gap: 9 });
    let rows = render_rows_sized(&mut app, 140, channel_queue::TALL);
    let target = line_with(&rows, "Merges into main");
    let hold = line_with(&rows, "Hold the queue");
    let target_y = u16::try_from(target).unwrap();
    let target_x = u16::try_from(char_column(&rows[target], "Merges into")).unwrap();
    let band = app
        .list_bands()
        .iter()
        .find(|band| band.rows.start == target_y && band.columns.contains(&target_x))
        .expect("the target's row is a band of its own");
    assert_eq!((band.shown, band.tall), (1, 27), "one single-line row");
    assert_eq!(band.rows.len(), 2, "the whole grid rows that hold it");
    assert_eq!(hold, target + 2, "the lines under it start under the band");
}
