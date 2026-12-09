use super::*;
use crate::component::Content;
use crate::event::Modifiers;
use crate::geom::Rect;
use crate::{State, Theme};
use std::time::Instant;

const BOUNDS: Rect = Rect::new(0.0, 0.0, 20.0, 1.0);

fn props() -> TextInputProps {
    TextInputProps::new("name", "Name")
}

fn feed(
    props: &TextInputProps,
    state: &mut TextInputState,
    event: &Event,
) -> Option<TextInputMessage> {
    let theme = Theme::default();
    let cx = Cx::new(Instant::now(), BOUNDS, &theme);
    TextInput::update(props, state, event, &cx)
}

/// A focused input holding `text`, the caret at its end.
fn focused(text: &str) -> TextInputState {
    let mut state = TextInputState::with_text(text);
    feed(&props(), &mut state, &Event::Focus(true));
    state
}

fn key(state: &mut TextInputState, code: KeyCode) -> Option<TextInputMessage> {
    feed(&props(), state, &Event::key(code))
}

fn with(
    state: &mut TextInputState,
    code: KeyCode,
    modifiers: Modifiers,
) -> Option<TextInputMessage> {
    feed(&props(), state, &Event::Key(KeyPress { code, modifiers }))
}

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
    meta: false,
};

fn changed(text: &str) -> TextInputMessage {
    TextInputMessage::Changed(text.into())
}

fn texts(node: &Node) -> Vec<(String, Content)> {
    node.children
        .iter()
        .map(|c| {
            (
                c.key.as_ref().map(ToString::to_string).unwrap_or_default(),
                c.content.clone(),
            )
        })
        .collect()
}

#[test]
fn typing_inserts_at_the_caret_and_tells_the_owner() {
    let mut state = focused("");
    assert_eq!(
        feed(&props(), &mut state, &Event::Text("hé".into())),
        Some(changed("hé"))
    );
    assert_eq!(key(&mut state, KeyCode::Left), None);
    assert_eq!(
        feed(&props(), &mut state, &Event::Text("🦀".into())),
        Some(changed("h🦀é"))
    );
    assert_eq!(state.caret, 2);
    assert_eq!(feed(&props(), &mut state, &Event::Text("\n".into())), None);
    assert_eq!(state.text, "h🦀é");
}

#[test]
fn backspace_and_delete_remove_whole_chars() {
    let mut state = focused("añ🦀b");
    assert_eq!(key(&mut state, KeyCode::Left), None);
    assert_eq!(key(&mut state, KeyCode::Backspace), Some(changed("añb")));
    assert_eq!(key(&mut state, KeyCode::Home), None);
    assert_eq!(key(&mut state, KeyCode::Backspace), None);
    assert_eq!(key(&mut state, KeyCode::Delete), Some(changed("ñb")));
    assert_eq!(key(&mut state, KeyCode::End), None);
    assert_eq!(key(&mut state, KeyCode::Delete), None);
    assert_eq!(state.caret, 2);
}

#[test]
fn shift_extends_the_selection_and_typing_replaces_it() {
    let mut state = focused("héllo");
    with(&mut state, KeyCode::Left, SHIFT);
    with(&mut state, KeyCode::Left, SHIFT);
    assert_eq!(state.selection(), Some((3, 5)));
    assert_eq!(state.pieces(), ("hél", "lo", ""));
    assert_eq!(
        feed(&props(), &mut state, &Event::Text("p".into())),
        Some(changed("hélp"))
    );
    assert_eq!(state.selection(), None);
    with(&mut state, KeyCode::Home, SHIFT);
    assert_eq!(state.selection(), Some((0, 4)));
    assert_eq!(key(&mut state, KeyCode::Right), None);
    assert_eq!((state.caret, state.selection()), (4, None));
}

#[test]
fn ctrl_a_selects_everything() {
    let mut state = focused("日本語");
    key(&mut state, KeyCode::Home);
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    assert_eq!(with(&mut state, KeyCode::Char('a'), ctrl), None);
    assert_eq!(state.selection(), Some((0, 3)));
    assert_eq!(key(&mut state, KeyCode::Backspace), Some(changed("")));
    assert_eq!(state.caret, 0);
}

#[test]
fn enter_submits_and_escape_cancels() {
    let mut state = focused("query");
    assert_eq!(
        key(&mut state, KeyCode::Enter),
        Some(TextInputMessage::Submitted("query".into()))
    );
    assert_eq!(
        key(&mut state, KeyCode::Escape),
        Some(TextInputMessage::Cancelled)
    );
}

#[test]
fn it_edits_only_while_focused_and_enabled() {
    let mut state = TextInputState::default();
    assert_eq!(feed(&props(), &mut state, &Event::Text("x".into())), None);
    feed(&props(), &mut state, &Event::Focus(true));
    let disabled = TextInputProps {
        disabled: true,
        ..props()
    };
    assert_eq!(feed(&disabled, &mut state, &Event::Text("x".into())), None);
    assert_eq!(
        feed(&props(), &mut state, &Event::Text("x".into())),
        Some(changed("x"))
    );
    feed(&props(), &mut state, &Event::Focus(false));
    assert_eq!(key(&mut state, KeyCode::Backspace), None);
}

#[test]
fn a_caret_past_the_text_never_panics() {
    let mut state = focused("ü");
    state.caret = 9;
    state.anchor = Some(7);
    assert_eq!(state.selection(), None);
    assert_eq!(state.pieces(), ("ü", "", ""));
    assert_eq!(key(&mut state, KeyCode::Backspace), Some(changed("")));
    assert_eq!(key(&mut state, KeyCode::Delete), None);
}

#[test]
fn its_view_shows_the_placeholder_while_empty() {
    let theme = Theme::default();
    let cx = ViewCx::new(Instant::now(), &theme);
    let idle = TextInput::view(&props(), &TextInputState::default(), &cx);
    assert_eq!(idle.classes, ["text-input"]);
    assert_eq!(idle.variants, ["placeholder"]);
    assert_eq!(
        texts(&idle),
        [("name/placeholder".into(), Content::Text("Name".into()))]
    );
    let view = TextInput::view(&props(), &focused(""), &cx);
    assert!(view.is(State::Focused));
    assert_eq!(view.children[0].classes, ["caret"]);
}

#[test]
fn its_view_splits_the_text_at_the_selection_and_the_caret() {
    let theme = Theme::default();
    let cx = ViewCx::new(Instant::now(), &theme);
    let mut state = focused("añb");
    with(&mut state, KeyCode::Left, SHIFT);
    with(&mut state, KeyCode::Left, SHIFT);
    let view = TextInput::view(&props(), &state, &cx);
    let text = |s: &str| Content::Text(s.into());
    assert_eq!(
        texts(&view),
        [
            ("name/before".into(), text("a")),
            ("name/caret".into(), Content::Box),
            ("name/selection".into(), text("ñb")),
            ("name/after".into(), text("")),
        ]
    );
    assert_eq!(view.children[2].classes, ["text-selection"]);
    key(&mut state, KeyCode::Home);
    with(&mut state, KeyCode::Right, SHIFT);
    with(&mut state, KeyCode::Right, SHIFT);
    let view = TextInput::view(&props(), &state, &cx);
    assert_eq!(
        texts(&view),
        [
            ("name/before".into(), text("")),
            ("name/selection".into(), text("añ")),
            ("name/caret".into(), Content::Box),
            ("name/after".into(), text("b")),
        ]
    );
    feed(&props(), &mut state, &Event::Focus(false));
    let blurred = TextInput::view(&props(), &state, &cx);
    assert!(blurred.find(&props().key.child("caret")).is_none());
    assert!(!blurred.variants.contains(&"placeholder"));
}

#[test]
fn its_rules_name_only_tokens_the_theme_has() {
    let theme = Theme::new("test", crate::kit::theme::tokens(), rules());
    assert!(theme.check().is_empty());
}
