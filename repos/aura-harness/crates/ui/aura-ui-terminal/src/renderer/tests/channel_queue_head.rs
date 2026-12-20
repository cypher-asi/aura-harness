//! QUEUE's `Merges into main`: a list item lined up with the merges'
//! titles, docked on the panel's last row under a rule, with the queue's
//! buttons at its right end and its hold and a broken target as its
//! status; nothing said about the repo's folder or its runner.

use super::channel_queue::{queue_app, queue_buffer, send_queue, zode_queue};
use super::*;
use crate::app::ListPitch;
use crate::events::MergeQueueView;
use crate::Icon;

/// Where `glyph` is on the target's row of `rows`.
pub(super) fn on_target(rows: &[String], glyph: &str) -> (u16, u16) {
    let row = line_with(rows, "Merges into");
    let x = char_column(&rows[row], glyph);
    (
        u16::try_from(x).unwrap_or_default(),
        u16::try_from(row).unwrap_or_default(),
    )
}

/// The target's row of `app`'s queue as drawn `width` columns wide.
fn target_line(app: &crate::App, width: usize) -> ratatui::text::Line<'static> {
    let queue = app.open_channel_queue().cloned();
    let lines = super::super::channel_queue::queue_lines(queue.as_ref(), width, &test_theme());
    lines.into_iter().next().unwrap_or_default()
}

#[test]
fn test_the_target_row_names_in_the_titles_column_docked_on_the_last_row() {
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
    let symbol = |y: u16| buffer[(name_x, y)].symbol().to_string();
    assert_eq!(symbol(target - 1), "─", "a rule over it");
    assert_eq!(
        symbol(target + 1),
        "─",
        "the panel's bottom border under it"
    );
}

#[test]
fn test_the_target_branch_is_secondary_text_the_rest_first_tier() {
    let theme = test_theme();
    let colors = &theme.colors;
    assert_ne!(
        colors.list_primary, colors.list_secondary,
        "tiers told apart"
    );
    let mut app = queue_app();
    send_queue(&mut app, zode_queue());
    let buffer = queue_buffer(&mut app, &theme);
    let target = row_of(&buffer, "Merges into main");
    let (name_x, name) = find_cell(&buffer, target, "Merges into main").unwrap();
    assert_eq!(
        name.fg,
        Some(colors.list_primary),
        "`Merges into` first tier"
    );
    let branch_x = name_x + u16::try_from("Merges into ".len()).unwrap();
    let branch = &buffer[(branch_x, target)];
    assert_eq!(branch.symbol(), "m");
    assert_eq!(branch.fg, colors.list_secondary, "`main` secondary text");
}

#[test]
fn test_the_queues_buttons_are_icons_at_the_target_rows_right_end() {
    let mut app = queue_app();
    send_queue(&mut app, zode_queue());
    let rows = render_rows_sized(&mut app, 140, channel_queue::TALL);
    let row = &rows[line_with(&rows, "Merges into main")];
    let (pause, trash) = (Icon::Pause.fallback(), Icon::TrashCan.fallback());
    let (hold, clear) = (char_column(row, pause), char_column(row, trash));
    assert!(hold < clear, "hold, then clear: {row}");
    let after: String = row
        .chars()
        .skip(clear + 1)
        .take_while(|&c| c != '│')
        .collect();
    assert_eq!(
        after, " ",
        "flush with the border, its padding the inset: {row}"
    );
    for gone in ["Hold the queue", "Clear the history", "BROKEN"] {
        assert!(!rows.iter().any(|r| r.contains(gone)), "{gone}");
    }
}

#[test]
fn test_a_held_queue_says_who_held_it_and_offers_resume() {
    let mut app = queue_app();
    send_queue(
        &mut app,
        MergeQueueView {
            paused: Some("COO2".to_string()),
            ..zode_queue()
        },
    );
    let rows = render_rows_sized(&mut app, 140, channel_queue::TALL);
    let row = &rows[line_with(&rows, "Merges into main")];
    assert!(row.contains(Icon::Play.fallback()), "{row}");
    assert!(!row.contains(Icon::Pause.fallback()), "{row}");
    // Its detail, cut in the narrow panel, in full on a wider row.
    let said = target_line(&app, 200).to_string();
    assert!(said.contains("Merges into main  held by COO2"), "{said}");
}

#[test]
fn test_a_lease_released_by_hand_shows_after_the_hold() {
    let mut app = queue_app();
    send_queue(
        &mut app,
        MergeQueueView {
            paused: Some("COO2".to_string()),
            lease_released: Some("lease of hub:5b72 released by COO2 00:47: stale".to_string()),
            ..zode_queue()
        },
    );
    let said = target_line(&app, 240).to_string();
    assert!(
        said.contains("held by COO2 · lease of hub:5b72 released by COO2 00:47: stale"),
        "{said}"
    );
}

#[test]
fn test_a_broken_target_shows_a_failed_dot_and_broken_with_its_reason() {
    let theme = test_theme();
    let mut app = queue_app();
    send_queue(
        &mut app,
        MergeQueueView {
            broken: Some("cargo test fails on main".to_string()),
            ..zode_queue()
        },
    );
    let buffer = queue_buffer(&mut app, &theme);
    let target = row_of(&buffer, "Merges into main");
    let (name_x, _) = find_cell(&buffer, target, "Merges into main").unwrap();
    let dot = &buffer[(name_x - 3, target)];
    assert_eq!(dot.symbol(), "●");
    assert_eq!(dot.fg, theme.colors.error, "the failed dot");
    // On a wider row, `broken` in red and why in the detail.
    let line = target_line(&app, 200);
    let text = line.to_string();
    assert!(text.contains("cargo test fails on main"), "{text}");
    let broken = line
        .spans
        .iter()
        .find(|span| span.content.trim() == "broken");
    let broken = broken.unwrap_or_else(|| panic!("no broken: {text}"));
    assert_eq!(broken.style.fg, Some(theme.colors.error), "{text}");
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
fn test_at_a_taller_pitch_the_target_row_is_a_band_of_its_own() {
    let mut app = queue_app();
    send_queue(&mut app, zode_queue());
    app.set_list_pitch(ListPitch { cell: 18, gap: 9 });
    let rows = render_rows_sized(&mut app, 140, channel_queue::TALL);
    let target = line_with(&rows, "Merges into main");
    let target_y = u16::try_from(target).unwrap();
    let target_x = u16::try_from(char_column(&rows[target], "Merges into")).unwrap();
    let band_at = |y: u16| {
        app.list_bands()
            .iter()
            .find(|band| band.rows.start == y && band.columns.contains(&target_x))
            .cloned()
    };
    let band = band_at(target_y).expect("the target's row is a band");
    assert_eq!(band.rows, target_y..target_y + 1, "one row");
    assert_eq!((band.tall, band.lead), (27, None), "a list row, no heading");
    let day = u16::try_from(line_with(&rows, "NOVEMBER")).unwrap();
    let entries = band_at(day).expect("the first day starts the entries' band");
    assert_eq!(entries.heads.first(), Some(&0), "the first day leads it");
    assert_eq!((entries.tall, entries.lead), (20, Some(27)));
    assert!(entries.rows.end < target_y, "over the target's rule");
}
