//! The reply card in its cells: its lines fill the card's width, the
//! author is cut before the close button, and the excerpt is the quote's
//! first words.

use super::view::{card_lines, Look};
use super::*;
use aura_ui::reply::ReplyTo;
use unicode_width::UnicodeWidthStr;

fn text(line: &ratatui::text::Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn lines(author: &str, width: u16) -> Vec<String> {
    let theme = Theme::by_name("cyber");
    let close = close_button(false);
    let look = Look {
        theme: &theme,
        close: &close,
        hosted: false,
        icons: false,
    };
    let reply = ReplyTo::new(author, None, "\nfirst words of it\nmore");
    card_lines(&reply, width, &look).iter().map(text).collect()
}

#[test]
fn the_card_reads_who_and_what_with_the_close_button_at_its_end() {
    let shown = lines("RUS561", 40);
    assert_eq!(
        shown,
        [
            "╭──────────────────────────────────────╮",
            "│ ↩ Replying to RUS561               ✕ │",
            "│ first words of it                    │",
            "╰──────────────────────────────────────╯",
        ]
    );
}

#[test]
fn a_long_author_is_cut_and_every_line_keeps_the_cards_width() {
    for width in [MIN_WIDTH - 2, 30, 64] {
        let shown = lines(&"Very Long Coordinator Name ".repeat(4), width);
        for line in &shown {
            assert_eq!(line.width(), usize::from(width), "{line:?}");
        }
        assert!(shown[1].contains('…'), "{shown:?}");
        assert!(shown[1].ends_with(" ✕ │"), "{shown:?}");
    }
}
