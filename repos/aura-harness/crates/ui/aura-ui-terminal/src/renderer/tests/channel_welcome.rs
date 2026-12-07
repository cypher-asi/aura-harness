//! An empty channel's chat: its slug as a banner over its coordinator's
//! welcome, until the channel has something in it.

use super::channels::channels_app;
use super::*;
use crate::events::ChannelCommand;
use crate::events::{ChannelPostAuthor, ChannelPostView, UiCommand};

/// The channels app with `#zode` open on its coordinator's chat.
fn empty_channel() -> crate::App {
    let mut app = channels_app();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    app
}

/// Whether `row` is a banner row: the Sub-Zero style's slanted strokes,
/// or the block font's half-block or full-block pixels. An avatar beside
/// a message, four half blocks a blank or two left of the text, is not.
fn is_banner_row(row: &str) -> bool {
    let row = without_avatars(row);
    row.contains("\\/_") || row.contains("/\\ ") || row.contains("██") || row.contains('▀')
}

/// `row` with each avatar's four half blocks, a space before them and
/// text two blanks after them, blanked out.
fn without_avatars(row: &str) -> String {
    let chars: Vec<char> = row.chars().collect();
    let mut out = chars.clone();
    for at in 1..chars.len().saturating_sub(6) {
        let avatar = chars[at - 1] == ' '
            && chars[at..at + 4].iter().all(|&c| c == '▀')
            && chars[at + 4..at + 6] == [' ', ' ']
            && chars.get(at + 6).is_some_and(|c| !c.is_whitespace());
        if avatar {
            out[at..at + 4].fill(' ');
        }
    }
    out.into_iter().collect()
}

/// Whether `rows` show the banner.
fn shows_banner(rows: &[String]) -> bool {
    rows.iter().any(|row| is_banner_row(row))
}

#[test]
fn an_empty_channel_shows_its_slug_as_a_banner_over_the_welcome() {
    let mut app = empty_channel();
    let rows = render_rows_sized(&mut app, 140, 40);
    let screen = rows.join("\n");
    assert!(shows_banner(&rows), "{screen}");
    let row_with = |needle: &str| {
        rows.iter()
            .position(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{screen}"))
    };
    let welcome = row_with("Welcome to #zode: Ship it.");
    let start = row_with("I'm Coordinator, the coordinator.");
    let hint = row_with("Mention a member with @CODE");
    let art = rows.iter().position(|row| is_banner_row(row)).unwrap();
    // A wide chat draws the Sub-Zero style: the first stroked row is its
    // row 1, which `zode`'s `z` opens.
    assert!(rows[art].contains("/\\___  \\"), "{screen}");
    assert!(art < welcome && welcome < start && start < hint, "{screen}");
}

#[test]
fn the_welcome_is_prose_and_its_banner_stays_on_the_grid() {
    #[allow(clippy::cast_precision_loss)]
    fn half(text: &str, _: ratatui::style::Modifier) -> f32 {
        text.chars().count() as f32 / 2.0
    }

    let mut app = empty_channel();
    app.set_prose_measure(half);
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 40)).unwrap();
    let frame = terminal
        .draw(|frame| super::super::render(frame, &mut app, &test_theme()))
        .unwrap();
    let rows = app.prose_rows();
    let texts: Vec<String> = rows
        .iter()
        .map(|row| {
            (row.x..row.x + row.width)
                .map(|x| frame.buffer[(x, row.y)].symbol())
                .collect()
        })
        .collect();
    assert_eq!(texts[0], "Welcome to #zode: Ship it.", "{texts:#?}");
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("Mention a member")),
        "the hint too: {texts:#?}"
    );
    for (row, text) in rows.iter().zip(&texts) {
        assert!(
            text.chars().count() > usize::from(row.width) * 3 / 2,
            "packed into the cells the face covers: {text:?}"
        );
    }
    assert!(!shows_banner(&texts), "{texts:#?}");
    let screen: Vec<String> = (0..40)
        .map(|y| (0..140).map(|x| frame.buffer[(x, y)].symbol()).collect())
        .collect();
    assert!(shows_banner(&screen), "{}", screen.join("\n"));
}

#[test]
fn the_repo_setup_refresh_leaves_the_welcome_until_the_first_post() {
    let mut app = empty_channel();
    let assert_welcome = |app: &mut crate::App| {
        let rows = render_rows_sized(app, 140, 40);
        assert!(
            shows_banner(&rows) && rows.iter().any(|r| r.contains("Welcome to #zode")),
            "{}",
            rows.join("\n")
        );
    };
    assert_welcome(&mut app);
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".into(),
        posts: vec![],
    }));
    app.process_command(UiCommand::LoadConversation(vec![]));
    assert_welcome(&mut app);
    app.process_command(UiCommand::Channel(ChannelCommand::RepoNotice(Ok(
        "The channel uses the repo in /site".into(),
    ))));
    app.process_command(UiCommand::Channel(ChannelCommand::RepoSetups(vec![])));
    assert_welcome(&mut app);
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![ChannelPostView {
            seq: 1,
            author: ChannelPostAuthor::User,
            text: "first message here".to_string(),
            at_ms: 1000,
            ..ChannelPostView::default()
        }],
    }));
    let rows = render_rows_sized(&mut app, 140, 40);
    let screen = rows.join("\n");
    assert!(screen.contains("first message here"), "{screen}");
    assert!(!screen.contains("Welcome to #zode"), "{screen}");
    assert!(!shows_banner(&rows), "{screen}");
}

#[test]
fn a_members_own_chat_shows_no_welcome() {
    let mut app = channels_app();
    app.process_command(UiCommand::SetActiveAgent("wk".to_string()));
    app.open_channel_by_id("c1");
    let screen = render_rows_sized(&mut app, 140, 40).join("\n");
    assert!(!screen.contains("Welcome to #zode"), "{screen}");
}

#[test]
fn a_narrow_or_short_screen_keeps_the_layout() {
    for (width, height) in [(140, 12), (90, 30), (60, 20), (40, 16), (24, 10)] {
        let mut app = empty_channel();
        let rows = render_rows_sized(&mut app, width, height);
        assert_eq!(rows.len(), usize::from(height));
        for row in &rows {
            assert_eq!(row.chars().count(), usize::from(width), "{row:?}");
        }
        // The panels' frames still close on the last rows.
        let screen = rows.join("\n");
        assert!(screen.contains('└'), "{width}x{height}:\n{screen}");
    }
}
