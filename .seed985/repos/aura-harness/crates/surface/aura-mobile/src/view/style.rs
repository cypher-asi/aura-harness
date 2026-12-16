//! The phone's look: Aura's palette (`repos/zui/docs/styleguide.md`) in
//! points, sized for touch, over the kit's rules, and the rules of the
//! app's own classes.

use zui::style::token::*;
use zui::style::{
    Declarations as D, Family, Selector as S, StyleSheet, TextStyle, Theme, Token, TokenValue,
    Tokens, Weight,
};
use zui::Color;

/// The page, `color.bg`.
pub const BACKGROUND: Color = Color::rgb(0x19, 0x19, 0x19);

/// Room around the screen's content, and inside a card.
pub(crate) const PAD: f32 = 16.0;
pub(crate) const CARD_PAD: f32 = 10.0;

/// A list row: one tap target with two lines' room.
pub(crate) const SIZE_PHONE_ROW: Token = Token::new("size.phone-row");
/// The screen's title.
pub(crate) const TYPE_PHONE_TITLE: Token = Token::new("type.phone-title");
/// Who wrote an entry, times, counts.
pub(crate) const TYPE_PHONE_META: Token = Token::new("type.phone-meta");

pub(crate) const SCREEN: &str = "phone-screen";
pub(crate) const HEADER: &str = "phone-header";
pub(crate) const TITLE: &str = "phone-title";
pub(crate) const SUBTITLE: &str = "phone-subtitle";
pub(crate) const NOTICE: &str = "phone-notice";
pub(crate) const EMPTY: &str = "phone-empty";
pub(crate) const LIST: &str = "phone-list";
pub(crate) const FORM: &str = "phone-form";
pub(crate) const BUBBLE: &str = "phone-bubble";
pub(crate) const AUTHOR: &str = "phone-author";
pub(crate) const LINE: &str = "phone-line";
pub(crate) const APPROVAL: &str = "phone-approval";
pub(crate) const ACTIONS: &str = "phone-actions";
pub(crate) const COMPOSER: &str = "phone-composer";
pub(crate) const TIMELINE: &str = "phone-timeline";

/// A bubble of the user's own words.
pub(crate) const MINE: &str = "mine";
/// A bubble of a tool call, or the reply being written.
pub(crate) const QUIET: &str = "quiet";
/// The button that does the screen's main thing.
pub(crate) const PRIMARY: &str = "phone-primary";

/// The body text style; lines of a bubble are laid out in it.
pub(crate) const BODY: TextStyle = TextStyle {
    size: 16.0,
    line: 1.35,
    family: Family::Sans,
    weight: Weight::Regular,
    caps: false,
};

/// The meta text style: authors, notices, subtitles.
pub(crate) const META: TextStyle = TextStyle {
    size: 13.0,
    line: 1.25,
    family: Family::Sans,
    weight: Weight::Regular,
    caps: false,
};

const fn sans(size: f32, weight: Weight, caps: bool) -> TokenValue {
    TokenValue::Type(TextStyle {
        size,
        line: 1.25,
        family: Family::Sans,
        weight,
        caps,
    })
}

fn colors() -> Tokens {
    let color = |hex: u32| {
        let [_, r, g, b] = hex.to_be_bytes();
        TokenValue::Color(Color::rgb(r, g, b))
    };
    Tokens::new()
        .with(COLOR_BACKGROUND, TokenValue::Color(BACKGROUND))
        .with(COLOR_SURFACE, color(0x24_24_24))
        .with(COLOR_SURFACE_HOVER, color(0x2e_2e_2e))
        .with(COLOR_SELECTION, color(0x38_38_38))
        .with(COLOR_ON_SELECTION, color(0xff_ff_ff))
        .with(COLOR_BORDER, color(0x5a_5a_5a))
        .with(COLOR_TEXT, color(0xf2_f2_f2))
        .with(COLOR_TEXT_MUTED, color(0x80_80_80))
        .with(COLOR_TEXT_FAINT, color(0x5a_5a_5a))
        .with(COLOR_ACCENT, color(0x01_f4_cb))
        .with(COLOR_ON_ACCENT, color(0x19_19_19))
        .with(COLOR_SUCCESS, color(0x01_f4_cb))
        .with(COLOR_WARNING, color(0x01_f4_cb))
        .with(COLOR_ERROR, color(0xe0_6c_75))
}

fn sizes() -> Tokens {
    let length = TokenValue::Length;
    Tokens::new()
        .with(SPACE_XS, length(4.0))
        .with(SPACE_S, length(8.0))
        .with(SPACE_M, length(PAD))
        .with(SPACE_L, length(24.0))
        .with(RADIUS_BUTTON, length(8.0))
        .with(RADIUS_CARD, length(12.0))
        .with(BORDER_WIDTH, length(1.0))
        .with(SIZE_ICON, length(20.0))
        .with(SIZE_ICON_BUTTON, length(44.0))
        .with(SIZE_ROW, length(44.0))
        .with(SIZE_INPUT, length(44.0))
        .with(SIZE_MENU_MIN_WIDTH, length(200.0))
        .with(SIZE_PHONE_ROW, length(60.0))
        .with(TYPE_BODY, TokenValue::Type(BODY))
        .with(TYPE_PROSE, TokenValue::Type(BODY))
        .with(TYPE_LABEL, sans(15.0, Weight::Medium, false))
        .with(TYPE_HEADING, sans(13.0, Weight::Medium, true))
        .with(TYPE_PHONE_TITLE, sans(20.0, Weight::Bold, false))
        .with(TYPE_PHONE_META, TokenValue::Type(META))
}

/// The phone's theme: the kit's, with Aura's palette and touch sizes,
/// and the app's rules.
#[must_use]
pub fn theme() -> &'static Theme {
    static THEME: std::sync::OnceLock<Theme> = std::sync::OnceLock::new();
    THEME.get_or_init(|| {
        let mut tokens = colors();
        tokens.extend(&sizes());
        let mut sheet = kit_overrides();
        sheet.extend(&rules());
        zui::kit::theme().extend("aura-phone", &tokens, &sheet)
    })
}

/// The kit's components at the phone's sizes.
fn kit_overrides() -> StyleSheet {
    use zui::kit::{button, list_row, text_input};
    StyleSheet::new()
        .rule(
            S::class(list_row::CLASS),
            D::new()
                .height(SIZE_PHONE_ROW)
                .fill(COLOR_SURFACE)
                .radius(RADIUS_CARD)
                .padding_x(SPACE_M),
        )
        .rule(S::class(list_row::META), D::new().text(COLOR_ACCENT))
        .rule(S::class(text_input::CLASS), D::new().padding_x(SPACE_M))
        .rule(
            S::class(button::CLASS).variant(PRIMARY),
            D::new()
                .fill(COLOR_ACCENT)
                .text(COLOR_ON_ACCENT)
                .padding_x(SPACE_M),
        )
}

fn rules() -> StyleSheet {
    let mut sheet = StyleSheet::new()
        .rule(
            S::class(SCREEN),
            D::new()
                .fill(COLOR_BACKGROUND)
                .padding_x(SPACE_M)
                .gap(SPACE_S),
        )
        .rule(S::class(HEADER), D::new().height(SIZE_ROW).gap(SPACE_S))
        .rule(
            S::class(TITLE),
            D::new().text(COLOR_TEXT).type_style(TYPE_PHONE_TITLE),
        )
        .rule(
            S::class(SUBTITLE),
            D::new().text(COLOR_TEXT_MUTED).type_style(TYPE_PHONE_META),
        )
        .rule(
            S::class(NOTICE),
            D::new().text(COLOR_ERROR).type_style(TYPE_PHONE_META),
        )
        .rule(
            S::class(EMPTY),
            D::new().text(COLOR_TEXT_MUTED).type_style(TYPE_BODY),
        )
        .rule(S::class(LIST), D::new().gap(SPACE_S))
        .rule(S::class(FORM), D::new().gap(SPACE_M).padding_y(SPACE_L));
    sheet.extend(&timeline_rules());
    sheet
}

fn timeline_rules() -> StyleSheet {
    StyleSheet::new()
        .rule(S::class(TIMELINE), D::new().gap(SPACE_S))
        .rule(
            S::class(BUBBLE),
            D::new()
                .fill(COLOR_SURFACE)
                .radius(RADIUS_CARD)
                .padding(CARD_PAD)
                .gap(2.0),
        )
        .rule(
            S::class(BUBBLE).variant(MINE),
            D::new().fill(COLOR_SELECTION),
        )
        .rule(
            S::class(BUBBLE).variant(QUIET),
            D::new().fill(COLOR_BACKGROUND),
        )
        .rule(
            S::class(AUTHOR),
            D::new().text(COLOR_TEXT_MUTED).type_style(TYPE_PHONE_META),
        )
        .rule(
            S::class(LINE),
            D::new().text(COLOR_TEXT).type_style(TYPE_BODY),
        )
        .rule(
            S::class(APPROVAL),
            D::new()
                .border(BORDER_WIDTH, COLOR_ACCENT)
                .radius(RADIUS_CARD)
                .padding(CARD_PAD)
                .gap(SPACE_S),
        )
        .rule(S::class(ACTIONS), D::new().gap(SPACE_S))
        .rule(S::class(COMPOSER), D::new().gap(SPACE_S).padding_y(SPACE_S))
}
