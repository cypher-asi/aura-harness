//! The cascade, inheritance, themes and their check.

use std::time::Duration;
use zui::geom::Color;
use zui::style::token::{self, COLOR_ACCENT, COLOR_TEXT, SPACE_S};
use zui::style::{
    ComputedStyle, Declarations, Selector, State, StateSet, StyleSheet, Theme, TokenKind,
    TokenValue, Tokens,
};

const RED: Color = Color::rgb(255, 0, 0);
const GREEN: Color = Color::rgb(0, 255, 0);
const BLUE: Color = Color::rgb(0, 0, 255);

fn tokens() -> Tokens {
    Tokens::new()
        .with(COLOR_ACCENT, TokenValue::Color(BLUE))
        .with(COLOR_TEXT, TokenValue::Color(GREEN))
        .with(SPACE_S, TokenValue::Length(2.0))
}

fn sheet() -> StyleSheet {
    StyleSheet::new()
        // The state rule comes first but is more specific than both after it.
        .rule(
            Selector::class("button").on(State::Hover),
            Declarations::new().fill(RED),
        )
        .rule(
            Selector::class("button"),
            Declarations::new().fill(GREEN).padding(SPACE_S),
        )
        .rule(
            Selector::class("button").variant("primary"),
            Declarations::new().fill(COLOR_ACCENT),
        )
        .rule(
            Selector::class("button")
                .variant("primary")
                .on(State::Hover),
            Declarations::new().text(RED),
        )
}

fn theme() -> Theme {
    Theme::new("test", tokens(), sheet())
}

fn fill(theme: &Theme, variants: &[&'static str], states: StateSet) -> Option<Color> {
    theme
        .resolve(&["button"], variants, states, &ComputedStyle::default())
        .fill
}

#[test]
fn the_more_specific_rule_wins_whatever_its_order() {
    let theme = theme();
    let hover = StateSet::of(State::Hover);
    assert_eq!(fill(&theme, &[], StateSet::EMPTY), Some(GREEN));
    assert_eq!(fill(&theme, &["primary"], StateSet::EMPTY), Some(BLUE));
    assert_eq!(fill(&theme, &[], hover), Some(RED));
    // class+state beats class+variant.
    assert_eq!(fill(&theme, &["primary"], hover), Some(RED));
    let both = theme.resolve(&["button"], &["primary"], hover, &ComputedStyle::default());
    assert_eq!(both.text, RED);
    assert!(
        (both.padding.left - 2.0).abs() < f32::EPSILON,
        "kept from the class rule"
    );
}

#[test]
fn a_later_rule_wins_a_tie() {
    let sheet = StyleSheet::new()
        .rule(Selector::class("row"), Declarations::new().fill(RED))
        .rule(Selector::class("row"), Declarations::new().fill(BLUE));
    let theme = Theme::new("t", Tokens::new(), sheet);
    let style = theme.resolve(&["row"], &[], StateSet::EMPTY, &ComputedStyle::default());
    assert_eq!(style.fill, Some(BLUE));
}

#[test]
fn text_colour_and_style_are_inherited_and_the_rest_is_not() {
    let theme = theme();
    let parent = theme.resolve(
        &["button"],
        &["primary"],
        StateSet::of(State::Hover),
        &ComputedStyle::default(),
    );
    let child = theme.resolve(&["label"], &[], StateSet::EMPTY, &parent);
    assert_eq!(child.text, RED);
    assert_eq!(child.fill, None);
    assert!(child.padding.left.abs() < f32::EPSILON);
}

#[test]
fn swapping_tokens_changes_the_look_and_nothing_else() {
    let night = theme();
    let day = night.extend(
        "day",
        &Tokens::new().with(COLOR_ACCENT, TokenValue::Color(RED)),
        &StyleSheet::new(),
    );
    assert_eq!(fill(&night, &["primary"], StateSet::EMPTY), Some(BLUE));
    assert_eq!(fill(&day, &["primary"], StateSet::EMPTY), Some(RED));
    assert_eq!(day.name, "day");
    assert_eq!(day.sheet, night.sheet);
}

#[test]
fn an_extending_sheet_overrides_on_ties() {
    let app = theme().extend(
        "app",
        &Tokens::new(),
        &StyleSheet::new().rule(Selector::class("button"), Declarations::new().fill(BLUE)),
    );
    assert_eq!(fill(&app, &[], StateSet::EMPTY), Some(BLUE));
}

#[test]
fn check_lists_missing_and_mistyped_tokens() {
    assert!(theme().check().is_empty());
    let sheet = StyleSheet::new()
        .rule(
            Selector::class("a"),
            Declarations::new().fill(token::COLOR_ERROR),
        )
        .rule(
            Selector::class("b"),
            Declarations::new().radius(COLOR_ACCENT),
        );
    let missing = Theme::new("t", tokens(), sheet).check();
    assert_eq!(missing.len(), 2, "{missing:?}");
    assert_eq!(missing[0].token, token::COLOR_ERROR);
    assert_eq!(missing[1].kind, TokenKind::Length);
    assert_eq!(missing[1].class, "b");
}

#[test]
fn a_missing_token_falls_back() {
    let sheet = StyleSheet::new().rule(
        Selector::class("a"),
        Declarations::new()
            .fill(token::COLOR_ERROR)
            .radius(token::RADIUS_CARD),
    );
    let style = Theme::new("t", Tokens::new(), sheet).resolve(
        &["a"],
        &[],
        StateSet::EMPTY,
        &ComputedStyle::default(),
    );
    assert_eq!(style.fill, None);
    assert!(style.radius.abs() < f32::EPSILON);
}

#[test]
fn transitions_resolve_from_tokens() {
    let tokens = Tokens::new().with(
        token::DURATION_FOLD,
        TokenValue::Duration(Duration::from_millis(90)),
    );
    let sheet = StyleSheet::new().rule(
        Selector::class("a"),
        Declarations::new().transition(token::DURATION_FOLD, token::EASING_STANDARD),
    );
    let style = Theme::new("t", tokens, sheet).resolve(
        &["a"],
        &[],
        StateSet::EMPTY,
        &ComputedStyle::default(),
    );
    let spec = style.transition.unwrap_or_default();
    assert_eq!(spec.duration, Duration::from_millis(90));
}
