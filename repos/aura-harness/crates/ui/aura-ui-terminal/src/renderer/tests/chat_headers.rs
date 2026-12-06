//! The row each group of messages in the chat opens with: the author's
//! rule-trace avatar in the gutter, the author's name and the time on the header row, and
//! the message under the name.

use super::channels::channels_app;
use super::*;
use crate::components::{clock_time, MessageRole};
use crate::events::{ChannelCommand, ChannelPostAuthor, ChannelPostView, MessageData, UiCommand};
use crate::renderer::chat_panel::avatars::{paint_avatars, shade_color, AvatarRow};
use aura_ui::avatar::vectors::{Vector, VECTORS};
use aura_ui::avatar::{Avatar, Tier};
use chrono::{DateTime, Local};
use std::time::{Duration, Instant};

/// Unix milliseconds `secs` seconds ago.
fn ago(secs: u64) -> u64 {
    let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap();
    now - secs * 1000
}

/// How a header shows a message sent at `at_ms`.
fn shown_time(at_ms: u64) -> String {
    let at = DateTime::from_timestamp_millis(i64::try_from(at_ms).unwrap()).unwrap();
    clock_time(&at.with_timezone(&Local), &Local::now())
}

/// [`channels_app`] on the coordinator's chat: the user's question from
/// four minutes ago, the coordinator's answer, then a member's post.
fn answered_channel_chat() -> (crate::App, [u64; 3]) {
    let mut app = channels_app();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    let times = [ago(240), ago(210), ago(120)];
    app.process_command(UiCommand::LoadConversation(vec![
        MessageData {
            timestamp_ms: Some(times[0]),
            ..MessageData::new(MessageRole::User, "where are we?")
        },
        MessageData {
            timestamp_ms: Some(times[1]),
            ..MessageData::new(MessageRole::Assistant, "halfway through the release")
        },
    ]));
    let post = ChannelPostView {
        seq: 1,
        author: ChannelPostAuthor::Agent {
            id: "wk".to_string(),
            code: Some("WK1".to_string()),
            name: "Worker".to_string(),
        },
        text: "the parser is fixed".to_string(),
        at_ms: times[2],
        ..ChannelPostView::default()
    };
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![post],
    }));
    (app, times)
}

/// The text of `width` cells of row `y` from column `x`.
fn cells(buffer: &ratatui::buffer::Buffer, (x, y): (u16, u16), width: u16) -> String {
    (x..x + width).map(|x| buffer[(x, y)].symbol()).collect()
}

#[test]
fn each_author_opens_with_an_avatar_box_their_name_and_time_then_the_text() {
    let (mut app, times) = answered_channel_chat();
    let buffer = render_buffer(&mut app, 120);
    let gutter = crate::view::chat::AVATAR_GUTTER;
    let authors = [
        ("You", "where are we?", times[0]),
        ("Coordinator", "halfway through the release", times[1]),
        ("WK1", "the parser is fixed", times[2]),
    ];
    for (name, text, at_ms) in authors {
        let header = format!("{name} {}", shown_time(at_ms));
        let y = row_of(&buffer, &header);
        let (x, _) = find_cell(&buffer, y, &header).expect("the header");
        // The avatar sits at the gutter's left, a blank or two from the
        // name: four half blocks on the header's row and the one under it.
        let column = x - gutter;
        assert_eq!(cells(&buffer, (column, y), 6), "▀▀▀▀  ", "{name}'s top");
        assert_eq!(
            cells(&buffer, (column, y + 1), 6),
            "▀▀▀▀  ",
            "{name}'s bottom"
        );
        // The text starts under the name, not under the avatar.
        assert_eq!(
            find_cell(&buffer, y + 1, text).map(|(at, _)| at),
            Some(x),
            "{name}"
        );
    }
    let screen = render_rows(&mut app, 120).join("\n");
    assert!(
        !screen.contains("→ where"),
        "no prompt before the user's text"
    );
}

#[test]
fn the_name_is_in_the_chats_text_and_the_time_in_secondary_neither_bold() {
    let (mut app, times) = answered_channel_chat();
    let buffer = render_buffer(&mut app, 120);
    let theme = test_theme();
    let time = shown_time(times[1]);
    let header = format!("Coordinator {time}");
    let y = row_of(&buffer, &header);
    let (x, _) = find_cell(&buffer, y, &header).expect("the header");
    let name = u16::try_from("Coordinator".len()).unwrap();
    let width = u16::try_from(header.chars().count()).unwrap();
    for column in x..x + width {
        let cell = &buffer[(column, y)];
        if cell.symbol().trim().is_empty() {
            continue;
        }
        let want = if column < x + name {
            theme.colors.text
        } else {
            theme.colors.secondary
        };
        assert_eq!(cell.fg, want, "{:?} at {column}", cell.symbol());
        assert!(!cell.modifier.contains(Modifier::BOLD));
    }
    let avatar = &buffer[(x - crate::view::chat::AVATAR_GUTTER, y)];
    assert_eq!(avatar.symbol(), "▀", "the avatar is drawn beside it");
}

/// `app` drawn 120 by 30 in `theme`.
fn render_in(app: &mut crate::App, theme: &Theme) -> ratatui::buffer::Buffer {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 30)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, theme))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The tier of each pooled pixel of the avatar whose top-left cell is
/// `(x, y)`, read back from its half blocks' colors in `theme`: rows of
/// `.-o#`, as the doc's vectors print them.
fn drawn_pooled(
    buffer: &ratatui::buffer::Buffer,
    (x, y): (u16, u16),
    (avatar, theme): (&Avatar, &Theme),
) -> Vec<String> {
    let tier_of = |color: Color| {
        [Tier::Ground, Tier::Dim, Tier::Mid, Tier::Bright]
            .into_iter()
            .find(|&tier| shade_color(avatar.shade(tier), theme) == color)
            .unwrap_or_else(|| panic!("{color:?} is no tier's gray"))
            .symbol()
    };
    let mut rows = Vec::new();
    for dy in 0..2 {
        let cells: Vec<_> = (x..x + 4).map(|cx| &buffer[(cx, y + dy)]).collect();
        assert!(cells.iter().all(|cell| cell.symbol() == "▀"));
        rows.push(cells.iter().map(|cell| tier_of(cell.fg)).collect());
        rows.push(cells.iter().map(|cell| tier_of(cell.bg)).collect());
    }
    rows
}

#[test]
fn each_avatar_is_its_authors_pooled_trace_in_half_blocks_night_and_day() {
    let (mut app, times) = answered_channel_chat();
    let gutter = crate::view::chat::AVATAR_GUTTER;
    for theme in [Theme::cyber(), Theme::day()] {
        let buffer = render_in(&mut app, &theme);
        for (name, human, at_ms) in [("You", true, times[0]), ("WK1", false, times[2])] {
            let header = format!("{name} {}", shown_time(at_ms));
            let y = row_of(&buffer, &header);
            let (x, _) = find_cell(&buffer, y, &header).expect("the header");
            let avatar = Avatar::of(name, human);
            let drawn = drawn_pooled(&buffer, (x - gutter, y), (&avatar, &theme));
            let want: Vec<String> = (avatar.pooled().iter())
                .map(|line| line.iter().map(|tier| tier.symbol()).collect())
                .collect();
            assert_eq!(drawn, want, "{name} in {}", theme.name);
            if let Some(vector) = Vector::of(name) {
                assert_eq!(drawn, vector.pooled.map(String::from).to_vec(), "{name}");
            }
            // Only the theme's five chat grays.
            let grays = [
                theme.colors.background,
                theme.colors.surface,
                theme.colors.faint,
                theme.colors.muted,
                theme.colors.text,
            ];
            for (cx, cy) in (0..4).flat_map(|dx| [(x - gutter + dx, y), (x - gutter + dx, y + 1)]) {
                let cell = &buffer[(cx, cy)];
                assert!(
                    grays.contains(&cell.fg) && grays.contains(&cell.bg),
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn the_terminal_draws_the_docs_vectors_as_half_blocks() {
    let theme = test_theme();
    for vector in VECTORS {
        let avatar = vector.avatar();
        let mut buffer = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 12, 2));
        let column = ratatui::layout::Rect::new(6, 0, 6, 2);
        let rows = [
            (0, (AvatarRow::Top, avatar)),
            (1, (AvatarRow::Bottom, avatar)),
        ];
        paint_avatars(&mut buffer, (column, 6), &rows, &theme);
        let drawn = drawn_pooled(&buffer, (0, 0), (&avatar, &theme));
        assert_eq!(
            drawn,
            vector.pooled.map(String::from).to_vec(),
            "{}",
            vector.sender
        );
        // The human's tile is light: its ground is the chat's text gray.
        let ground = shade_color(avatar.ground(), &theme);
        let want = if vector.human {
            theme.colors.text
        } else {
            theme.colors.surface
        };
        assert_eq!(ground, want, "{}", vector.sender);
    }
}

#[test]
fn a_header_due_to_change_draws_the_screen_again_once() {
    let (mut app, _) = answered_channel_chat();
    // On a held clock: nothing else falls due between the ticks (the
    // bar's wait for a plan never sent), however long the machine takes.
    app.hold_frame_time();
    render_rows(&mut app, 120);
    // Today's times take their date at midnight.
    let due = app.chat.time_due.expect("a header on screen that changes");
    let left = due.saturating_duration_since(Instant::now());
    assert!(left <= Duration::from_secs(24 * 3600), "{left:?}");

    app.take_redraw();
    app.chat.time_due = Some(Instant::now() + Duration::from_secs(60));
    app.tick();
    assert!(!app.take_redraw(), "not before it is due");
    app.chat.time_due = Some(Instant::now() - Duration::from_secs(1));
    app.tick();
    assert!(app.take_redraw(), "once it is due");
    app.tick();
    assert!(
        !app.take_redraw(),
        "once, until the next draw notes the next"
    );
}
