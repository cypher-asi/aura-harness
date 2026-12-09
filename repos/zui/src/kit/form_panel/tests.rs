use super::*;
use crate::event::{Key as KeyPress, KeyCode, Modifiers};
use crate::geom::{Point, Rect};
use crate::kit::{ModalField, ModalFocus, TextInputState};
use crate::layout::MonoMeasure;
use crate::{render, Frame};
use std::time::Instant;

/// A URL (text), Enabled (a choice), Key (a secret) and Test (an action)
/// under two facts, saved by `Save`.
fn props(changed: bool) -> FormPanelProps {
    let fields = vec![
        ModalField::text("URL").value(TextInputState::with_text("https://a")),
        ModalField::choice("Enabled", "true"),
        ModalField::secret("Key").placeholder("stored"),
        ModalField::action("Test connection"),
    ];
    FormPanelProps {
        form: ModalProps::new("page", "", fields, "Save"),
        facts: vec![
            Fact::new("Status", "connected").tone(FactTone::Success),
            Fact::new("Access", "everyone"),
        ],
        changed,
    }
}

fn feed(props: &FormPanelProps, state: &mut ModalState, event: &Event) -> Option<ModalMessage> {
    let theme = crate::kit::theme::theme();
    let cx = Cx::new(Instant::now(), Rect::default(), &theme);
    FormPanel::update(props, state, event, &cx)
}

fn ctrl_enter() -> Event {
    Event::Key(KeyPress {
        code: KeyCode::Enter,
        modifiers: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    })
}

/// The panel laid out 40 cells wide.
fn frame(props: &FormPanelProps, state: &ModalState) -> Frame {
    let theme = crate::kit::theme::theme();
    let node = FormPanel::view(props, state, &ViewCx::new(Instant::now(), &theme));
    render(
        &node,
        &theme,
        Rect::new(0.0, 0.0, 40.0, 30.0),
        &MonoMeasure::CELLS,
    )
}

fn click(props: &FormPanelProps, state: &mut ModalState, at: Point) -> Vec<ModalMessage> {
    let laid = frame(props, state);
    let theme = crate::kit::theme::theme();
    let cx = Cx::new(Instant::now(), Rect::default(), &theme).with_frame(&laid);
    [Event::press(at), Event::release(at)]
        .iter()
        .filter_map(|event| FormPanel::update(props, state, event, &cx))
        .collect()
}

#[test]
fn the_facts_come_first_then_the_fields_status_and_buttons() {
    let mut props = props(true);
    props.form.status = Some("Saving…".into());
    let state = ModalState::default();
    let laid = frame(&props, &state);
    let texts = laid.list.texts();
    for text in [
        "Status",
        "connected",
        "Access",
        "URL",
        "https://a",
        "‹ true ›",
        "stored",
        "Test connection",
        "Saving…",
        "Cancel",
        "Save",
    ] {
        assert!(texts.contains(&text), "{text:?} in {texts:?}");
    }
    let fact = laid.bounds(&props.fact_key(1));
    let first_field = laid.bounds(&props.form.field_key(0));
    assert!(fact.bottom() <= first_field.y, "the facts sit above");
    let buttons = laid.bounds(&props.form.buttons_key());
    assert!(buttons.y > laid.bounds(&props.form.field_key(3)).bottom());
}

#[test]
fn a_secret_shows_as_dots() {
    let mut props = props(true);
    props.form.fields[2].value = TextInputState::with_text("hunter2");
    let laid = frame(&props, &ModalState::default());
    let texts = laid.list.texts();
    assert!(texts.contains(&"•••••••"), "{texts:?}");
    assert!(!texts.contains(&"hunter2"));
}

#[test]
fn unchanged_its_buttons_are_disabled_and_nothing_confirms() {
    let props = props(false);
    let mut state = ModalState::default();
    assert_eq!(feed(&props, &mut state, &ctrl_enter()), None);
    assert!(state.confirm.is_disabled() && state.cancel.is_disabled());
    assert!(!state.attempted, "nothing to complain about");
    let save = frame(&props, &state)
        .bounds(&props.form.confirm_key())
        .center();
    assert!(click(&props, &mut state, save).is_empty());
    let cancel = frame(&props, &state)
        .bounds(&props.form.cancel_key())
        .center();
    assert!(click(&props, &mut state, cancel).is_empty());
}

#[test]
fn unchanged_escape_still_says_cancel_for_the_owner_to_close() {
    let props = props(false);
    let mut state = ModalState::default();
    let escape = feed(&props, &mut state, &Event::key(KeyCode::Escape));
    assert_eq!(escape, Some(ModalMessage::Cancel));
}

#[test]
fn changed_save_and_cancel_work_by_key_and_click() {
    let props = props(true);
    let mut state = ModalState::default();
    assert_eq!(
        feed(&props, &mut state, &ctrl_enter()),
        Some(ModalMessage::Confirm)
    );
    let mut state = ModalState::default();
    feed(&props, &mut state, &Event::PointerLeave);
    let save = frame(&props, &state)
        .bounds(&props.form.confirm_key())
        .center();
    assert_eq!(
        click(&props, &mut state, save),
        [ModalMessage::Confirm],
        "a click on Save"
    );
    let cancel = frame(&props, &state)
        .bounds(&props.form.cancel_key())
        .center();
    assert_eq!(click(&props, &mut state, cancel), [ModalMessage::Cancel]);
}

#[test]
fn a_problem_blocks_the_save_and_takes_the_focus() {
    let mut props = props(true);
    props.form.fields[0].error = Some("must be an http:// or https:// URL".into());
    let mut state = ModalState::default();
    state.focus(ModalFocus::Field(1));
    assert_eq!(
        feed(&props, &mut state, &ctrl_enter()),
        Some(ModalMessage::Focused(ModalFocus::Field(0)))
    );
    let texts = frame(&props, &state).list.texts().join("|");
    assert!(texts.contains("must be an http"), "{texts}");
}

#[test]
fn the_modal_keys_move_cycle_and_run_actions() {
    let props = props(false);
    let mut state = ModalState::default();
    feed(&props, &mut state, &Event::key(KeyCode::Tab));
    assert_eq!(state.focus, ModalFocus::Field(1));
    assert_eq!(
        feed(&props, &mut state, &Event::key(KeyCode::Right)),
        Some(ModalMessage::Cycle {
            field: 1,
            forward: true
        })
    );
    state.focus(ModalFocus::Field(3));
    assert_eq!(
        feed(&props, &mut state, &Event::key(KeyCode::Enter)),
        Some(ModalMessage::Action(3))
    );
}
