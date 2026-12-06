//! A channel member's card shows its task's whole title, wrapped onto as
//! many rows as it takes and never cut, and sets its prose (the title,
//! the description and the todos' text) on the content face while its
//! data (who, the meta lines, the markers and the facts) stays on the
//! terminal face.

use super::member_card::{app, cell_of, hovering, zode};
use super::*;
use crate::components::CONTENT_MARK;
use crate::events::{AgentSummary, TodoState, UiCommand};
use crate::member_card::{MemberCard, MemberTaskView};
use crate::renderer::member_card::card_lines;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::text::Line;

const LONG: &str = "Release feed: classify landings with an LLM, group them by project \
                    and post one digest to the channel";

/// The card's columns inside the frame at the hover card's widest.
const INSIDE: usize = 44;

fn long_task(done: bool) -> MemberTaskView {
    MemberTaskView {
        title: LONG.into(),
        description: "Each landing gets a label and a line.".into(),
        done,
    }
}

fn member_with(task: MemberTaskView) -> AgentSummary {
    AgentSummary {
        id: "m9".into(),
        name: "rust-engineer RUS554".into(),
        code: Some("RUS554".into()),
        definition: Some("rust-engineer".into()),
        task: Some(task),
        ..AgentSummary::default()
    }
}

fn lines_of(task: MemberTaskView) -> Vec<Line<'static>> {
    let todos = [
        todo("Read the feed", TodoState::Completed),
        todo("Classify the landings", TodoState::InProgress),
    ];
    let card = MemberCard::new(&member_with(task), &todos, 0);
    card_lines(&card, (INSIDE, 0), &test_theme())
}

fn text_of(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

/// The rows of `lines` from the title's first to its last word.
fn title_rows(lines: &[Line<'static>]) -> Vec<String> {
    let texts: Vec<String> = lines.iter().map(text_of).collect();
    let first = texts
        .iter()
        .position(|text| text.contains("Release feed"))
        .expect("the title's first row");
    let last = texts
        .iter()
        .position(|text| text.ends_with("the channel"))
        .expect("the title's last row");
    texts[first..=last].to_vec()
}

#[test]
fn a_long_title_wraps_in_full_within_the_card() {
    let rows = title_rows(&lines_of(long_task(false)));
    assert!(rows.len() >= 3, "on several rows: {rows:#?}");
    for row in &rows {
        assert!(display_width(row) <= INSIDE, "{row:?} past the card");
        assert!(!row.contains('…'), "never cut: {row:?}");
    }
    let joined = rows
        .iter()
        .map(|row| row.trim())
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(
        joined,
        LONG.split_whitespace().collect::<Vec<_>>().join(" ")
    );
}

#[test]
fn a_finished_long_title_hangs_under_its_first_word() {
    let rows = title_rows(&lines_of(long_task(true)));
    assert!(rows[0].starts_with("✓ Release feed"), "{rows:#?}");
    for row in &rows[1..] {
        assert!(row.starts_with("  ") && !row.starts_with("   "), "{row:?}");
    }
    assert!(rows.iter().all(|row| display_width(row) <= INSIDE));
}

/// Whether `line`'s span holding `needle` is on the content face.
fn content_face(lines: &[Line<'static>], needle: &str) -> bool {
    let span = lines
        .iter()
        .flat_map(|line| &line.spans)
        .find(|span| span.content.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} on the card"));
    span.style.underline_color == Some(CONTENT_MARK)
}

#[test]
fn prose_is_on_the_content_face_and_data_on_the_terminal_face() {
    let lines = lines_of(long_task(true));
    for prose in [
        "Release feed",
        "the channel",
        "Each landing",
        "Read the feed",
    ] {
        assert!(content_face(&lines, prose), "{prose:?} in the content face");
    }
    let title = lines
        .iter()
        .flat_map(|line| &line.spans)
        .find(|span| span.content.contains("Release feed"))
        .expect("the title");
    assert!(title.style.add_modifier.contains(Modifier::BOLD));
    for data in [
        "RUS554",
        "rust-engineer",
        "✓",
        "◐",
        "Todos · 1 of 2 done",
        "Nothing queued",
        "No model calls yet",
        "No repo or branch",
    ] {
        assert!(!content_face(&lines, data), "{data:?} in the terminal face");
    }
}

/// `#zode` with `RUS433` handed the long task.
fn long_titled() -> crate::App {
    let mut app = app();
    let mut channels = zode(Vec::new());
    if let UiCommand::SetChannels(channels) = &mut channels {
        channels[0].members[1].task = Some(long_task(false));
    }
    app.process_command(channels);
    app
}

#[test]
fn the_hovered_card_shows_the_whole_title_set_as_prose() {
    let mut app = long_titled();
    let (screen, card) = hovering(&mut app, "RUS433");
    assert!(!card.contains('…'), "nothing cut:\n{screen}");
    let words = |text: &str| {
        text.split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let shown = words(&card);
    for word in words(LONG) {
        assert!(shown.contains(&word), "no {word:?} on the card:\n{screen}");
    }
    let buffer = render_buffer(&mut app, 160);
    crate::golden_tests::check_in(
        "popups",
        "renderer.tests.member_card_title.the_hovered_card_shows_the_whole_title_set_as_prose.hovered",
        &buffer,
    );
    let runs = app.overlay().content_runs();
    let side = app.areas.sandbox.expect("the channel's panel").x;
    let prose_on = |needle: &str| {
        let y = (0..buffer.area.height)
            .find(|&y| {
                let row: String = (0..side).map(|x| buffer[(x, y)].symbol()).collect();
                row.contains(needle)
            })
            .unwrap_or_else(|| panic!("no {needle:?} on the card:\n{screen}"));
        runs.iter().any(|run| run.y == y && run.x < side)
    };
    for prose in ["Release feed", "the channel", "Each landing", "Ship it"] {
        assert!(prose_on(prose), "{prose:?} set as prose:\n{screen}");
    }
    for data in [
        "Todos · 1 of 3 done",
        "2 messages queued",
        "No model calls yet",
    ] {
        assert!(!prose_on(data), "{data:?} on the terminal face:\n{screen}");
    }
}

#[test]
fn the_member_dialog_wraps_the_title_and_sets_it_as_prose_too() {
    let mut app = long_titled();
    let name = cell_of(&mut app, "rust-engineer");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), name);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), name);
    let buffer = render_buffer(&mut app, 160);
    let frame = app.modal_area().expect("the dialog").frame;
    let row_of_text = |needle: &str| {
        (frame.y..frame.bottom()).find(|&y| {
            let row: String = (frame.x..frame.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            row.contains(needle)
        })
    };
    let in_dialog = |y: u16| {
        app.content_runs()
            .iter()
            .any(|run| run.y == y && frame.x <= run.x && run.x < frame.right())
    };
    let last = row_of_text("the channel").expect("the title's last words in the dialog");
    assert!(in_dialog(last), "the title is set as prose");
    let todos = row_of_text("Todos · 1 of 3 done").expect("the todos heading");
    assert!(
        !in_dialog(todos),
        "the meta line stays on the terminal face"
    );
}
