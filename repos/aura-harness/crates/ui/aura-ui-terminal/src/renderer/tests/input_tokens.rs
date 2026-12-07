//! The shared chat composer's source text, accents, and attachment tokens.

use super::*;

#[test]
fn draft_links_accent_the_source_but_not_its_delimiters_or_prose() {
    let mut app = app_with_model(None);
    let parts = [
        ("café [", false),
        ("docs", true),
        ("](", false),
        ("https://x.dev", true),
        ("), see `", false),
        ("src/lib.rs", true),
        ("`!", false),
    ];
    let draft: String = parts.iter().map(|(text, _)| *text).collect();
    type_text(&mut app, &draft);
    let buffer = render_buffer(&mut app, 120);
    let row = row_of(&buffer, &draft);
    let (mut x, _) = find_cell(&buffer, row, &draft).unwrap();
    let colors = test_theme().colors;
    for (part, accent) in parts {
        let ink = if accent { colors.success } else { colors.text };
        for c in part.chars() {
            assert_eq!(buffer[(x, row)].style().fg, Some(ink), "{c} in {part}");
            x += 1;
        }
    }
}

#[test]
fn selection_overrides_the_draft_link_ink() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let mut app = app_with_model(None);
    let draft = "é https://x.dev!";
    app.handle_paste(draft);
    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    let buffer = render_buffer(&mut app, 120);
    let row = row_of(&buffer, draft);
    let (x, _) = find_cell(&buffer, row, draft).unwrap();
    let (fill, ink) = test_theme().colors.text_selection();
    for (col, c) in (x..).zip(draft.chars()) {
        let style = buffer[(col, row)].style();
        assert_eq!((style.bg, style.fg), (Some(fill), Some(ink)), "{c}");
    }
}

#[test]
fn editing_a_pasted_link_uses_source_columns_and_sends_literal_markup() {
    use crate::events::UiEvent;
    use crossterm::event::{KeyCode, KeyEvent};

    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let mut app = app_with_model(None).with_event_sender(tx);
    app.handle_paste("é [docs](https://x.dev)");
    app.handle_key(KeyEvent::from(KeyCode::Left));
    let (rows, (x, y)) = render_with_cursor(&mut app, 120);
    let row = &rows[usize::from(y)];
    assert_eq!(usize::from(x), char_column(row, ")"));
    type_text(&mut app, "/new");
    let edited = "é [docs](https://x.dev/new)";
    let buffer = render_buffer(&mut app, 120);
    let row = row_of(&buffer, edited);
    let (_, style) = find_cell(&buffer, row, "/new").unwrap();
    assert_eq!(style.fg, Some(test_theme().colors.success));
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::UserMessage { text, .. }) if text == edited));
    assert!(app.input().is_empty());
}

/// An input reading `see [image 1] and [image 7]`: the first a token,
/// the second typed with no image under it. Returns the input's row.
fn with_token(app: &mut crate::App) -> u16 {
    type_text(app, "see");
    app.attach_image(b"\x89PNG\r\n\x1a\nimage").unwrap();
    type_text(app, "and [image 7]");
    assert_eq!(app.input(), "see [image 1] and [image 7]");
    let buffer = render_buffer(app, 120);
    buffer.area.height - u16::try_from(INPUT_FROM_BOTTOM).unwrap()
}

#[test]
fn a_token_is_drawn_in_the_accent_and_a_typed_chip_is_not() {
    let mut app = app_with_model(None);
    let row = with_token(&mut app);
    let buffer = render_buffer(&mut app, 120);
    let colors = test_theme().colors;
    let (token, style) = find_cell(&buffer, row, "[image 1]").expect("the token on its row");
    for x in token..token + 9 {
        assert_eq!(
            buffer[(x, row)].style().fg,
            Some(colors.success),
            "column {x}"
        );
    }
    assert!(style.add_modifier.contains(Modifier::UNDERLINED));
    let (typed, style) = find_cell(&buffer, row, "[image 7]").expect("the typed chip");
    assert_eq!(style.fg, Some(colors.text), "plain text");
    assert_ne!(buffer[(typed + 3, row)].style().fg, Some(colors.success));
}

#[test]
fn a_press_on_a_token_opens_its_image() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let mut app = app_with_model(None);
    let row = with_token(&mut app);
    let buffer = render_buffer(&mut app, 120);
    let (typed, _) = find_cell(&buffer, row, "[image 7]").unwrap();
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (typed + 2, row),
    );
    assert!(
        app.image_viewer_position().is_none(),
        "a typed chip opens nothing"
    );
    let (token, _) = find_cell(&buffer, row, "[image 1]").unwrap();
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (token + 4, row),
    );
    assert_eq!(
        app.image_viewer_position(),
        Some((0, 1)),
        "the image viewer, at the token's image"
    );
    assert_eq!(app.input(), "see [image 1] and [image 7]");
}
