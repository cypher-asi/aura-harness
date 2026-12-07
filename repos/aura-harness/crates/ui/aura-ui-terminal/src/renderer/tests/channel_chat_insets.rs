//! A channel's chat runs full width with nine columns of padding per side
//! (three in narrow bodies); an agent's own chat, a
//! channel member's too, keeps its narrower, centered reading column.

use super::channel_member_chat::channels_app_with_events;
use super::*;
use crate::components::{MessageRole, ROW_INSET};
use crate::design::{ICON_COLUMNS, ICON_GAP};
use crate::events::{MessageData, TodoState, UiCommand};
use crate::renderer::chat_panel::{terminal_text_area, TextInset};
use crate::view::chat::AVATAR_GUTTER;
use ratatui::buffer::Buffer;

const WIDTH: u16 = 140;

/// A to-do in progress and a message in the chat on screen.
fn load(app: &mut crate::App) {
    app.process_command(UiCommand::SetTodos(vec![todo(
        "Write the lexer",
        TodoState::InProgress,
    )]));
    app.process_command(UiCommand::LoadConversation(vec![MessageData::new(
        MessageRole::Assistant,
        "the parser is fixed",
    )]));
}

/// The columns of the to-do drawer's item row: its left and right
/// borders, and where its icon column starts.
struct DrawerRow {
    left_border: u16,
    right_border: u16,
    icon: u16,
}

fn drawer_row(buffer: &Buffer) -> DrawerRow {
    let y = row_of(buffer, "Write the lexer");
    let (text, _) = find_cell(buffer, y, "Write the lexer").expect("the to-do");
    let border = |x: &u16| buffer[(*x, y)].symbol() == "│";
    let left_border = (0..text).rev().find(border).expect("its left border");
    let right_border = (text..buffer.area.width)
        .find(border)
        .expect("its right border");
    let name_offset = u16::try_from(ICON_COLUMNS + ICON_GAP).unwrap();
    DrawerRow {
        left_border,
        right_border,
        icon: text - name_offset,
    }
}

/// The chat's text column, its avatar gutter put back on its left.
fn padded_chat(app: &crate::App) -> Rect {
    let text = app.areas.chat_text.expect("the chat's text column");
    Rect {
        x: text.x - AVATAR_GUTTER,
        width: text.width + AVATAR_GUTTER,
        ..text
    }
}

#[test]
fn a_channels_chat_is_inset_nine_times_the_drawers_rows() {
    let (mut app, _events) = channels_app_with_events();
    app.open_channel_by_id("c1");
    load(&mut app);
    let buffer = render_buffer(&mut app, WIDTH);
    let drawer = drawer_row(&buffer);
    let padded = padded_chat(&app);
    let row_inset = u16::try_from(ROW_INSET).unwrap();
    let channel_inset = 9 * row_inset;

    assert_eq!(drawer.icon, drawer.left_border + 1 + row_inset);
    assert_eq!(
        padded.x,
        drawer.left_border + 1 + channel_inset,
        "avatars start nine row insets in"
    );
    assert_eq!(
        padded.right(),
        drawer.right_border - channel_inset,
        "the same blank before the right border"
    );
    // The avatar is drawn where the column says.
    let y = row_of(&buffer, "the parser is fixed") - 1;
    assert_eq!(buffer[(padded.x, y)].symbol(), "\u{2580}", "the avatar");
}

#[test]
fn a_long_channel_message_wraps_inside_both_side_insets() {
    for (width, inset, gutter) in [(WIDTH, 9, AVATAR_GUTTER), (68, 3, 0)] {
        let (mut app, _events) = channels_app_with_events();
        app.open_channel_by_id("c1");
        load(&mut app);
        let message = ["ping"; 18].join(" ");
        app.process_command(UiCommand::LoadConversation(vec![MessageData::new(
            MessageRole::Assistant,
            message.clone(),
        )]));
        let buffer = render_buffer(&mut app, width);
        let drawer = drawer_row(&buffer);
        let start = drawer.left_border + 1 + inset + gutter;
        let end = drawer.right_border - inset;
        let mut lines = Vec::new();
        for y in 0..buffer.area.height {
            if let Some((x, _)) = find_cell(&buffer, y, "ping") {
                assert_eq!(x, start, "message start at width {width}");
                assert!((end..drawer.right_border).all(|x| buffer[(x, y)].symbol() == " "));
                let line: String = (start..end).map(|x| buffer[(x, y)].symbol()).collect();
                lines.push(line.trim_end().to_owned());
            }
        }
        assert!(lines.len() > 1, "message wraps at width {width}");
        assert_eq!(lines.join(" "), message, "no clipped text at width {width}");
    }
}

/// The body inside the drawer's borders: the chat panel's, since both
/// share one column of borders.
fn body_of(drawer: &DrawerRow, rows: Rect) -> Rect {
    Rect {
        x: drawer.left_border + 1,
        width: drawer.right_border - drawer.left_border - 1,
        ..rows
    }
}

#[test]
fn an_agents_chat_keeps_its_reading_column() {
    let mut app = crate::App::new();
    load(&mut app);
    let buffer = render_buffer(&mut app, WIDTH);
    let drawer = drawer_row(&buffer);
    let padded = padded_chat(&app);
    let want = terminal_text_area(body_of(&drawer, padded), TextInset::Agent);
    assert_eq!(padded, want);
    assert!(padded.x > drawer.icon, "inset past the drawer's rows");
}

#[test]
fn a_channel_members_own_chat_keeps_the_agents_column() {
    let (mut app, _events) = channels_app_with_events();
    app.open_channel_by_id("c1");
    app.process_command(UiCommand::SetActiveAgent("wk".to_string()));
    assert_eq!(app.active_agent_id(), "wk");
    load(&mut app);
    let buffer = render_buffer(&mut app, WIDTH);
    let drawer = drawer_row(&buffer);
    let padded = padded_chat(&app);
    let want = terminal_text_area(body_of(&drawer, padded), TextInset::Agent);
    assert_eq!(padded, want);
}
