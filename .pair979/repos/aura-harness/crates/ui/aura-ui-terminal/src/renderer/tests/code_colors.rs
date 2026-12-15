use super::*;
use crate::components::{syntax, Message, MessageRole};
use crate::themes::PURPLE;
use std::fmt::Write as _;

#[test]
fn code_drawn_plain_is_drawn_again_in_color_once_another_thread_highlights_it() {
    let mut code = String::from("```rust\n");
    for i in 0..200 {
        let _ = writeln!(code, "let colors_{i} = \"{i}\"; /* colors */");
    }
    code.push_str("```\n");
    let mut app = crate::App::new();
    // The FILES tab says it is loading 150 ms after the first frame on the
    // real clock, which draws once more: on a loaded machine that moment
    // can fall between the two ticks below.
    app.hold_loading_waits();
    app.add_message(Message::new(MessageRole::Assistant, &code));
    let last = "let colors_199";
    let color_of_last = |buffer: &ratatui::buffer::Buffer| {
        find_cell(buffer, row_of(buffer, last), last).and_then(|(_, style)| style.fg)
    };

    syntax::highlight_later(true);
    let plain = render_buffer(&mut app, 120);
    syntax::highlight_later(false);
    assert_eq!(color_of_last(&plain), Some(test_theme().colors.foreground));

    syntax::wait_for_colors();
    app.take_redraw();
    app.tick();
    assert!(app.take_redraw(), "drawn again once highlighted");
    let colored = render_buffer(&mut app, 120);
    assert_eq!(color_of_last(&colored), Some(PURPLE));
    app.tick();
    assert!(!app.take_redraw(), "and only once");
}
