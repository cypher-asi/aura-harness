//! The Aura theme: the look of the AURA app, from its style guide
//! (`repos/zui/docs/styleguide.md`), over the kit's rules.
//!
//! Its colours are the night palette, `cyber` ([`Palette::CYBER`]): a
//! graphite page, panels outlined in a thin gray line, five grays for
//! text and one green accent, `#01f4cb`. Labels, tabs and code are set
//! in Geist Mono ([`FONT_MONO`], `Family::Mono`), body text and prose in
//! Inter ([`FONT_SANS`], `Family::Sans`), all regular. Spacing counts
//! columns; corners are 3 px ([`RADIUS`]), square in a terminal.
//!
//! [`theme`] is the theme in terminal cells. A front end that draws
//! pixels extends it with [`window_lengths`] and [`type_scale`] at its
//! font's size, and another palette of the app swaps its colours in
//! through [`Palette::tokens`] or [`Palette::roles`], the one table from
//! a colour role to its token.

mod palette;
mod sizes;

#[cfg(test)]
mod tests;

pub use palette::*;
pub use sizes::{
    type_scale, window_lengths, TextSize, TypeScale, COPIED, FOLD, FONT_MONO, FONT_SANS,
    MENU_MIN_COLUMNS, RADIUS, RADIUS_PANEL, TOOLTIP_DELAY,
};

use crate::style::{Theme, Tokens};

/// The theme's name.
pub const NAME: &str = "aura";

/// Aura's tokens in cells, in the night palette.
#[must_use]
pub fn tokens() -> Tokens {
    let mut tokens = Palette::CYBER.tokens();
    tokens.extend(&sizes::cells());
    tokens.extend(&type_scale(&TypeScale::CELLS));
    tokens.extend(&sizes::motion());
    tokens
}

/// The Aura theme: the kit's rules over [`tokens`].
#[must_use]
pub fn theme() -> Theme {
    Theme::new(NAME, tokens(), super::sheet())
}
