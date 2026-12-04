//! The input's attachment tokens as the terminal draws them: in the
//! accent, a chip with nothing under it as text, and a click on one
//! opens its image.

use super::*;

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
