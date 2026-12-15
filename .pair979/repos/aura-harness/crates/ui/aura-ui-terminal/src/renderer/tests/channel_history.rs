//! The HISTORY side tab of a channel: the user's messages, newest first,
//! each one summarized when long and a jump back to it in the chat.

use super::channels::channels_app;
use super::*;
use crate::app::{PaneTab, SidePanelTab};
use crate::events::ChannelCommand;
use crate::events::{ChannelPostAuthor, ChannelPostView, MessageData, UiCommand};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::backend::TestBackend;

const LONG: &str = "Please make every link in the footer open in a new tab, and while you \
                    are there check the privacy link points at the new policy page as well";

fn post(seq: u64, author: ChannelPostAuthor, text: &str) -> ChannelPostView {
    ChannelPostView {
        seq,
        author,
        text: text.to_string(),
        // 2024-01-02 on the reader's clock, long before today: shown with
        // its date.
        at_ms: crate::wall_clock::local_ms(2024, 1, 2, (12, 53, 20)) + seq * 60_000,
        ..ChannelPostView::default()
    }
}

fn worker() -> ChannelPostAuthor {
    ChannelPostAuthor::Agent {
        id: "wk".to_string(),
        code: Some("WK1".to_string()),
        name: "Worker".to_string(),
    }
}

/// `#zode` open on its coordinator's chat, with `posts` and a long
/// conversation before them, on the HISTORY tab.
pub(super) fn history_app(posts: Vec<ChannelPostView>) -> crate::App {
    let mut app = channels_app();
    // On a held clock: a jump's flash lasts as long as the test says,
    // however long the machine takes between the frame that lit it and
    // the test's look at it.
    app.hold_frame_time();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    let filler: Vec<MessageData> = (0..80)
        .map(|n| MessageData {
            // After every post: the posts are far back in the chat.
            timestamp_ms: Some(1_704_300_000_000 + n),
            ..MessageData::new(
                crate::components::MessageRole::Assistant,
                format!("note {n}"),
            )
        })
        .collect();
    app.process_command(UiCommand::LoadConversation(filler));
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts,
    }));
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelHistory));
    app
}

pub(super) fn three_posts() -> Vec<ChannelPostView> {
    vec![
        post(1, ChannelPostAuthor::User, "Kick off the footer work"),
        post(2, worker(), "On it, reading the footer"),
        post(3, ChannelPostAuthor::User, LONG),
    ]
}

fn row_with(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
}

/// Click the first cell showing `text` on the screen drawn 160 by 40.
fn click_text(app: &mut crate::App, text: &str) {
    let rows = render_rows_sized(app, 160, 40);
    let y = row_with(&rows, text);
    let x = char_column(&rows[y], text);
    let at = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

/// The side panel's column of `rows`, from the column of its tab bar.
fn panel(rows: &[String]) -> Vec<String> {
    let (bar, _) = header_bar(rows, "QUEUE");
    // The panel's border is left of MEMBERS, whatever its label's width.
    let at = char_column(&rows[bar], "QUEUE").saturating_sub(10);
    rows.iter()
        .map(|row| row.chars().skip(at).collect())
        .collect()
}

#[test]
fn test_history_lists_only_the_users_messages_newest_first_with_their_time() {
    let mut app = history_app(three_posts());
    let rows = panel(&render_rows_sized(&mut app, 160, 50));
    let newest = row_with(&rows, "Please make every link");
    let oldest = row_with(&rows, "Kick off the footer work");
    assert!(newest < oldest, "{}", rows.join("\n"));
    assert!(
        rows[oldest + 1].contains("01-02"),
        "the date of an older day: {}",
        rows[oldest + 1]
    );
    assert!(
        !rows.iter().any(|row| row.contains("Your messages")),
        "no heading, as MEMBERS has none"
    );
    assert!(
        !rows.iter().any(|row| row.contains("On it, reading")),
        "agents' posts aren't listed"
    );
}

#[test]
fn test_history_rows_read_like_members_rows() {
    use ratatui::style::Modifier;
    let mut app = history_app(three_posts());
    let rows = panel(&render_rows_sized(&mut app, 160, 50));
    let oldest = row_with(&rows, "Kick off the footer work");
    let text = &rows[oldest];
    let mark = text.find('●').expect("the dot in the icon column");
    assert!(!text.contains('→') && !text.contains('#'), "{text:?}");
    let words = text.find("Kick off").unwrap();
    assert_eq!(text[mark + '●'.len_utf8()..words].trim(), "", "{text:?}");
    let detail = &rows[oldest + 1];
    assert!(detail.contains("· to members"), "{detail:?}");
    let when = detail.find("01-02").expect("the time");
    assert_eq!(
        rows[oldest][..words].chars().count(),
        detail[..when].chars().count(),
        "the detail starts under the text"
    );

    let buffer = {
        let mut terminal = ratatui::Terminal::new(TestBackend::new(160, 50)).unwrap();
        terminal
            .draw(|frame| super::super::render(frame, &mut app, &test_theme()))
            .unwrap();
        terminal.backend().buffer().clone()
    };
    let theme = test_theme();
    let y = row_of(&buffer, "Kick off the footer work");
    let (x, style) = find_cell(&buffer, y, "Kick off the footer work").unwrap();
    assert_eq!(style.fg, Some(theme.colors.list_primary));
    let (_, time) = find_cell(&buffer, y + 1, "01-02").unwrap();
    assert_eq!(time.fg, Some(theme.colors.list_secondary));
    for row in y.saturating_sub(4)..y + 2 {
        for column in x - 4..x + 20 {
            let cell = &buffer[(column, row)];
            assert!(
                !cell.modifier.contains(Modifier::BOLD),
                "bold at {column},{row}"
            );
        }
    }
}

#[test]
fn a_typed_message_and_a_plan_request_say_where_they_went() {
    use crate::app::{HistoryItem, HistoryKind};
    let mut channel = channels_app().channels()[0].clone();
    channel.members[0].code = Some("RUS3".to_string());
    let planner = channel.members[0].id.clone();
    let item = |kind, planner: Option<String>| HistoryItem {
        seq: 1,
        kind,
        planner,
        text: "Split the lexer".to_string(),
        summary: None,
        at_ms: 0,
        landed: None,
    };
    let detail =
        |kind, planner| super::super::channel_history::detail_text(&channel, &item(kind, planner));
    assert!(detail(HistoryKind::Typed, None).ends_with("· to the coordinator"));
    assert!(detail(HistoryKind::Plan, Some(planner)).ends_with("· plan · RUS3"));
    assert!(detail(HistoryKind::Plan, Some("gone".to_string())).ends_with("· plan"));

    let landed = HistoryItem {
        kind: HistoryKind::Merge,
        landed: Some(crate::app::LandedMerge {
            entry: "q1".to_string(),
            target: "main".to_string(),
            agent: Some("RUS3".to_string()),
        }),
        ..item(HistoryKind::Merge, None)
    };
    let merged = super::super::channel_history::detail_text(&channel, &landed);
    assert!(merged.ends_with("· merged into main · RUS3"), "{merged}");
    let unsigned = HistoryItem {
        landed: landed.landed.clone().map(|merge| crate::app::LandedMerge {
            agent: None,
            ..merge
        }),
        ..landed
    };
    let merged = super::super::channel_history::detail_text(&channel, &unsigned);
    assert!(merged.ends_with("· merged into main"), "{merged}");
}

#[test]
fn test_a_long_message_is_cut_at_a_word_until_its_summary_comes() {
    let mut app = history_app(three_posts());
    let rows = panel(&render_rows_sized(&mut app, 160, 50));
    let row = &rows[row_with(&rows, "Please make every link")];
    assert!(row.contains('…'), "{row}");
    assert!(!row.contains("policy page as well"), "{row}");

    app.process_command(UiCommand::Channel(ChannelCommand::SetPostSummaries {
        channel_id: "c1".to_string(),
        summaries: vec![(3, "Footer links open in new tabs".to_string())],
    }));
    let rows = panel(&render_rows_sized(&mut app, 160, 50));
    row_with(&rows, "Footer links open in new tabs");
    // A short one shows whole, and a summary of it would be ignored.
    row_with(&rows, "Kick off the footer work");
}

#[test]
fn test_no_messages_or_merges_says_so() {
    let mut app = history_app(vec![post(1, worker(), "Hello")]);
    let screen = render_rows_sized(&mut app, 160, 50).join("\n");
    assert!(screen.contains("Nothing yet."), "{screen}");
}

#[test]
fn test_cutting_keeps_whole_words() {
    use super::super::channel_history::cut_at_word;
    assert_eq!(cut_at_word("short", 10), "short");
    assert_eq!(
        cut_at_word("make the footer links open", 16),
        "make the footer…"
    );
    assert_eq!(cut_at_word("supercalifragilistic", 8), "superca…");
}

/// How many times `needle` is on screen.
fn chat_count(rows: &[String], needle: &str) -> usize {
    rows.iter().map(|row| row.matches(needle).count()).sum()
}

/// Whether `needle` is on any of `rows`.
fn chat_shows(rows: &[String], needle: &str) -> bool {
    rows.iter().any(|row| row.contains(needle))
}

/// Draw `app` on a 160 by 40 screen.
fn draw(app: &mut crate::App) -> ratatui::buffer::Buffer {
    let mut terminal = ratatui::Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, &test_theme()))
        .unwrap();
    terminal.backend().buffer().clone()
}

#[test]
fn test_a_click_jumps_the_chat_back_to_the_message_and_lights_it() {
    let mut app = history_app(three_posts());
    let rows = render_rows_sized(&mut app, 160, 40);
    assert!(chat_shows(&rows, "note 79"), "the chat starts at its end");
    assert_eq!(
        chat_count(&rows, "Kick off the footer work"),
        1,
        "only the list has it"
    );

    click_text(&mut app, "Kick off the footer work");
    assert_eq!(app.selected_history_item(), 1, "the oldest, second");
    let buffer = draw(&mut app);
    let rows = buffer_rows(&buffer);
    assert!(
        !chat_shows(&rows, "note 79"),
        "the chat scrolled back:\n{}",
        rows.join("\n")
    );
    // Flashed: the message's text cell in the chat takes the accent with
    // dark ink on it, the text selection's colours.
    let cell = jumped_cell(&buffer, "Kick off the footer work");
    let (fill, ink) = test_theme().colors.text_selection();
    assert_eq!((cell.bg, cell.fg), (fill, ink), "{}", rows.join("\n"));
    assert!(app.chat_flash().is_some());
}

/// The rows of `buffer` as text.
fn buffer_rows(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// Click the rightmost cell starting `text` on the screen drawn 160 by
/// 40: the HISTORY list's, right of the chat.
fn click_in_list(app: &mut crate::App, text: &str) {
    let rows = render_rows_sized(app, 160, 40);
    let (y, x) = (rows.iter().enumerate())
        .filter_map(|(y, row)| {
            let at = row.rfind(text)?;
            Some((y, row[..at].chars().count()))
        })
        .max_by_key(|&(_, x)| x)
        .unwrap_or_else(|| panic!("no {text:?} in:\n{}", rows.join("\n")));
    let at = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

/// The chat's cell of the first character of `needle`: the leftmost on
/// screen, as the chat is left of the HISTORY list.
fn jumped_cell(buffer: &ratatui::buffer::Buffer, needle: &str) -> ratatui::buffer::Cell {
    let rows = buffer_rows(buffer);
    let y = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.contains(needle))
        .map(|(y, _)| y)
        .min_by_key(|&y| char_column(&rows[y], needle))
        .unwrap();
    let x = char_column(&rows[y], needle);
    buffer[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())].clone()
}

#[test]
fn test_the_jump_flash_clears_on_its_own_and_a_repeat_click_restarts_it() {
    use crate::design::JUMP_FLASH;
    let needle = "Kick off the footer work";
    let (fill, ink) = test_theme().colors.text_selection();
    let mut app = history_app(three_posts());
    click_text(&mut app, needle);
    let lit = jumped_cell(&draw(&mut app), needle);
    assert_eq!((lit.bg, lit.fg), (fill, ink), "flashed");

    app.age_chat_flash(JUMP_FLASH);
    assert!(app.chat_flash().is_none());
    assert!(!app.chat_jumping(), "nothing left to redraw for");
    let cleared = jumped_cell(&draw(&mut app), needle);
    assert_ne!(cleared.bg, fill, "back to the message's own look");
    assert_ne!(cleared.fg, ink);

    // The chat shows the message now too: click the list's, rightmost.
    click_in_list(&mut app, needle);
    let again = jumped_cell(&draw(&mut app), needle);
    assert_eq!(
        (again.bg, again.fg),
        (fill, ink),
        "a repeat click flashes it again"
    );
    let flash = app.chat_flash().expect("lit again");
    assert!((flash.strength(flash.started) - 1.0).abs() < f32::EPSILON);
}

#[test]
fn test_a_click_on_an_item_jumps_and_the_wheel_moves_only_the_list() {
    let posts: Vec<ChannelPostView> = (1..=30)
        .map(|seq| {
            post(
                seq,
                ChannelPostAuthor::User,
                &format!("message number {seq}"),
            )
        })
        .collect();
    let mut app = history_app(posts);
    let rows = render_rows_sized(&mut app, 160, 40);
    let y = row_with(&rows, "message number 29");
    let x = char_column(&rows[y], "message number 29");
    let (x, y) = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y));
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), (x, y));
    assert_eq!(app.selected_history_item(), 1);
    assert!(app.chat_jumping(), "the jump is on its way");

    let before = app.selected_history_item();
    for _ in 0..3 {
        mouse_at(&mut app, MouseEventKind::ScrollDown, (x, y));
    }
    let rows = panel(&render_rows_sized(&mut app, 160, 40));
    assert_eq!(
        app.selected_history_item(),
        before,
        "the wheel leaves the highlight"
    );
    // Only the list's column: the chat shows the messages too.
    assert!(
        !chat_shows(&rows, "message number 30"),
        "the list scrolled:\n{}",
        rows.join("\n")
    );
}

#[test]
fn test_a_jump_from_a_members_chat_goes_back_to_the_channels() {
    let mut app = history_app(three_posts());
    // The worker's own chat is on screen.
    app.process_command(UiCommand::SetActiveAgent("wk".to_string()));
    assert!(app.member_chat().is_some());
    click_text(&mut app, "Kick off the footer work");
    assert!(app.chat_jumping(), "the jump waits for the channel's chat");
}
