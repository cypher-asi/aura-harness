use super::*;
use crate::event::{Key as KeyPress, KeyCode, Modifiers};
use crate::geom::{Point, Rect};
use crate::kit::TextInputState;
use crate::layout::MonoMeasure;
use crate::{render, Frame, Theme};
use std::time::Instant;

/// Name (required text), Kind (a choice), a disabled Note, Browse (an
/// action) and Secret.
fn props() -> ModalProps {
    ModalProps::new(
        "new",
        "New thing",
        vec![
            ModalField::text("Name").required(),
            ModalField::choice("Kind", "Token"),
            ModalField::text("Note").disabled(true),
            ModalField::action("Browse…"),
            ModalField::secret("Secret"),
        ],
        "Create",
    )
}

/// `props` with Name holding `name`.
fn named(name: &str) -> ModalProps {
    let mut props = props();
    props.fields[0].value = TextInputState::with_text(name);
    props
}

fn feed(props: &ModalProps, state: &mut ModalState, event: &Event) -> Option<ModalMessage> {
    let theme = Theme::default();
    Modal::update(
        props,
        state,
        event,
        &Cx::new(Instant::now(), Rect::default(), &theme),
    )
}

fn press(props: &ModalProps, state: &mut ModalState, code: KeyCode) -> Option<ModalMessage> {
    feed(props, state, &Event::key(code))
}

fn with(code: KeyCode, modifiers: Modifiers) -> Event {
    Event::Key(KeyPress { code, modifiers })
}

const CTRL: Modifiers = Modifiers {
    shift: false,
    ctrl: true,
    alt: false,
    meta: false,
};

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
    meta: false,
};

#[test]
fn escape_cancels_from_anywhere() {
    let props = named("x");
    for focus in [
        ModalFocus::Field(0),
        ModalFocus::Cancel,
        ModalFocus::Confirm,
    ] {
        let mut state = ModalState::default();
        state.focus(focus);
        assert_eq!(
            press(&props, &mut state, KeyCode::Escape),
            Some(ModalMessage::Cancel)
        );
    }
}

#[test]
fn ctrl_enter_confirms_a_good_form_from_any_field() {
    let props = named("lint");
    let mut state = ModalState::default();
    state.focus(ModalFocus::Field(1));
    let ctrl_enter = with(KeyCode::Enter, CTRL);
    assert_eq!(
        feed(&props, &mut state, &ctrl_enter),
        Some(ModalMessage::Confirm)
    );
}

#[test]
fn a_required_field_left_empty_blocks_the_confirm_and_takes_the_focus() {
    let props = props();
    let mut state = ModalState::default();
    state.focus(ModalFocus::Confirm);
    let focused = Some(ModalMessage::Focused(ModalFocus::Field(0)));
    assert_eq!(press(&props, &mut state, KeyCode::Enter), focused);
    assert!(state.attempted);
    assert_eq!(props.fields[0].problem(state.attempted), Some(REQUIRED));
    assert_eq!(props.fields[0].problem(false), None, "said only once tried");
}

#[test]
fn a_fields_error_blocks_the_confirm_until_the_owner_clears_it() {
    let mut props = named("Bad name");
    props.fields[4].error = Some("Too short".into());
    let mut state = ModalState::default();
    let ctrl_enter = with(KeyCode::Enter, CTRL);
    assert_eq!(
        feed(&props, &mut state, &ctrl_enter),
        Some(ModalMessage::Focused(ModalFocus::Field(4)))
    );
    props.fields[4].error = None;
    assert_eq!(
        feed(&props, &mut state, &ctrl_enter),
        Some(ModalMessage::Confirm)
    );
}

#[test]
fn tab_walks_the_fields_then_the_buttons_and_wraps_skipping_disabled_ones() {
    let props = named("x");
    let mut state = ModalState::default();
    let mut order = Vec::new();
    for _ in 0..6 {
        press(&props, &mut state, KeyCode::Tab);
        order.push(state.focus);
    }
    use ModalFocus::{Cancel, Confirm, Field};
    assert_eq!(
        order,
        [Field(1), Field(3), Field(4), Cancel, Confirm, Field(0)]
    );
    feed(&props, &mut state, &with(KeyCode::Tab, SHIFT));
    assert_eq!(state.focus, Confirm, "Shift+Tab wraps back");
    press(&props, &mut state, KeyCode::Up);
    assert_eq!(state.focus, Cancel);
    press(&props, &mut state, KeyCode::Down);
    assert_eq!(state.focus, Confirm);
    assert!(state.confirm.is_focused() && !state.cancel.is_focused());
}

#[test]
fn enter_goes_on_runs_actions_and_confirms_on_the_last_field() {
    let props = named("x");
    let mut state = ModalState::default();
    let next = press(&props, &mut state, KeyCode::Enter);
    assert_eq!(next, Some(ModalMessage::Focused(ModalFocus::Field(1))));
    state.focus(ModalFocus::Field(3));
    let action = press(&props, &mut state, KeyCode::Enter);
    assert_eq!(action, Some(ModalMessage::Action(3)));
    state.focus(ModalFocus::Field(4));
    let last = press(&props, &mut state, KeyCode::Enter);
    assert_eq!(last, Some(ModalMessage::Confirm));
    state.focus(ModalFocus::Cancel);
    let cancel = press(&props, &mut state, KeyCode::Enter);
    assert_eq!(cancel, Some(ModalMessage::Cancel));
}

#[test]
fn left_right_and_space_cycle_a_choice_and_move_between_buttons() {
    let props = named("x");
    let mut state = ModalState::default();
    state.focus(ModalFocus::Field(1));
    let cycle = |forward| Some(ModalMessage::Cycle { field: 1, forward });
    assert_eq!(press(&props, &mut state, KeyCode::Right), cycle(true));
    assert_eq!(press(&props, &mut state, KeyCode::Left), cycle(false));
    assert_eq!(press(&props, &mut state, KeyCode::Space), cycle(true));
    state.focus(ModalFocus::Cancel);
    press(&props, &mut state, KeyCode::Right);
    assert_eq!(state.focus, ModalFocus::Confirm);
    press(&props, &mut state, KeyCode::Left);
    assert_eq!(state.focus, ModalFocus::Cancel);
}

#[test]
fn editing_keys_and_text_on_a_text_field_are_the_owners() {
    let props = named("x");
    let mut state = ModalState::default();
    for code in [
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Space,
        KeyCode::Backspace,
        KeyCode::Char('a'),
    ] {
        assert_eq!(press(&props, &mut state, code), None, "{code:?}");
    }
    assert_eq!(feed(&props, &mut state, &Event::Text("a".into())), None);
    assert_eq!(state.focus, ModalFocus::Field(0));
}

#[test]
fn a_focus_on_a_disabled_field_settles_on_the_next_one() {
    let props = named("x");
    let mut state = ModalState::default();
    state.focus(ModalFocus::Field(2));
    state.settle(&props);
    assert_eq!(state.focus, ModalFocus::Field(3));
}

/// The body of `props` and `state` laid out 40 cells wide.
fn frame(props: &ModalProps, state: &ModalState) -> Frame {
    let theme = crate::kit::theme::theme();
    let body = Modal::body(props, state, &ViewCx::new(Instant::now(), &theme));
    let area = Rect::new(0.0, 0.0, 40.0, 30.0);
    render(&body, &theme, area, &MonoMeasure::CELLS)
}

/// Press and let go of the primary button at `at` with `frame` laid out.
fn click(
    props: &ModalProps,
    state: &mut ModalState,
    frame: &Frame,
    at: Point,
) -> Vec<ModalMessage> {
    let theme = crate::kit::theme::theme();
    let cx = Cx::new(Instant::now(), Rect::default(), &theme).with_frame(frame);
    [Event::press(at), Event::release(at)]
        .iter()
        .filter_map(|event| Modal::update(props, state, event, &cx))
        .collect()
}

#[test]
fn a_click_on_a_button_cancels_or_confirms_and_a_press_on_a_row_focuses_it() {
    let props = named("x");
    let mut state = ModalState::default();
    let frame = frame(&props, &state);
    let middle = |key| frame.bounds(&key).center();
    let at = middle(props.confirm_key());
    assert_eq!(
        click(&props, &mut state, &frame, at),
        [ModalMessage::Confirm]
    );
    let at = middle(props.cancel_key());
    assert_eq!(
        click(&props, &mut state, &frame, at),
        [ModalMessage::Cancel]
    );
    let at = middle(props.field_key(1));
    let focused = ModalMessage::Focused(ModalFocus::Field(1));
    assert_eq!(click(&props, &mut state, &frame, at), [focused]);
    let at = middle(props.field_key(3));
    assert_eq!(
        click(&props, &mut state, &frame, at),
        [ModalMessage::Action(3)]
    );
}

#[test]
fn the_view_marks_the_focused_field_lights_its_caret_and_dots_a_secret() {
    let mut props = named("ab");
    props.fields[4].value = TextInputState::with_text("hunter2");
    let state = ModalState {
        attempted: true,
        ..ModalState::default()
    };
    let frame = frame(&props, &state);
    let texts = frame.list.texts();
    for text in [
        "› ",
        "Name",
        "ab",
        " ",
        "‹ Token ›",
        "Browse…",
        "•••••••",
        "Cancel",
        "Create",
    ] {
        assert!(texts.contains(&text), "{text:?} in {texts:?}");
    }
    assert!(!texts.contains(&"hunter2"), "a secret never shows");
    assert!(!texts.contains(&REQUIRED), "Name is filled");
    let buttons = frame.bounds(&props.buttons_key());
    let last_field = frame.bounds(&props.field_key(4));
    assert!(buttons.y > last_field.bottom(), "a gap before the buttons");
}
