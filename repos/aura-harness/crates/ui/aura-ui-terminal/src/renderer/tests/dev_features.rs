//! Dev › Features on screen: the release feed drawn through zui in the
//! page panel, its tags in their tones and lined up, an entry taking a
//! click, and a golden of each body (loading, empty, failed, entries).

use super::*;
use crate::events::{ReleaseFeedUpdate, UiCommand};
use crate::ShellApp;
use aura_core_types::release_feed::{
    Classification, ReleaseFeedPage, ReleaseFeedQuery, ReleaseKind, ReleaseRecord,
};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

const WIDTH: u16 = 120;

fn dev_app() -> crate::App {
    let mut app = app_with_model(None);
    app.switch_shell_app(ShellApp::Dev);
    app
}

fn record(commit: &str, day: u64, kind: ReleaseKind, title: &str, summary: &str) -> ReleaseRecord {
    ReleaseRecord {
        merge_commit: commit.to_string(),
        // Days after 2025-06-15 00:00 UTC.
        landed_ms: 1_749_945_600_000 + day * 86_400_000,
        repo: "aura".to_string(),
        target: "main".to_string(),
        kind,
        title: title.to_string(),
        summary: summary.to_string(),
        area: "desktop".to_string(),
        pr: Some(300 + day),
        branch: None,
        author: None,
        entry: None,
        classified: Classification::Fallback {
            reason: "backfill".to_string(),
        },
        reclassify: None,
    }
}

fn mixed() -> Vec<ReleaseRecord> {
    vec![
        record(
            "f00d1234567",
            4,
            ReleaseKind::Feature,
            "The Dev app shows what shipped",
            "A new app left of Settings lists every change that landed, newest first, each tagged by its kind.",
        ),
        record(
            "b0b0a1a2a3a",
            3,
            ReleaseKind::Fix,
            "Scroll keeps its place in long chats",
            "The chat no longer jumps to the bottom while you read older messages.",
        ),
        record(
            "cafe0000111",
            2,
            ReleaseKind::Perf,
            "Lists draw faster",
            "Long channel lists scroll without stutter.",
        ),
        record(
            "deadbeef999",
            1,
            ReleaseKind::Refactor,
            "Shell areas share one type",
            "No change you can see.",
        ),
    ]
}

/// The session answers the page Dev asked for with `records`.
fn answer(app: &mut crate::App, records: Vec<ReleaseRecord>) {
    app.process_command(UiCommand::ReleaseFeed(ReleaseFeedUpdate::Page {
        query: ReleaseFeedQuery::newest(None),
        page: ReleaseFeedPage {
            records,
            next: None,
        },
    }));
}

fn shown(buffer: &Buffer) -> String {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn each_body_matches_its_golden() {
    let mut loading = dev_app();
    let buffer = render_buffer(&mut loading, WIDTH);
    assert!(shown(&buffer).contains("Loading what shipped"));
    crate::golden_tests::check_in("lists", "dev_features.loading", &buffer);

    let mut empty = dev_app();
    answer(&mut empty, Vec::new());
    let buffer = render_buffer(&mut empty, WIDTH);
    assert!(shown(&buffer).contains("Nothing has landed yet"));
    crate::golden_tests::check_in("lists", "dev_features.empty", &buffer);

    let mut failed = dev_app();
    failed.process_command(UiCommand::ReleaseFeed(ReleaseFeedUpdate::Failed {
        query: ReleaseFeedQuery::newest(None),
        message: "Could not read the release feed: store closed".to_string(),
    }));
    let buffer = render_buffer(&mut failed, WIDTH);
    let text = shown(&buffer);
    assert!(
        text.contains("store closed · press r to try again"),
        "{text}"
    );
    crate::golden_tests::check_in("lists", "dev_features.failed", &buffer);

    let mut feed = dev_app();
    answer(&mut feed, mixed());
    feed.pick_feed_entry(1);
    let buffer = render_buffer(&mut feed, WIDTH);
    crate::golden_tests::check_in("lists", "dev_features.entries", &buffer);
}

#[test]
fn tags_take_their_tones_and_the_titles_line_up() {
    let theme = test_theme();
    let mut app = dev_app();
    answer(&mut app, mixed());
    let buffer = render_buffer(&mut app, WIDTH);
    let text = shown(&buffer);
    let mut title_columns = Vec::new();
    for (tag, title, color) in [
        ("feature", "The Dev app", theme.colors.success),
        ("bug fix", "Scroll keeps", theme.colors.error),
        ("perf", "Lists draw", theme.colors.warning),
        ("refactor", "Shell areas", theme.colors.muted),
    ] {
        let y = row_of(&buffer, title);
        let (x, style) = find_cell(&buffer, y, tag).unwrap_or_else(|| panic!("{tag}:\n{text}"));
        assert_eq!(style.fg, Some(color), "{tag}");
        let (title_x, _) = find_cell(&buffer, y, title).expect("the title");
        // The tag's columns and the gap after it.
        assert_eq!(title_x - x, 10, "{tag}");
        title_columns.push(title_x);
    }
    assert!(
        title_columns.windows(2).all(|w| w[0] == w[1]),
        "{title_columns:?}"
    );
    for date in [
        "Jun 19, 2025",
        "Jun 18, 2025",
        "PR #304 · f00d123 · desktop",
    ] {
        assert!(text.contains(date), "{date} missing:\n{text}");
    }
    // Newest first, top to bottom.
    assert!(row_of(&buffer, "The Dev app") < row_of(&buffer, "Scroll keeps"));
    assert!(row_of(&buffer, "Lists draw") < row_of(&buffer, "Shell areas"));
}

#[test]
fn a_click_on_an_entry_picks_it_and_lights_it() {
    let theme = test_theme();
    let mut app = dev_app();
    answer(&mut app, mixed());
    let buffer = render_buffer(&mut app, WIDTH);
    let y = row_of(&buffer, "Lists draw");
    let (x, _) = find_cell(&buffer, y, "Lists draw").expect("the title");
    // A summary line of the entry takes the click as its head does.
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (x, y + 1),
    );
    assert_eq!(app.feed_picked(), Some(2));
    let buffer = render_buffer(&mut app, WIDTH);
    assert_eq!(buffer[(x, y)].bg, theme.colors.surface_hover);
    let other = row_of(&buffer, "Shell areas");
    assert_ne!(buffer[(x, other)].bg, theme.colors.surface_hover);
}
