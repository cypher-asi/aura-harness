//! Aura's colours: the night palette (`cyber`, the app's default) as the
//! style guide names them (`docs/styleguide.md`, sections 1 to 4), and
//! [`Palette`], the colour roles a palette fills and the one table from
//! each role to the token it sets.

use crate::geom::Color;
use crate::style::token::{
    COLOR_ACCENT, COLOR_BACKGROUND, COLOR_BORDER, COLOR_ERROR, COLOR_ON_ACCENT, COLOR_ON_SELECTION,
    COLOR_SELECTION, COLOR_SUCCESS, COLOR_SURFACE, COLOR_SURFACE_HOVER, COLOR_TEXT,
    COLOR_TEXT_FAINT, COLOR_TEXT_MUTED, COLOR_WARNING,
};
use crate::style::{Token, TokenValue, Tokens};

/// `color.bg`: the page, every panel's inside, around a dialog.
pub const BACKGROUND: Color = Color::rgb(0x19, 0x19, 0x19);
/// `color.surface`: a raised surface, such as a card, code or a notice.
pub const SURFACE: Color = Color::rgb(0x24, 0x24, 0x24);
/// `color.hover`: the fill under the pointer.
pub const HOVER: Color = Color::rgb(0x2e, 0x2e, 0x2e);
/// `color.selected`: the selected row, the front window tab.
pub const SELECTED: Color = Color::rgb(0x38, 0x38, 0x38);
/// `color.line`: every panel border, rule and divider.
pub const LINE: Color = Color::rgb(0x5a, 0x5a, 0x5a);
/// `color.text-strong`: the user's own words, text on a selected fill.
pub const TEXT_STRONG: Color = Color::rgb(0xff, 0xff, 0xff);
/// `color.text`: what is read.
pub const TEXT: Color = Color::rgb(0xf2, 0xf2, 0xf2);
/// `color.text-secondary`: what is scanned, such as a list item's name.
pub const TEXT_SECONDARY: Color = Color::rgb(0xb3, 0xb3, 0xb3);
/// `color.text-muted`: meta, section headings, icons at rest.
pub const TEXT_MUTED: Color = Color::rgb(0x80, 0x80, 0x80);
/// `color.text-faint`: disabled words, the footer, finished items.
pub const TEXT_FAINT: Color = Color::rgb(0x5a, 0x5a, 0x5a);
/// `color.accent`: what is live, selected or needs the eye.
pub const ACCENT: Color = Color::rgb(0x01, 0xf4, 0xcb);
/// `color.error`: failures, as text only.
pub const ERROR: Color = Color::rgb(0xe0, 0x6c, 0x75);
/// `color.keyword`: keywords in highlighted code, and nothing else.
pub const KEYWORD: Color = Color::rgb(0xcb, 0x01, 0xf4);
/// The ink of highlighted text on its accent fill.
pub const ON_TEXT_SELECTION: Color = Color::rgb(0x00, 0x00, 0x00);

/// The guide's secondary text tier, which the kit has no token for.
pub const TEXT_SECONDARY_TOKEN: Token = Token::new("aura.color.text-secondary");

/// How many roles a palette fills.
pub const ROLES: usize = 15;

/// The colour roles of an Aura palette, in any colour type `C`: a zui
/// [`Color`] by default, or a front end's own colour (a terminal's,
/// which may be one the terminal picks) carried to the same tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Palette<C = Color> {
    pub background: C,
    pub surface: C,
    pub hover: C,
    pub selected: C,
    pub line: C,
    pub text_strong: C,
    pub text: C,
    pub text_secondary: C,
    pub text_muted: C,
    pub text_faint: C,
    pub accent: C,
    pub on_accent: C,
    pub success: C,
    pub warning: C,
    pub error: C,
}

impl Palette {
    /// The night palette, `cyber`: the app's default and the guide's.
    /// Success and warning are the accent: Aura has no amber.
    pub const CYBER: Self = Self {
        background: BACKGROUND,
        surface: SURFACE,
        hover: HOVER,
        selected: SELECTED,
        line: LINE,
        text_strong: TEXT_STRONG,
        text: TEXT,
        text_secondary: TEXT_SECONDARY,
        text_muted: TEXT_MUTED,
        text_faint: TEXT_FAINT,
        accent: ACCENT,
        on_accent: BACKGROUND,
        success: ACCENT,
        warning: ACCENT,
        error: ERROR,
    };

    /// Its colour tokens.
    #[must_use]
    pub fn tokens(&self) -> Tokens {
        self.roles()
            .into_iter()
            .fold(Tokens::new(), |tokens, (token, color)| {
                tokens.with(token, TokenValue::Color(color))
            })
    }
}

impl<C: Copy> Palette<C> {
    /// Each role's token and colour: the one place a role is given its
    /// token. A selected row is the `selected` fill with `text-strong`
    /// ink; borders are the `line` gray.
    #[must_use]
    pub const fn roles(&self) -> [(Token, C); ROLES] {
        [
            (COLOR_BACKGROUND, self.background),
            (COLOR_SURFACE, self.surface),
            (COLOR_SURFACE_HOVER, self.hover),
            (COLOR_SELECTION, self.selected),
            (COLOR_ON_SELECTION, self.text_strong),
            (COLOR_BORDER, self.line),
            (COLOR_TEXT, self.text),
            (TEXT_SECONDARY_TOKEN, self.text_secondary),
            (COLOR_TEXT_MUTED, self.text_muted),
            (COLOR_TEXT_FAINT, self.text_faint),
            (COLOR_ACCENT, self.accent),
            (COLOR_ON_ACCENT, self.on_accent),
            (COLOR_SUCCESS, self.success),
            (COLOR_WARNING, self.warning),
            (COLOR_ERROR, self.error),
        ]
    }
}
