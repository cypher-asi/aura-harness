//! The reply card's look: the card's fill, under its lines, from the
//! aura theme. Its lines carry their own colours (`view.rs`): the edges
//! in `card_border`, the words in `muted` and `text`.

use crate::design::card_fill;
use crate::zui_look::TermColors;
use crate::Theme;
use zui::style::{Declarations, Selector, StyleSheet, Token, TokenValue, Tokens};

/// The card's fill.
const FILL: Token = Token::new("aura.reply-card.fill");

/// The class of the card's box.
pub(super) const CARD: &str = "reply-card";

/// The tokens the rules name, in `theme`'s colours.
pub(super) fn tokens(theme: &Theme, colors: &mut TermColors) -> Tokens {
    Tokens::new().with(FILL, TokenValue::Color(colors.color(card_fill(theme))))
}

/// The card's rules: its box covers what is under it in the card's fill.
pub(super) fn rules() -> StyleSheet {
    StyleSheet::new().rule(Selector::class(CARD), Declarations::new().fill(FILL))
}
